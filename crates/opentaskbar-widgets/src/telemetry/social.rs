//! Opt-in Social widget telemetry (`social_youtube`).
//!
//! Uses official, zero-ban APIs exclusively:
//! - YouTube Data API v3 (`https://www.googleapis.com/youtube/v3/channels`),
//!   authenticating via the `X-Goog-Api-Key` HTTP request header (never in URL query strings).
//!
//! Credentials live strictly in OpenTaskbar's Windows DPAPI secret store
//! (`social_youtube_api_key`) and are never logged or persisted to `settings.json`.
//! Zero network traffic runs until the widget is enabled and configured.

use std::fmt::Write as _;

use serde_json::Value;

use crate::telemetry::{
    Arc, Duration, Instant, Mutex, has_dpapi_secret, loc, read_dpapi_secret, winhttp_json,
};

pub const SOCIAL_YOUTUBE_ID: &str = "social_youtube";
pub const SOCIAL_YOUTUBE_SECRET_KEY: &str = "social_youtube_api_key";

pub const YOUTUBE_API_HOST: &str = "www.googleapis.com";

/// Default automatic polling cadence for social widgets (10 minutes).
pub const SOCIAL_POLL_INTERVAL: Duration = Duration::from_mins(10);
/// Default backoff when an API returns HTTP 429 without a `Retry-After` header.
pub const SOCIAL_RATE_LIMIT_DEFAULT_SECS: u64 = 600;
/// Bounds applied to provider-supplied `Retry-After` headers.
pub const SOCIAL_RATE_LIMIT_MIN_SECS: u64 = 60;
pub const SOCIAL_RATE_LIMIT_MAX_SECS: u64 = 3600;
/// Backoff after transient network / 5xx errors (5 minutes).
pub const SOCIAL_TRANSIENT_RETRY_SECS: u64 = 300;
/// Backoff after 401/403/404 errors (10 minutes).
pub const SOCIAL_AUTH_ERROR_RETRY_SECS: u64 = 600;

/// Failure modes for social API fetches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocialError {
    NotConfigured,
    Unauthorized,
    NotFound,
    RateLimited { retry_after_secs: Option<u32> },
    Network,
    InvalidResponse,
}

impl SocialError {
    /// Localized status key describing this error in chips, tooltips, flyouts, and Settings.
    pub const fn status_key(self) -> &'static str {
        match self {
            Self::NotConfigured => "SocialStatusConfigure",
            Self::Unauthorized => "SocialStatusAuthError",
            Self::NotFound => "SocialStatusNotFound",
            Self::RateLimited { .. } => "SocialStatusRateLimited",
            Self::Network | Self::InvalidResponse => "SocialStatusUnavailable",
        }
    }
}

/// Metrics returned by the YouTube Data API v3 `channels` endpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct YouTubeStats {
    pub title: String,
    pub subscriber_count: u64,
    pub view_count: u64,
    pub video_count: u64,
    pub hidden_subscriber_count: bool,
    /// Canonical `UC...` channel ID (also when the widget was set up with an @handle).
    pub channel_id: String,
    /// The channel's uploads playlist (`UU...`), the source of the latest videos.
    pub uploads_playlist: String,
    /// Newest uploads first (at most [`YOUTUBE_RECENT_VIDEOS`]).
    pub videos: Vec<YouTubeVideo>,
    /// Newest comments on the latest video (at most [`YOUTUBE_RECENT_COMMENTS`]).
    pub comments: Vec<YouTubeComment>,
}

/// Latest uploads fetched per refresh.
pub const YOUTUBE_RECENT_VIDEOS: usize = 3;
/// Latest comments on the newest upload fetched per refresh.
pub const YOUTUBE_RECENT_COMMENTS: usize = 3;

/// One upload with its public statistics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct YouTubeVideo {
    pub id: String,
    pub title: String,
    pub published_unix: Option<i64>,
    pub views: u64,
    /// `None` when the creator hides the count.
    pub likes: Option<u64>,
    /// `None` when comments are turned off.
    pub comments: Option<u64>,
}

/// One top-level comment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct YouTubeComment {
    pub id: String,
    pub video_id: String,
    pub author: String,
    pub text: String,
    pub published_unix: Option<i64>,
    pub likes: u64,
}

