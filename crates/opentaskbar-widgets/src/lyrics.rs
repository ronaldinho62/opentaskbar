//! Synced LRC lyrics parser and opt-in LRCLIB LRU cache (N6).
//!
//! Zero-overhead when disabled:
//! - [`LyricsCache::poll_for_track`] returns `None` immediately with zero HTTP, disk, or heap
//!   allocations whenever `enabled == false` or `title` is empty.
//! - Keeps at most [`MAX_CACHED_TRACKS`] (8) tracks in memory (`< 32 KB` RAM) via LRU eviction.
//! - Persists fetched `.lrc` files under `%LOCALAPPDATA%\OpenTaskbar\Lyrics\<hash>.lrc`.
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::format_push_string)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use sha2::{Digest, Sha256};

use opentaskbar_platform::http::{HttpCfg, get_body};

/// Maximum number of parsed tracks kept in memory simultaneously.
pub const MAX_CACHED_TRACKS: usize = 8;

const MAX_LRCLIB_RESPONSE_BYTES: usize = 128 * 1024;
const MAX_DISK_LRC_BYTES: u64 = 128 * 1024;
const MAX_NEGATIVE_CACHE_KEYS: usize = 128;
const TRANSIENT_ERROR_COOLDOWN: Duration = Duration::from_secs(15);

/// One timestamped lyric line from an LRC document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

/// Parsed, time-sorted synced lyrics for a single track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedLyrics {
    pub track_key: String,
    pub lines: Vec<LyricLine>,
}

impl SyncedLyrics {
    /// Parses an LRC string into a sorted [`SyncedLyrics`] value.
    #[must_use]
    pub fn from_lrc(track_key: impl Into<String>, lrc: &str) -> Self {
        Self {
            track_key: track_key.into(),
            lines: Self::parse_lrc(lrc),
        }
    }

    /// Parses standard and extended LRC timestamps (`[mm:ss.xx]`, `[mm:ss.xxx]`, multi-timestamp
    /// lines `[00:12.00][01:12.00] Chorus`), trims empty/metadata lines, and sorts by `time_ms`.
    #[must_use]
    pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
        parse_lrc(lrc)
    }

    /// Binary-search lookup (`O(log N)`) returning `(index, line)` active at `pos_ms`.
    #[must_use]
    pub fn line_at(&self, pos_ms: u64) -> Option<(usize, &LyricLine)> {
        let idx = self.lines.partition_point(|line| line.time_ms <= pos_ms);
        if idx == 0 {
            None
        } else {
            let active = idx - 1;
            Some((active, &self.lines[active]))
        }
    }

    /// Returns a slice window `(index, line, is_current)` around the lyric active at `pos_ms`,
    /// suitable for displaying clickable seekable lines in an expanded Media panel or flyout.
    #[must_use]
    pub fn window_around(
        &self,
        pos_ms: u64,
        before: usize,
        after: usize,
    ) -> Vec<(usize, &LyricLine, bool)> {
        if self.lines.is_empty() {
            return Vec::new();
        }
        if let Some((cur, _)) = self.line_at(pos_ms) {
            let start = cur.saturating_sub(before);
            let end = cur
                .saturating_add(after)
                .saturating_add(1)
                .min(self.lines.len());
            (start..end)
                .map(|i| (i, &self.lines[i], i == cur))
                .collect()
        } else {
            let end = after.saturating_add(1).min(self.lines.len());
            (0..end).map(|i| (i, &self.lines[i], false)).collect()
        }
    }
}

