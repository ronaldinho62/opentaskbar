//! Release tracker widget data: the latest release of each repository the user
//! follows, on GitHub or on any Gitea / Forgejo server (such as `git.gtahub.st`).
//!
//! Nothing is requested until the widget is enabled and has repositories. A refresh
//! reads one small page of releases per repository on a single background thread,
//! at most every [`RELEASES_AUTO_REFRESH`] in the background and at most every
//! [`RELEASES_OPEN_REFRESH`] when the flyout opens. GitHub's anonymous limit (60
//! requests an hour) is respected: a rate-limit reply pauses GitHub requests until
//! the limit window is over, and the GitHub Activity widget's token is used when one
//! is saved.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::telemetry::*;

/// Widget id of the release tracker.
pub const RELEASES_ID: &str = "releases";
/// Widget extras key holding the followed repositories.
pub const RELEASE_REPOS_SETTING: &str = "ReleaseRepos";
/// Most repositories one widget follows.
pub const RELEASES_MAX_REPOS: usize = 20;
/// Background refresh cadence.
pub const RELEASES_AUTO_REFRESH: Duration = Duration::from_mins(30);
/// Opening the flyout refreshes data older than this.
pub const RELEASES_OPEN_REFRESH: Duration = Duration::from_mins(5);
/// The refresh button never asks more often than this.
pub const RELEASES_MANUAL_REFRESH: Duration = Duration::from_secs(30);
/// Pause after GitHub reports its rate limit.
const GITHUB_RATE_PAUSE: Duration = Duration::from_mins(20);
const GITHUB_HOST: &str = "github.com";
const MAX_RELEASES_BODY: usize = 2 * 1024 * 1024;
const SEEN_FILE: &str = "release_tracker_seen.json";

/// A followed repository.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RepoRef {
    /// Lowercase host, `github.com` for GitHub.
    pub host: String,
    pub owner: String,
    pub name: String,
}

impl RepoRef {
    #[must_use]
    pub fn is_github(&self) -> bool {
        self.host == GITHUB_HOST
    }

    /// Stable identity used for the seen-release store.
    #[must_use]
    pub fn key(&self) -> String {
        format!(
            "{}/{}/{}",
            self.host,
            self.owner.to_ascii_lowercase(),
            self.name.to_ascii_lowercase()
        )
    }

    /// `owner/name`, as shown in the flyout.
    #[must_use]
    pub fn display(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    /// The repository's releases page.
    #[must_use]
    pub fn releases_url(&self) -> String {
        format!(
            "https://{}/{}/{}/releases",
            self.host, self.owner, self.name
        )
    }

    /// How the repository is written back into the setting.
    #[must_use]
    pub fn setting_text(&self) -> String {
        if self.is_github() {
            self.display()
        } else {
            format!("{}/{}", self.host, self.display())
        }
    }

    fn api_request(&self) -> (String, String) {
        if self.is_github() {
            (
                "api.github.com".to_owned(),
                format!("/repos/{}/{}/releases?per_page=5", self.owner, self.name),
            )
        } else {
            (
                self.host.clone(),
                format!(
                    "/api/v1/repos/{}/{}/releases?limit=5&draft=false",
                    self.owner, self.name
                ),
            )
        }
    }
}

fn valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 100
        && segment != "."
        && segment != ".."
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn valid_host(host: &str) -> bool {
    host.contains('.')
        && host.len() <= 253
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.'))
}

/// Reads one repository from a URL (`https://git.gtahub.st/owner/name`, with or
/// without `/releases`, `.git` or a trailing slash), `host/owner/name`, or a bare
/// `owner/name`, which means GitHub.
#[must_use]
pub fn parse_repo_ref(raw: &str) -> Option<RepoRef> {
    let mut text = raw.trim();
    for scheme in ["https://", "http://"] {
        if text.len() >= scheme.len() && text[..scheme.len()].eq_ignore_ascii_case(scheme) {
            text = &text[scheme.len()..];
        }
    }
    let text = text.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = text.split('/').filter(|p| !p.is_empty()).collect();
    let (host, rest) = match parts.first() {
        Some(first) if first.contains('.') => {
            let host = first.to_ascii_lowercase();
            let host = host
                .strip_prefix("www.")
                .map_or(host.clone(), str::to_owned);
            (host, &parts[1..])
        }
        Some(_) => (GITHUB_HOST.to_owned(), &parts[..]),
        None => return None,
    };
    let owner = *rest.first()?;
    let name = rest.get(1)?.trim_end_matches(".git");
    (valid_host(&host) && valid_segment(owner) && valid_segment(name)).then(|| RepoRef {
        host,
        owner: owner.to_owned(),
        name: name.to_owned(),
    })
}

/// Normalizes, de-duplicates and caps the repository list.
#[must_use]
pub fn normalize_repo_refs<S: AsRef<str>>(items: &[S]) -> Vec<RepoRef> {
    let mut out: Vec<RepoRef> = Vec::new();
    for item in items {
        if let Some(repo) = parse_repo_ref(item.as_ref())
            && !out.iter().any(|known| known.key() == repo.key())
        {
            out.push(repo);
            if out.len() >= RELEASES_MAX_REPOS {
                break;
            }
        }
    }
    out
}

/// Reads the followed repositories from the setting value: a JSON array, or one
/// string separated by commas, spaces or new lines.
#[must_use]
pub fn repo_refs_from_value(value: Option<&Value>) -> Vec<RepoRef> {
    match value {
        Some(Value::Array(items)) => {
            let owned: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            normalize_repo_refs(&owned)
        }
        Some(Value::String(text)) => {
            let parts: Vec<&str> = text
                .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                .collect();
            normalize_repo_refs(&parts)
        }
        _ => Vec::new(),
    }
}

/// One release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub name: String,
    /// Unix seconds; `0` when the server sent no date.
    pub published: i64,
    pub url: String,
    pub prerelease: bool,
}