/// Per-widget cached telemetry and backoff state.
#[derive(Clone, Debug)]
pub struct SocialWidgetSnapshot<T> {
    pub data: Option<T>,
    pub error: Option<SocialError>,
    pub loading: bool,
    pub last_fetch: Option<Instant>,
    pub retry_at: Option<Instant>,
    pub target_id: String,
    pub generation: u64,
}

impl<T> Default for SocialWidgetSnapshot<T> {
    fn default() -> Self {
        Self {
            data: None,
            error: None,
            loading: false,
            last_fetch: None,
            retry_at: None,
            target_id: String::new(),
            generation: 0,
        }
    }
}

/// Shared runtime cache for the YouTube social widget.
#[derive(Clone, Debug, Default)]
pub struct SocialCache {
    pub youtube: SocialWidgetSnapshot<YouTubeStats>,
}

/// Maps a social widget id to its Windows DPAPI secret store key.
pub fn social_secret_key(widget_id: &str) -> Option<&'static str> {
    match widget_id.trim().to_ascii_lowercase().as_str() {
        "social_youtube" | "socialyoutube" | "youtube" => Some(SOCIAL_YOUTUBE_SECRET_KEY),
        _ => None,
    }
}

/// True when the widget has both a non-empty target ID/handle and a stored DPAPI secret.
pub fn social_is_configured(widget_id: &str, target_id: &str) -> bool {
    !target_id.trim().is_empty() && social_secret_key(widget_id).is_some_and(has_dpapi_secret)
}

/// Formats a follower/subscriber/view count in compact chip form (e.g. `950`, `12.4K`, `1.2M`, `3.4B`).
pub fn format_social_compact_count(count: u64) -> String {
    if count < 1_000 {
        return count.to_string();
    }
    if count < 1_000_000 {
        let tenths = count.saturating_add(50) / 100;
        if tenths >= 10_000 {
            return "1M".to_owned();
        }
        return format_tenths_with_suffix(tenths, 'K');
    }
    if count < 1_000_000_000 {
        let tenths = count.saturating_add(50_000) / 100_000;
        if tenths >= 10_000 {
            return "1B".to_owned();
        }
        return format_tenths_with_suffix(tenths, 'M');
    }
    let tenths = count.saturating_add(50_000_000) / 100_000_000;
    format_tenths_with_suffix(tenths, 'B')
}

fn format_tenths_with_suffix(tenths: u64, suffix: char) -> String {
    let whole = tenths / 10;
    let frac = tenths % 10;
    if frac == 0 {
        format!("{whole}{suffix}")
    } else {
        format!("{whole}.{frac}{suffix}")
    }
}