/// Parses an LRC document into sorted [`LyricLine`] entries.
#[must_use]
pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in lrc.lines() {
        let mut rest = raw_line.trim();
        if rest.is_empty() {
            continue;
        }
        let mut timestamps = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                timestamps.push(ms);
                rest = rest[close + 1..].trim_start();
            } else {
                // Metadata tag such as [ar:Artist], [ti:Title], [offset:0] -> skip whole tag.
                rest = rest[close + 1..].trim_start();
            }
        }
        let text = rest.trim();
        if timestamps.is_empty() || text.is_empty() {
            continue;
        }
        for time_ms in timestamps {
            lines.push(LyricLine {
                time_ms,
                text: text.to_owned(),
            });
        }
    }
    lines.sort_by_key(|line| line.time_ms);
    lines
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (mins_str, sec_part) = tag.trim().split_once(':')?;
    if mins_str.is_empty() || !mins_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mins = mins_str.parse::<u64>().ok()?;
    let (secs_str, frac_ms) = if let Some((s, frac)) = sec_part.split_once('.') {
        (s, parse_fraction_ms(frac)?)
    } else if let Some((s, frac)) = sec_part.split_once(':') {
        (s, parse_fraction_ms(frac)?)
    } else {
        (sec_part, 0)
    };
    if secs_str.is_empty() || !secs_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let secs = secs_str.parse::<u64>().ok()?;
    if secs >= 60 {
        return None;
    }
    mins.checked_mul(60_000)?
        .checked_add(secs.checked_mul(1000)?)?
        .checked_add(frac_ms)
}

fn parse_fraction_ms(frac: &str) -> Option<u64> {
    if frac.is_empty() || frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let raw = frac.parse::<u64>().ok()?;
    let ms = match frac.len() {
        1 => raw * 100,
        2 => raw * 10,
        _ => raw,
    };
    Some(ms)
}

enum FetchResult {
    Found(SyncedLyrics),
    Miss(String),
    TransientError(String),
}

enum LrclibLookup {
    Found(SyncedLyrics),
    NotFound,
    TransientError,
}

/// Bounded 8-track LRU cache with local `.lrc` disk cache and opt-in non-blocking LRCLIB lookup.
pub struct LyricsCache {
    entries: VecDeque<SyncedLyrics>,
    negative_misses: HashSet<String>,
    transient_backoff: HashMap<String, Instant>,
    in_flight: Option<(String, Receiver<FetchResult>)>,
}

impl Default for LyricsCache {
    fn default() -> Self {
        Self::new()
    }
}

impl LyricsCache {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: VecDeque::with_capacity(MAX_CACHED_TRACKS),
            negative_misses: HashSet::new(),
            transient_backoff: HashMap::new(),
            in_flight: None,
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[must_use]
    pub fn contains(&self, track_key: &str) -> bool {
        self.entries.iter().any(|e| e.track_key == track_key)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.negative_misses.clear();
        self.transient_backoff.clear();
        self.in_flight = None;
    }