/// Why a repository has no fresh data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseError {
    NotFound,
    RateLimited,
    Failed,
}

impl ReleaseError {
    #[must_use]
    pub const fn status_key(self) -> &'static str {
        match self {
            Self::NotFound => "ReleasesRepoNotFound",
            Self::RateLimited => "ReleasesRateLimited",
            Self::Failed => "ReleasesFetchFailed",
        }
    }
}

/// What is known about one followed repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoReleases {
    pub repo: RepoRef,
    /// Newest non-draft release; kept from the last good reading when a refresh fails.
    pub latest: Option<ReleaseInfo>,
    /// Releases returned in the last reading (newest first), at most five.
    pub recent: usize,
    /// The repository answered and has no release yet.
    pub no_releases: bool,
    pub error: Option<ReleaseError>,
    /// Whether any reading finished for this repository.
    pub fetched: bool,
    /// The repository's picture (its own, else its owner's) as premultiplied BGRA.
    pub avatar: Option<Avatar>,
}

/// A decoded picture: width, height and premultiplied BGRA pixels.
pub type Avatar = Arc<(u32, u32, Vec<u8>)>;

/// Pictures by repository key; `None` once a download failed. Kept for the session.
fn avatars() -> &'static Mutex<HashMap<String, Option<Avatar>>> {
    static AVATARS: OnceLock<Mutex<HashMap<String, Option<Avatar>>>> = OnceLock::new();
    AVATARS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn known_avatar(key: &str) -> Option<Avatar> {
    avatars().lock().ok()?.get(key).cloned().flatten()
}

/// The picture URL of `repo`: the GitHub owner's (no API call), or for Gitea /
/// Forgejo the repository's own picture, else its owner's.
fn avatar_url(repo: &RepoRef) -> Option<String> {
    if repo.is_github() {
        return Some(format!("https://github.com/{}.png?size=64", repo.owner));
    }
    let path = format!("/api/v1/repos/{}/{}", repo.owner, repo.name);
    let (status, body) = winhttp_get(&repo.host, &path, &[("Accept", "application/json")])?;
    if !(200..=299).contains(&status) {
        return None;
    }
    let value: Value = serde_json::from_str(&body).ok()?;
    let own = value
        .get("avatar_url")
        .and_then(Value::as_str)
        .unwrap_or("");
    let owner = value
        .pointer("/owner/avatar_url")
        .and_then(Value::as_str)
        .unwrap_or("");
    let url = if own.is_empty() { owner } else { own };
    url.starts_with("https://").then(|| url.to_owned())
}

/// Edge of the decoded owner picture, in pixels.
const AVATAR_PX: u32 = 112;