/// Formats an integer count with ASCII comma thousands grouping (e.g. `12,450`, `1,234,567`).
pub fn format_grouped_count(count: u64) -> String {
    let digits = count.to_string();
    let len = digits.len();
    if len <= 3 {
        return digits;
    }
    let mut out = String::with_capacity(len + (len - 1) / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// RFC 3986 percent-encoding for URL query parameter values.
pub fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Builds the YouTube Data API v3 `channels` request path without embedding secrets in the URL.
///
/// Inputs starting with `@` use `forHandle=<handle>`; channel IDs (`UC...`) use `id=<id>`.
/// Returns `None` if the channel input is empty or contains whitespace/control characters.
pub fn build_youtube_channels_path(channel_input: &str) -> Option<String> {
    let channel = channel_input.trim();
    if channel.is_empty() || channel.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    if let Some(handle) = channel.strip_prefix('@') {
        if handle.is_empty() {
            return None;
        }
        Some(format!(
            "/youtube/v3/channels?part=snippet,statistics,contentDetails&forHandle={}",
            percent_encode_query(handle)
        ))
    } else {
        Some(format!(
            "/youtube/v3/channels?part=snippet,statistics,contentDetails&id={}",
            percent_encode_query(channel)
        ))
    }
}

fn parse_u64_value(value: Option<&Value>) -> Option<u64> {
    let val = value?;
    val.as_u64()
        .or_else(|| val.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

/// Parses a YouTube Data API v3 `channels?part=snippet,statistics` JSON payload.
pub fn parse_youtube_channels_response(body: &str) -> Result<YouTubeStats, SocialError> {
    let root: Value = serde_json::from_str(body).map_err(|_| SocialError::InvalidResponse)?;
    let items = root.get("items").and_then(Value::as_array);
    let Some(items) = items else {
        return Err(if root.get("error").is_some() {
            SocialError::InvalidResponse
        } else {
            SocialError::NotFound
        });
    };
    let Some(first) = items.first() else {
        return Err(SocialError::NotFound);
    };
    let title = first
        .get("snippet")
        .and_then(|snippet| snippet.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(SocialError::InvalidResponse)?
        .to_owned();
    let stats = first
        .get("statistics")
        .and_then(Value::as_object)
        .ok_or(SocialError::InvalidResponse)?;
    let hidden_subscriber_count = stats
        .get("hiddenSubscriberCount")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let subscriber_count = match parse_u64_value(stats.get("subscriberCount")) {
        Some(count) => count,
        None if hidden_subscriber_count => 0,
        None => return Err(SocialError::InvalidResponse),
    };
    let view_count = parse_u64_value(stats.get("viewCount")).unwrap_or(0);
    let video_count = parse_u64_value(stats.get("videoCount")).unwrap_or(0);
    let channel_id = first
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let uploads_playlist = first
        .pointer("/contentDetails/relatedPlaylists/uploads")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok(YouTubeStats {
        title,
        subscriber_count,
        view_count,
        video_count,
        hidden_subscriber_count,
        channel_id,
        uploads_playlist,
        videos: Vec::new(),
        comments: Vec::new(),
    })
}

/// Video IDs of a `playlistItems?part=contentDetails` page, newest first.
pub fn parse_youtube_playlist_video_ids(body: &str) -> Vec<String> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    root.get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.pointer("/contentDetails/videoId")?.as_str())
        .filter(|id| is_youtube_token(id))
        .map(str::to_owned)
        .collect()
}

/// Uploads of a `videos?part=snippet,statistics` payload, in the order of `ids`.
pub fn parse_youtube_videos(body: &str, ids: &[String]) -> Vec<YouTubeVideo> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let items: Vec<&Value> = root
        .get("items")
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default();
    ids.iter()
        .filter_map(|id| {
            let item = items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str()))?;
            let stats = item.get("statistics");
            Some(YouTubeVideo {
                id: id.clone(),
                title: item.pointer("/snippet/title")?.as_str()?.trim().to_owned(),
                published_unix: item
                    .pointer("/snippet/publishedAt")
                    .and_then(Value::as_str)
                    .and_then(crate::telemetry::parse_iso8601_unix_secs),
                views: parse_u64_value(stats.and_then(|s| s.get("viewCount"))).unwrap_or(0),
                likes: parse_u64_value(stats.and_then(|s| s.get("likeCount"))),
                comments: parse_u64_value(stats.and_then(|s| s.get("commentCount"))),
            })
        })
        .collect()
}

/// Top-level comments of a `commentThreads?part=snippet` payload.
pub fn parse_youtube_comments(body: &str) -> Vec<YouTubeComment> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    root.get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let top = item.pointer("/snippet/topLevelComment")?;
            let snippet = top.get("snippet")?;
            let text = snippet
                .get("textDisplay")
                .or_else(|| snippet.get("textOriginal"))?
                .as_str()?
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            Some(YouTubeComment {
                id: top.get("id")?.as_str()?.to_owned(),
                video_id: snippet
                    .get("videoId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                author: snippet
                    .get("authorDisplayName")?
                    .as_str()?
                    .trim()
                    .to_owned(),
                text,
                published_unix: snippet
                    .get("publishedAt")
                    .and_then(Value::as_str)
                    .and_then(crate::telemetry::parse_iso8601_unix_secs),
                likes: parse_u64_value(snippet.get("likeCount")).unwrap_or(0),
            })
        })
        .collect()
}