    /// Inserts `lyrics` at the MRU front, evicting the oldest entry if [`MAX_CACHED_TRACKS`] is reached.
    pub fn insert(&mut self, lyrics: SyncedLyrics) {
        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.track_key == lyrics.track_key)
        {
            self.entries.remove(pos);
        } else if self.entries.len() >= MAX_CACHED_TRACKS {
            self.entries.pop_back();
        }
        self.entries.push_front(lyrics);
    }

    /// Non-blocking lyrics lookup:
    /// 1. Returns `None` immediately (0 HTTP, 0 disk, 0 allocations) when `!enabled` or `title` is empty.
    /// 2. Checks in-memory 8-track LRU cache.
    /// 3. Checks `%LOCALAPPDATA%\OpenTaskbar\Lyrics\<hash>.lrc`.
    /// 4. Spawns at most 1 background WinHTTP GET to `lrclib.net` (`<= 128 KB` response cap).
    pub fn poll_for_track(
        &mut self,
        enabled: bool,
        title: &str,
        artist: &str,
        duration_secs: Option<u64>,
    ) -> Option<&SyncedLyrics> {
        if !enabled || title.trim().is_empty() {
            return None;
        }
        self.drain_in_flight();

        let key = track_key(title, artist);
        if self.promote_if_present(&key) {
            return self.entries.front();
        }
        if self.negative_misses.contains(&key) {
            return None;
        }
        if self
            .transient_backoff
            .get(&key)
            .is_some_and(|until| Instant::now() < *until)
        {
            return None;
        }

        if let Some(disk_lyrics) = load_from_disk_cache(&key) {
            self.insert(disk_lyrics);
            return self.entries.front();
        }

        if self.in_flight.is_none() {
            self.spawn_lrclib_fetch(
                key,
                title.trim().to_owned(),
                artist.trim().to_owned(),
                duration_secs,
            );
        }
        None
    }

    fn promote_if_present(&mut self, key: &str) -> bool {
        let Some(pos) = self.entries.iter().position(|e| e.track_key == key) else {
            return false;
        };
        if pos > 0
            && let Some(item) = self.entries.remove(pos)
        {
            self.entries.push_front(item);
        }
        true
    }

    fn record_miss(&mut self, key: String) {
        if self.negative_misses.len() >= MAX_NEGATIVE_CACHE_KEYS {
            self.negative_misses.clear();
        }
        self.transient_backoff.remove(&key);
        self.negative_misses.insert(key);
    }

    fn record_transient_error(&mut self, key: String) {
        if self.transient_backoff.len() >= MAX_NEGATIVE_CACHE_KEYS {
            self.transient_backoff.clear();
        }
        self.transient_backoff
            .insert(key, Instant::now() + TRANSIENT_ERROR_COOLDOWN);
    }

    fn drain_in_flight(&mut self) {
        let Some((_key, rx)) = &self.in_flight else {
            return;
        };
        match rx.try_recv() {
            Ok(FetchResult::Found(lyrics)) => {
                self.in_flight = None;
                self.transient_backoff.remove(&lyrics.track_key);
                self.insert(lyrics);
            }
            Ok(FetchResult::Miss(miss_key)) => {
                self.in_flight = None;
                self.record_miss(miss_key);
            }
            Ok(FetchResult::TransientError(err_key)) => {
                self.in_flight = None;
                self.record_transient_error(err_key);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some((err_key, _)) = self.in_flight.take() {
                    self.record_transient_error(err_key);
                }
            }
        }
    }

    fn spawn_lrclib_fetch(
        &mut self,
        key: String,
        title: String,
        artist: String,
        duration_secs: Option<u64>,
    ) {
        let (tx, rx) = mpsc::sync_channel::<FetchResult>(1);
        let key_for_thread = key.clone();
        if thread::Builder::new()
            .name("lyrics-lrclib".to_owned())
            .spawn(move || {
                let outcome =
                    match fetch_lrclib_synced(&key_for_thread, &title, &artist, duration_secs) {
                        LrclibLookup::Found(lyrics) => {
                            save_to_disk_cache(&lyrics);
                            FetchResult::Found(lyrics)
                        }
                        LrclibLookup::NotFound => FetchResult::Miss(key_for_thread),
                        LrclibLookup::TransientError => FetchResult::TransientError(key_for_thread),
                    };
                let _ = tx.send(outcome);
            })
            .is_ok()
        {
            self.in_flight = Some((key, rx));
        } else {
            self.record_transient_error(key);
        }
    }
}

/// Canonical normalized cache key for `(title, artist)`.
#[must_use]
pub fn track_key(title: &str, artist: &str) -> String {
    format!(
        "{}\u{1f}{}",
        artist.trim().to_ascii_lowercase(),
        title.trim().to_ascii_lowercase()
    )
}

fn lyrics_cache_dir() -> PathBuf {
    opentaskbar_core::paths::shared_app_data_dir().join("Lyrics")
}

fn disk_cache_path(key: &str) -> PathBuf {
    let digest = Sha256::digest(key.as_bytes());
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        use std::fmt::Write;
        let _ = write!(hex, "{byte:02x}");
    }
    lyrics_cache_dir().join(format!("{hex}.lrc"))
}