/// Downloads the owner picture and cuts it to an anti-aliased circle.
fn fetch_avatar(url: &str) -> Option<std::sync::Arc<(u32, u32, Vec<u8>)>> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let mut cfg = opentaskbar_platform::http::HttpCfg::new(HTTP_USER_AGENT);
    cfg.port = HTTPS_PORT;
    cfg.follow_redirects = true;
    cfg.max_response_bytes = Some(2 * 1024 * 1024);
    let mut bytes = Vec::new();
    let (status, _) =
        opentaskbar_platform::http::request_with_meta(&cfg, host, path, "GET", false, |chunk| {
            bytes.extend_from_slice(chunk);
            true
        })?;
    if !(200..=299).contains(&status) {
        return None;
    }
    let img = image::load_from_memory(&bytes).ok()?;
    let mut img = image::imageops::resize(
        &img.to_rgba8(),
        AVATAR_PX,
        AVATAR_PX,
        image::imageops::FilterType::Triangle,
    );
    circle_mask(&mut img);
    Some(crate::artwork::rgba_to_premultiplied_bgra(img))
}

/// Clears everything outside the inscribed circle, with a one-pixel soft edge.
fn circle_mask(img: &mut image::RgbaImage) {
    let r = img.width().min(img.height()) as f32 / 2.0;
    let (cx, cy) = (img.width() as f32 / 2.0, img.height() as f32 / 2.0);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
        let cover = (r - d + 0.5).clamp(0.0, 1.0);
        px.0[3] = (f32::from(px.0[3]) * cover).round() as u8;
    }
}

/// Downloads the pictures not tried yet this session.
fn fetch_missing_avatars(repos: &[RepoRef]) {
    for repo in repos {
        let key = repo.key();
        if avatars().lock().is_ok_and(|map| map.contains_key(&key)) {
            continue;
        }
        let avatar = avatar_url(repo).and_then(|url| fetch_avatar(&url));
        if let Ok(mut map) = avatars().lock() {
            map.insert(key, avatar);
        }
    }
}

/// Shared release tracker state.
#[derive(Clone, Debug, Default)]
pub struct ReleasesCache {
    pub repos: Vec<RepoReleases>,
    requested_key: String,
    pub last_fetch: Option<Instant>,
    pub loading: bool,
    github_paused_until: Option<Instant>,
    generation: u64,
}

impl ReleasesCache {
    /// Repositories ordered by their latest release, newest first; those without a
    /// release follow in the configured order.
    #[must_use]
    pub fn sorted(&self) -> Vec<RepoReleases> {
        let mut repos = self.repos.clone();
        repos.sort_by_key(|r| {
            std::cmp::Reverse(r.latest.as_ref().map_or(i64::MIN, |l| l.published))
        });
        repos
    }
}

/// The shared cache.
pub fn releases_cache() -> &'static Arc<Mutex<ReleasesCache>> {
    static CACHE: OnceLock<Arc<Mutex<ReleasesCache>>> = OnceLock::new();
    CACHE.get_or_init(|| Arc::new(Mutex::new(ReleasesCache::default())))
}

type ReleasesListener = dyn Fn() + Send + Sync;

fn listener_slot() -> &'static Mutex<Vec<std::sync::Weak<ReleasesListener>>> {
    static LISTENERS: OnceLock<Mutex<Vec<std::sync::Weak<ReleasesListener>>>> = OnceLock::new();
    LISTENERS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Calls `listener` after every refresh, while the caller keeps its `Arc`.
pub fn subscribe_releases_updates(listener: &Arc<ReleasesListener>) {
    let mut list = listener_slot()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    list.retain(|l| l.strong_count() > 0);
    if !list
        .iter()
        .any(|l| std::ptr::addr_eq(l.as_ptr(), Arc::as_ptr(listener)))
    {
        list.push(Arc::downgrade(listener));
    }
}

/// Calls every subscribed listener (also used when installed versions change).
pub fn notify_releases() {
    let live: Vec<_> = {
        let mut list = listener_slot()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        list.retain(|l| l.strong_count() > 0);
        list.iter().filter_map(std::sync::Weak::upgrade).collect()
    };
    for listener in live {
        listener();
    }
}