/// IDs YouTube hands out are URL-safe base64 tokens.
fn is_youtube_token(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// One authenticated GET; the body only for a 2xx answer.
fn youtube_get(path: &str, key: &str) -> Option<String> {
    let (status, body, _) = winhttp_json(
        "GET",
        YOUTUBE_API_HOST,
        path,
        &[("Accept", "application/json"), ("X-Goog-Api-Key", key)],
        None,
    )?;
    (200..300).contains(&status).then_some(body)
}

/// Adds the latest uploads and the newest comments on the latest one. Best effort:
/// a failed call leaves its list empty and keeps the channel metrics.
fn fetch_youtube_recent(stats: &mut YouTubeStats, key: &str) {
    if !is_youtube_token(&stats.uploads_playlist) {
        return;
    }
    let path = format!(
        "/youtube/v3/playlistItems?part=contentDetails&maxResults={YOUTUBE_RECENT_VIDEOS}&playlistId={}",
        stats.uploads_playlist
    );
    let ids = youtube_get(&path, key)
        .map(|body| parse_youtube_playlist_video_ids(&body))
        .unwrap_or_default();
    if ids.is_empty() {
        return;
    }
    let path = format!(
        "/youtube/v3/videos?part=snippet,statistics&id={}",
        ids.join("%2C")
    );
    stats.videos = youtube_get(&path, key)
        .map(|body| parse_youtube_videos(&body, &ids))
        .unwrap_or_default();
    // Comments turned off answer 403; the list then just stays empty.
    if let Some(latest) = stats.videos.first().filter(|v| v.comments.is_some()) {
        let path = format!(
            "/youtube/v3/commentThreads?part=snippet&order=time&textFormat=plainText&maxResults={YOUTUBE_RECENT_COMMENTS}&videoId={}",
            latest.id
        );
        stats.comments = youtube_get(&path, key)
            .map(|body| parse_youtube_comments(&body))
            .unwrap_or_default();
    }
}

/// Maps an HTTP status code and optional `Retry-After` header into a typed social result.
pub fn classify_social_http_response<T>(
    status: u32,
    body: &str,
    retry_after: Option<u32>,
    parse: impl FnOnce(&str) -> Result<T, SocialError>,
) -> Result<T, SocialError> {
    match status {
        200..=299 => parse(body),
        401 | 403 => Err(SocialError::Unauthorized),
        404 => Err(SocialError::NotFound),
        429 => Err(SocialError::RateLimited {
            retry_after_secs: retry_after,
        }),
        _ => Err(SocialError::Network),
    }
}

/// Computes the automatic retry backoff for a failed social API fetch.
///
/// Honors HTTP 429 `Retry-After` headers within bounded limits so rate limits
/// can expire without hammering the API.
pub fn social_retry_delay(error: SocialError) -> Duration {
    let secs = match error {
        SocialError::RateLimited { retry_after_secs } => retry_after_secs
            .map_or(SOCIAL_RATE_LIMIT_DEFAULT_SECS, |s| {
                u64::from(s).clamp(SOCIAL_RATE_LIMIT_MIN_SECS, SOCIAL_RATE_LIMIT_MAX_SECS)
            }),
        SocialError::Unauthorized | SocialError::NotFound | SocialError::NotConfigured => {
            SOCIAL_AUTH_ERROR_RETRY_SECS
        }
        SocialError::Network | SocialError::InvalidResponse => SOCIAL_TRANSIENT_RETRY_SECS,
    };
    Duration::from_secs(secs)
}

/// Synchronous YouTube Data API v3 fetch. Passes the API key strictly via `X-Goog-Api-Key`.
pub fn fetch_youtube_stats(channel_id: &str, api_key: &str) -> Result<YouTubeStats, SocialError> {
    let key = api_key.trim();
    if key.is_empty() || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(SocialError::NotConfigured);
    }
    let path = build_youtube_channels_path(channel_id).ok_or(SocialError::NotConfigured)?;
    let (status, body, retry_after) = winhttp_json(
        "GET",
        YOUTUBE_API_HOST,
        &path,
        &[("Accept", "application/json"), ("X-Goog-Api-Key", key)],
        None,
    )
    .ok_or(SocialError::Network)?;
    let mut stats =
        classify_social_http_response(status, &body, retry_after, parse_youtube_channels_response)?;
    fetch_youtube_recent(&mut stats, key);
    Ok(stats)
}