fn load_from_disk_cache(key: &str) -> Option<SyncedLyrics> {
    let path = disk_cache_path(key);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_DISK_LRC_BYTES {
        return None;
    }
    let raw = std::fs::read_to_string(&path).ok()?;
    let lines = parse_lrc(&raw);
    (!lines.is_empty()).then(|| SyncedLyrics {
        track_key: key.to_owned(),
        lines,
    })
}

fn save_to_disk_cache(lyrics: &SyncedLyrics) {
    let dir = lyrics_cache_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = disk_cache_path(&lyrics.track_key);
    let mut content = String::new();
    for line in &lyrics.lines {
        let total_secs = line.time_ms / 1000;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        let ms = line.time_ms % 1000;
        use std::fmt::Write;
        let _ = writeln!(content, "[{mins:02}:{secs:02}.{ms:03}] {}", line.text);
    }
    let _ = std::fs::write(path, content);
}

fn strip_ascii_suffix_ci<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    if text.len() < suffix.len() {
        return None;
    }
    let idx = text.len() - suffix.len();
    if text.is_char_boundary(idx) && text[idx..].eq_ignore_ascii_case(suffix) {
        Some(&text[..idx])
    } else {
        None
    }
}

fn is_generic_artist(artist: &str) -> bool {
    let lower = artist.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "" | "youtube"
            | "youtube music"
            | "music"
            | "unknown"
            | "unknown artist"
            | "various artists"
            | "librewolf"
            | "firefox"
            | "chrome"
            | "edge"
            | "brave"
    )
}

fn clean_artist_name(raw_artist: &str) -> String {
    let mut artist = raw_artist.trim();
    for suffix in [" - Topic", " - Official", " Official"] {
        if let Some(stripped) = strip_ascii_suffix_ci(artist, suffix) {
            let trimmed = stripped.trim();
            if !trimmed.is_empty() {
                artist = trimmed;
            }
        }
    }
    if let Some(stripped) = strip_ascii_suffix_ci(artist, "VEVO") {
        let trimmed = stripped.trim_end_matches([' ', '-', '_']).trim();
        if !trimmed.is_empty() {
            artist = trimmed;
        }
    }
    collapse_spaces(artist)
}

fn is_noise_bracket_content(inner: &str) -> bool {
    let lower = inner.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    if matches!(
        lower.as_str(),
        "audio" | "video" | "official" | "lyrics" | "lyric" | "hd" | "4k" | "hq" | "mv" | "m/v"
    ) {
        return true;
    }
    const NOISE_KEYWORDS: &[&str] = &[
        "official video",
        "official music video",
        "official audio",
        "official lyric",
        "lyric video",
        "lyrics",
        "music video",
        "visualizer",
        "audio only",
        "full video",
        "video clip",
        "resmi video",
        "resmi klip",
        "klip",
        "feat.",
        "ft.",
        "featuring",
        "remaster",
        "remastered",
        "radio edit",
        "explicit",
        "clean",
    ];
    NOISE_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

fn strip_noise_brackets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (byte_idx, ch) = chars[i];
        let close_ch = match ch {
            '(' => Some(')'),
            '[' => Some(']'),
            '【' => Some('】'),
            _ => None,
        };
        if let Some(target_close) = close_ch
            && let Some(rel_end) = chars[i + 1..].iter().position(|&(_, c)| c == target_close)
        {
            let close_idx = i + 1 + rel_end;
            let inner_start = byte_idx + ch.len_utf8();
            let inner_end = chars[close_idx].0;
            if is_noise_bracket_content(&input[inner_start..inner_end]) {
                i = close_idx + 1;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn strip_trailing_clause_ci(input: &str, markers: &[&str]) -> String {
    let lower = input.to_ascii_lowercase();
    let mut cut = input.len();
    for marker in markers {
        if let Some(pos) = lower.find(marker)
            && input.is_char_boundary(pos)
            && pos < cut
        {
            cut = pos;
        }
    }
    input[..cut].trim().to_owned()
}

fn is_edition_suffix(right: &str) -> bool {
    let lower = right.trim().to_ascii_lowercase();
    const EDITION_PREFIXES: &[&str] = &[
        "remaster",
        "live",
        "acoustic",
        "instrumental",
        "radio edit",
        "demo",
        "single version",
        "album version",
        "bonus track",
        "deluxe",
        "mono",
        "stereo",
        "feat.",
        "ft.",
        "featuring",
        "official",
        "lyric",
        "from ",
    ];
    EDITION_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix) || lower.contains("remaster"))
}

fn split_title_separator(text: &str) -> Option<(&str, &str)> {
    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = text.split_once(sep) {
            let left = left.trim();
            let right = right.trim();
            if !left.is_empty() && !right.is_empty() {
                return Some((left, right));
            }
        }
    }
    None
}