/// Starts a refresh when the data is older than `max_age` (and no refresh runs).
/// Returns at once; with no repositories it clears the cache and touches no network.
pub fn refresh_releases(repos: &[RepoRef], max_age: Duration) {
    let cache = releases_cache();
    let key = repos.iter().map(RepoRef::key).collect::<Vec<_>>().join(",");
    let generation = {
        let mut guard = cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if repos.is_empty() {
            let generation = guard.generation.wrapping_add(1);
            *guard = ReleasesCache {
                generation,
                ..ReleasesCache::default()
            };
            return;
        }
        let changed = guard.requested_key != key;
        if changed {
            // Keep what is known about repositories that are still followed.
            let mut known: HashMap<String, RepoReleases> =
                guard.repos.drain(..).map(|r| (r.repo.key(), r)).collect();
            guard.repos = repos
                .iter()
                .map(|repo| {
                    known.remove(&repo.key()).unwrap_or_else(|| RepoReleases {
                        repo: repo.clone(),
                        latest: None,
                        recent: 0,
                        no_releases: false,
                        error: None,
                        fetched: false,
                        avatar: known_avatar(&repo.key()),
                    })
                })
                .collect();
            guard.requested_key = key;
        }
        let stale = guard.last_fetch.is_none_or(|at| at.elapsed() >= max_age);
        if guard.loading || !(stale || changed) {
            return;
        }
        guard.loading = true;
        guard.generation = guard.generation.wrapping_add(1);
        guard.generation
    };
    let repos = repos.to_vec();
    let spawned = std::thread::Builder::new()
        .name("otb-releases".to_owned())
        .spawn(move || fetch_all(&repos, generation));
    if spawned.is_err() {
        let mut guard = cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.loading = false;
    }
}

fn fetch_all(repos: &[RepoRef], generation: u64) {
    let cache = releases_cache();
    let paused_until = cache.lock().ok().and_then(|g| g.github_paused_until);
    let mut github_paused = paused_until.is_some_and(|until| Instant::now() < until);
    let token = read_dpapi_secret(GITHUB_ACTIVITY_TOKEN_SECRET).filter(|t| !t.trim().is_empty());
    let mut results = Vec::with_capacity(repos.len());
    for repo in repos {
        let outcome = if repo.is_github() && github_paused {
            Err(ReleaseError::RateLimited)
        } else {
            fetch_repo(repo, token.as_deref())
        };
        if repo.is_github() && outcome == Err(ReleaseError::RateLimited) && !github_paused {
            github_paused = true;
            if let Ok(mut guard) = cache.lock() {
                guard.github_paused_until = Some(Instant::now() + GITHUB_RATE_PAUSE);
            }
        }
        results.push((repo.key(), outcome));
    }
    fetch_missing_avatars(repos);
    {
        let mut guard = cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.generation != generation {
            return;
        }
        let mut seen = load_seen();
        let mut seen_changed = false;
        for (key, outcome) in results {
            let Some(entry) = guard.repos.iter_mut().find(|r| r.repo.key() == key) else {
                continue;
            };
            entry.fetched = true;
            entry.avatar = known_avatar(&key);
            match outcome {
                Ok(releases) => {
                    entry.error = None;
                    entry.no_releases = releases.is_empty();
                    entry.recent = releases.len();
                    entry.latest = releases.into_iter().next();
                    // The first reading of a repository is its baseline: only releases
                    // published after it count as new.
                    if let Some(latest) = &entry.latest
                        && !seen.contains_key(&key)
                    {
                        seen.insert(key.clone(), latest.tag.clone());
                        seen_changed = true;
                    }
                }
                Err(error) => entry.error = Some(error),
            }
        }
        guard.loading = false;
        guard.last_fetch = Some(Instant::now());
        drop(guard);
        if seen_changed {
            save_seen(&seen);
        }
    }
    notify_releases();
}

fn fetch_repo(
    repo: &RepoRef,
    github_token: Option<&str>,
) -> Result<Vec<ReleaseInfo>, ReleaseError> {
    let (host, path) = repo.api_request();
    let authorization = github_token.map(|t| format!("Bearer {t}"));
    let mut headers: Vec<(&str, &str)> = vec![("Accept", "application/json")];
    if repo.is_github() {
        headers[0] = ("Accept", "application/vnd.github+json");
        headers.push(("X-GitHub-Api-Version", "2022-11-28"));
        if let Some(auth) = authorization.as_deref() {
            headers.push(("Authorization", auth));
        }
    }
    let (status, body) = winhttp_get(&host, &path, &headers).ok_or(ReleaseError::Failed)?;
    if body.len() > MAX_RELEASES_BODY {
        return Err(ReleaseError::Failed);
    }
    match status {
        200..=299 => {
            let value: Value = serde_json::from_str(&body).map_err(|_| ReleaseError::Failed)?;
            Ok(parse_releases(&value))
        }
        404 => Err(ReleaseError::NotFound),
        429 => Err(ReleaseError::RateLimited),
        403 if body.to_ascii_lowercase().contains("rate limit") => Err(ReleaseError::RateLimited),
        _ => Err(ReleaseError::Failed),
    }
}