fn prepare_refresh<T>(
    slot: &mut SocialWidgetSnapshot<T>,
    target_id: &str,
    has_secret: bool,
    force: bool,
    now: Instant,
) -> Option<u64> {
    let trimmed = target_id.trim();
    if trimmed.is_empty() || !has_secret {
        if slot.target_id != trimmed
            || slot.data.is_some()
            || slot.error != Some(SocialError::NotConfigured)
        {
            slot.generation = slot.generation.wrapping_add(1);
            trimmed.clone_into(&mut slot.target_id);
            slot.data = None;
            slot.error = Some(SocialError::NotConfigured);
            slot.loading = false;
            slot.retry_at = None;
        }
        return None;
    }
    if slot.target_id != trimmed {
        slot.generation = slot.generation.wrapping_add(1);
        trimmed.clone_into(&mut slot.target_id);
        slot.data = None;
        slot.error = None;
        slot.last_fetch = None;
        slot.retry_at = None;
        slot.loading = false;
    }
    if slot.loading {
        return None;
    }
    // Strictly respect active 429 rate-limit backoff even on forced Refresh clicks.
    if matches!(slot.error, Some(SocialError::RateLimited { .. }))
        && slot.retry_at.is_some_and(|at| now < at)
    {
        return None;
    }
    if !force {
        if slot.retry_at.is_some_and(|at| now < at) {
            return None;
        }
        if slot
            .last_fetch
            .is_some_and(|at| now.saturating_duration_since(at) < SOCIAL_POLL_INTERVAL)
        {
            return None;
        }
    }
    slot.loading = true;
    Some(slot.generation)
}

fn apply_refresh_result<T>(
    slot: &mut SocialWidgetSnapshot<T>,
    generation: u64,
    result: Result<T, SocialError>,
    now: Instant,
) {
    if slot.generation != generation {
        return;
    }
    slot.loading = false;
    slot.last_fetch = Some(now);
    match result {
        Ok(stats) => {
            slot.data = Some(stats);
            slot.error = None;
            slot.retry_at = None;
        }
        Err(err) => {
            if matches!(
                err,
                SocialError::NotConfigured | SocialError::Unauthorized | SocialError::NotFound
            ) {
                slot.data = None;
            }
            slot.error = Some(err);
            slot.retry_at = Some(now + social_retry_delay(err));
        }
    }
}

/// Refreshes the cached YouTube channel metrics off the UI thread (10-minute cadence).
pub fn refresh_youtube(cache: &Arc<Mutex<SocialCache>>, channel_id: &str, force: bool) {
    refresh_youtube_with_notify(cache, channel_id, force, None);
}

/// Refreshes cached YouTube metrics off the UI thread and invokes `on_complete` when done.
pub fn refresh_youtube_with_notify(
    cache: &Arc<Mutex<SocialCache>>,
    channel_id: &str,
    force: bool,
    on_complete: Option<Box<dyn FnOnce() + Send>>,
) {
    let has_secret = has_dpapi_secret(SOCIAL_YOUTUBE_SECRET_KEY);
    let now = Instant::now();
    let generation = {
        let Ok(mut guard) = cache.lock() else {
            return;
        };
        prepare_refresh(&mut guard.youtube, channel_id, has_secret, force, now)
    };
    let Some(generation) = generation else {
        return;
    };
    let target = channel_id.trim().to_owned();
    let cache_ref = Arc::clone(cache);
    let mut on_complete = on_complete;
    let notify_cb = on_complete.take();
    let spawned = std::thread::Builder::new()
        .name("otb-social-youtube".to_owned())
        .spawn(move || {
            let result = match read_dpapi_secret(SOCIAL_YOUTUBE_SECRET_KEY) {
                Some(key) => fetch_youtube_stats(&target, &key),
                None => Err(SocialError::NotConfigured),
            };
            if let Ok(mut guard) = cache_ref.lock() {
                apply_refresh_result(&mut guard.youtube, generation, result, Instant::now());
            }
            if let Some(cb) = notify_cb {
                cb();
            }
        })
        .is_ok();
    if !spawned && let Ok(mut guard) = cache.lock() {
        apply_refresh_result(
            &mut guard.youtube,
            generation,
            Err(SocialError::Network),
            Instant::now(),
        );
    }
}

/// Runs a live connection check from the Settings drawer using the DPAPI-stored secret.
pub fn test_social_connection(widget_id: &str, target_id: &str) -> (bool, String) {
    match widget_id {
        SOCIAL_YOUTUBE_ID => {
            let Some(key) = read_dpapi_secret(SOCIAL_YOUTUBE_SECRET_KEY) else {
                return (false, loc::t("SocialStatusConfigure"));
            };
            match fetch_youtube_stats(target_id, &key) {
                Ok(stats) => {
                    let count = if stats.hidden_subscriber_count {
                        "—".to_owned()
                    } else {
                        format_social_compact_count(stats.subscriber_count)
                    };
                    (true, format!("{} · {count}", stats.title))
                }
                Err(err) => (false, loc::t(err.status_key())),
            }
        }
        _ => (false, loc::t("SocialStatusUnavailable")),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/social_tests.rs"]
mod tests;