fn collapse_spaces(input: &str) -> String {
    input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| matches!(c, '-' | '–' | '—' | '|' | '/'))
        .trim()
        .to_owned()
}

/// Cleans YouTube/browser/Spotify metadata for LRCLIB lookups:
/// - Strips `" - Topic"`, `"VEVO"`, `"(Official Video)"`, `"[Official Audio]"`,
///   `"(Lyric Video)"`, `"(feat. ...)"`, and Spotify `"- Remastered ..."` suffixes.
/// - Splits `"Artist - Title"` when `raw_artist` is empty/generic or strips a duplicate
///   `"Artist - "` prefix when `raw_artist` already names the artist.
#[must_use]
pub fn normalize_track_query(raw_title: &str, raw_artist: &str) -> (String, String) {
    let mut artist = clean_artist_name(raw_artist);
    let mut title = strip_noise_brackets(raw_title.trim());
    title = strip_trailing_clause_ci(&title, &[" feat. ", " ft. ", " featuring ", " | "]);
    title = collapse_spaces(&title);

    if let Some((left, right)) = split_title_separator(&title) {
        if is_generic_artist(&artist) {
            artist = clean_artist_name(left);
            title = collapse_spaces(right);
        } else if left.eq_ignore_ascii_case(&artist) {
            title = collapse_spaces(right);
        } else if is_edition_suffix(right) {
            title = collapse_spaces(left);
        }
    }

    if is_generic_artist(&artist) {
        artist.clear();
    }
    if title.is_empty() {
        raw_title.trim().clone_into(&mut title);
    }
    (title, artist)
}

/// Picks the best synced-lyrics candidate from an LRCLIB `/api/search` JSON array,
/// preferring close duration match (when `duration_secs > 0`) plus title/artist match.
pub(crate) fn pick_best_lrclib_search_result(
    results: &[Value],
    title: &str,
    artist: &str,
    duration_secs: Option<u64>,
) -> Option<String> {
    let target_title = title.trim().to_lowercase();
    let target_artist = artist.trim().to_lowercase();
    let target_dur = duration_secs.filter(|&d| d > 0).map(|d| d as f64);

    let mut best: Option<(i32, usize, String)> = None;
    for item in results {
        let Some(synced) = item.get("syncedLyrics").and_then(Value::as_str) else {
            continue;
        };
        let parsed = parse_lrc(synced);
        if parsed.is_empty() {
            continue;
        }
        let mut score = 0i32;

        if let Some(dur) = target_dur
            && let Some(cand_dur) = item.get("duration").and_then(Value::as_f64)
            && cand_dur.is_finite()
            && cand_dur > 0.0
        {
            let diff = (cand_dur - dur).abs();
            if diff <= 3.0 {
                score += 100;
            } else if diff <= 8.0 {
                score += 70;
            } else if diff <= 15.0 {
                score += 35;
            } else if diff > 35.0 {
                score -= 50;
            }
        }

        let cand_title = item
            .get("trackName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if !target_title.is_empty() && !cand_title.is_empty() {
            if cand_title == target_title {
                score += 60;
            } else if cand_title.contains(&target_title) || target_title.contains(&cand_title) {
                score += 30;
            }
        }

        let cand_artist = item
            .get("artistName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if !target_artist.is_empty() && !cand_artist.is_empty() {
            if cand_artist == target_artist {
                score += 50;
            } else if cand_artist.contains(&target_artist) || target_artist.contains(&cand_artist) {
                score += 25;
            }
        }

        if score <= 0 && (!target_title.is_empty() || !target_artist.is_empty()) {
            continue;
        }

        let line_count = parsed.len();
        let replace = best.as_ref().is_none_or(|(best_score, best_lines, _)| {
            (score, line_count) > (*best_score, *best_lines)
        });
        if replace {
            best = Some((score, line_count, synced.to_owned()));
        }
    }
    best.map(|(_, _, lrc)| lrc)
}