/// Reads a GitHub or Gitea / Forgejo release list, newest first, without drafts.
#[must_use]
pub fn parse_releases(value: &Value) -> Vec<ReleaseInfo> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let text = |item: &Value, key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let mut releases: Vec<ReleaseInfo> = items
        .iter()
        .filter(|item| !item.get("draft").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|item| {
            let tag = text(item, "tag_name");
            if tag.is_empty() {
                return None;
            }
            let published = ["published_at", "created_at"]
                .iter()
                .find_map(|key| {
                    item.get(*key)
                        .and_then(Value::as_str)
                        .and_then(parse_iso8601_unix_secs)
                })
                .unwrap_or(0);
            Some(ReleaseInfo {
                name: text(item, "name"),
                url: text(item, "html_url"),
                prerelease: item
                    .get("prerelease")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                tag,
                published,
            })
        })
        .collect();
    releases.sort_by_key(|r| std::cmp::Reverse(r.published));
    releases
}

// ---- Seen releases (what counts as "new") ----

fn seen_path() -> std::path::PathBuf {
    opentaskbar_core::paths::shared_app_data_dir().join(SEEN_FILE)
}

fn load_seen() -> HashMap<String, String> {
    std::fs::read_to_string(seen_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_seen(seen: &HashMap<String, String>) {
    let path = seen_path();
    let Ok(text) = serde_json::to_string_pretty(seen) else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Keys of repositories whose latest release the user has not seen yet.
#[must_use]
pub fn releases_unseen_keys() -> Vec<String> {
    let seen = load_seen();
    let Ok(cache) = releases_cache().lock() else {
        return Vec::new();
    };
    unseen_keys(&cache.repos, &seen)
}

/// The repositories in `repos` whose latest tag differs from the seen one.
#[must_use]
pub fn unseen_keys<S: std::hash::BuildHasher>(
    repos: &[RepoReleases],
    seen: &HashMap<String, String, S>,
) -> Vec<String> {
    repos
        .iter()
        .filter_map(|r| {
            let latest = r.latest.as_ref()?;
            let key = r.repo.key();
            seen.get(&key)
                .is_some_and(|tag| *tag != latest.tag)
                .then_some(key)
        })
        .collect()
}

/// Records every repository's latest release as seen.
pub fn mark_releases_seen() {
    let mut seen = load_seen();
    let mut changed = false;
    if let Ok(cache) = releases_cache().lock() {
        for repo in &cache.repos {
            if let Some(latest) = &repo.latest {
                let key = repo.repo.key();
                if seen.get(&key) != Some(&latest.tag) {
                    seen.insert(key, latest.tag.clone());
                    changed = true;
                }
            }
        }
    }
    if changed {
        save_seen(&seen);
        notify_releases();
    }
}

/// "3 days ago"-style age of a release, from the localization keys
/// `ReleasesJustNow` / `ReleasesMinutesAgo` / `...HoursAgo` / `...DaysAgo` /
/// `...MonthsAgo` / `...YearsAgo`: returns the key and its number.
#[must_use]
pub fn release_age_parts(published: i64, now: i64) -> (&'static str, i64) {
    let secs = (now - published).max(0);
    match secs {
        0..60 => ("ReleasesJustNow", 0),
        60..3_600 => ("ReleasesMinutesAgo", secs / 60),
        3_600..86_400 => ("ReleasesHoursAgo", secs / 3_600),
        86_400..2_592_000 => ("ReleasesDaysAgo", secs / 86_400),
        2_592_000..31_536_000 => ("ReleasesMonthsAgo", secs / 2_592_000),
        _ => ("ReleasesYearsAgo", secs / 31_536_000),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/releases_tests.rs"]
mod tests;