fn query_lrclib_search(
    cfg: &HttpCfg,
    key: &str,
    query: &str,
    match_title: &str,
    match_artist: &str,
    duration_secs: Option<u64>,
) -> LrclibLookup {
    let url = format!("https://lrclib.net/api/search?q={}", percent_encode(query));
    let Some((status, body)) = get_body(cfg, &url) else {
        return LrclibLookup::TransientError;
    };
    if status >= 500 || status == 429 {
        return LrclibLookup::TransientError;
    }
    if status != 200 || body.is_empty() || body.len() > MAX_LRCLIB_RESPONSE_BYTES {
        return LrclibLookup::NotFound;
    }
    let Ok(Value::Array(results)) = serde_json::from_slice::<Value>(&body) else {
        return LrclibLookup::NotFound;
    };
    let Some(synced_lrc) =
        pick_best_lrclib_search_result(&results, match_title, match_artist, duration_secs)
    else {
        return LrclibLookup::NotFound;
    };
    let lines = parse_lrc(&synced_lrc);
    if lines.is_empty() {
        LrclibLookup::NotFound
    } else {
        LrclibLookup::Found(SyncedLyrics {
            track_key: key.to_owned(),
            lines,
        })
    }
}

fn fetch_lrclib_synced(
    key: &str,
    title: &str,
    artist: &str,
    duration_secs: Option<u64>,
) -> LrclibLookup {
    let (clean_title, clean_artist) = normalize_track_query(title, artist);
    if clean_title.is_empty() {
        return LrclibLookup::NotFound;
    }

    let mut cfg = HttpCfg::new("OpenTaskbar");
    cfg.timeouts = [4_000, 4_000, 5_000, 6_000];
    cfg.max_response_bytes = Some(MAX_LRCLIB_RESPONSE_BYTES);
    cfg.headers
        .push(("Accept".to_owned(), "application/json".to_owned()));

    // Stage 1: strict `/api/get` when we have both a cleaned title and artist.
    if !clean_artist.is_empty() {
        let mut url = format!(
            "https://lrclib.net/api/get?track_name={}&artist_name={}",
            percent_encode(&clean_title),
            percent_encode(&clean_artist),
        );
        if let Some(dur) = duration_secs.filter(|d| *d > 0) {
            url.push_str(&format!("&duration={dur}"));
        }
        let Some((status, body)) = get_body(&cfg, &url) else {
            return LrclibLookup::TransientError;
        };
        if status >= 500 || status == 429 {
            return LrclibLookup::TransientError;
        }
        if status == 200
            && !body.is_empty()
            && body.len() <= MAX_LRCLIB_RESPONSE_BYTES
            && let Ok(json) = serde_json::from_slice::<Value>(&body)
            && let Some(synced_lrc) = json.get("syncedLyrics").and_then(Value::as_str)
        {
            let lines = parse_lrc(synced_lrc);
            if !lines.is_empty() {
                return LrclibLookup::Found(SyncedLyrics {
                    track_key: key.to_owned(),
                    lines,
                });
            }
        }
    }

    // Stage 2: fuzzy `/api/search` fallback for YouTube/browser titles and slight duration skew.
    let search_q = if clean_artist.is_empty() {
        clean_title.clone()
    } else {
        format!("{clean_artist} {clean_title}")
    };
    let primary = query_lrclib_search(
        &cfg,
        key,
        &search_q,
        &clean_title,
        &clean_artist,
        duration_secs,
    );
    if !matches!(primary, LrclibLookup::NotFound) {
        return primary;
    }

    // Stage 3: YouTube channel uploaders often report `"ChannelName"` as artist while the title
    // carries `"Real Artist - Real Track"`. Retry search using the split title alone.
    if let Some((left, right)) = split_title_separator(&clean_title) {
        let split_q = format!("{left} {right}");
        return query_lrclib_search(&cfg, key, &split_q, right, left, duration_secs);
    }

    LrclibLookup::NotFound
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push_str("%20"),
            b => {
                use std::fmt::Write;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/unit/lyrics_tests.rs"]
mod tests;

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn normalizes_youtube_topic_vevo_and_official_video_noise() {
        assert_eq!(
            normalize_track_query(
                "Daft Punk - Instant Crush (Official Video) ft. Julian Casablancas",
                ""
            ),
            ("Instant Crush".to_owned(), "Daft Punk".to_owned())
        );
        assert_eq!(
            normalize_track_query("Instant Crush [Official Audio]", "Daft Punk - Topic"),
            ("Instant Crush".to_owned(), "Daft Punk".to_owned())
        );
        assert_eq!(
            normalize_track_query("Blinding Lights (Official Lyric Video)", "TheWeekndVEVO"),
            ("Blinding Lights".to_owned(), "TheWeeknd".to_owned())
        );
        assert_eq!(
            normalize_track_query("Bohemian Rhapsody - Remastered 2011", "Queen"),
            ("Bohemian Rhapsody".to_owned(), "Queen".to_owned())
        );
        assert_eq!(
            normalize_track_query("Tarkan - Şımarık (Resmi Video)", "Tarkan"),
            ("Şımarık".to_owned(), "Tarkan".to_owned())
        );
    }

    #[test]
    fn search_picker_prefers_synced_lyrics_matching_duration_and_metadata() {
        let payload: Vec<Value> = serde_json::from_str(
            r#"[
                {
                    "trackName": "Instant Crush",
                    "artistName": "Daft Punk",
                    "duration": 337.0,
                    "syncedLyrics": null
                },
                {
                    "trackName": "Instant Crush (Cover)",
                    "artistName": "Other Band",
                    "duration": 210.0,
                    "syncedLyrics": "[00:01.00] Cover line"
                },
                {
                    "trackName": "Instant Crush",
                    "artistName": "Daft Punk",
                    "duration": 338.0,
                    "syncedLyrics": "[00:15.20] I didn't want to be the one to forget"
                }
            ]"#,
        )
        .expect("valid json");

        let picked =
            pick_best_lrclib_search_result(&payload, "Instant Crush", "Daft Punk", Some(337))
                .expect("should pick synced match");
        assert!(picked.contains("I didn't want to be the one to forget"));

        // Plain-only / empty results return None.
        let no_synced: Vec<Value> = serde_json::from_str(
            r#"[{"trackName": "Instant Crush", "artistName": "Daft Punk", "duration": 337.0, "syncedLyrics": ""}]"#,
        )
        .expect("valid json");
        assert!(
            pick_best_lrclib_search_result(&no_synced, "Instant Crush", "Daft Punk", Some(337))
                .is_none()
        );
    }

    #[test]
    fn transient_error_does_not_poison_negative_misses() {
        let mut cache = LyricsCache::new();
        let key = track_key("Song", "Artist");
        cache.record_transient_error(key.clone());
        assert!(!cache.negative_misses.contains(&key));
        assert!(cache.transient_backoff.contains_key(&key));
    }
}
