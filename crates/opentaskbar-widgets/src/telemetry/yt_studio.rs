//! YT Studio widget (`yt_studio`): the channel owner's own YouTube Studio numbers.
//!
//! Signs in once with Google (OAuth 2.0 installed-app flow on a loopback port, PKCE)
//! using an OAuth client the user creates in Google Cloud. The refresh token, client ID
//! and client secret live in DPAPI secrets only. Each refresh reads:
//! - YouTube Data API v3 `channels?mine=true` (name and lifetime totals),
//! - YouTube Analytics API v2 reports for the last 28 days and the 28 days before
//!   (views, watch time, subscribers gained and lost, estimated revenue when the
//!   channel is monetized), and the most viewed videos of the last 48 hours,
//! - optionally the public Kick channel of the user.

use crate::telemetry::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write as _};

pub const YT_STUDIO_ID: &str = "yt_studio";
pub const YT_STUDIO_CLIENT_ID_KEY: &str = "ytstudio_client_id";
pub const YT_STUDIO_CLIENT_SECRET_KEY: &str = "ytstudio_client_secret";
const YT_STUDIO_REFRESH_TOKEN_KEY: &str = "ytstudio_refresh_token";
/// `settings.extra` key of the user's own Kick channel slug.
pub const YT_STUDIO_KICK_SETTING: &str = "ytstudio_kick_channel";
/// `settings.extra` key: top content rows open YouTube on click (else they expand).
pub const YT_STUDIO_OPEN_LINKS_SETTING: &str = "ytstudio_open_links";

const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_HOST: &str = "oauth2.googleapis.com";
const YT_ANALYTICS_HOST: &str = "youtubeanalytics.googleapis.com";
const YT_STUDIO_SCOPES: &str = "https://www.googleapis.com/auth/youtube.readonly https://www.googleapis.com/auth/yt-analytics.readonly https://www.googleapis.com/auth/yt-analytics-monetary.readonly";
/// Automatic refresh cadence of the widget.
pub const YT_STUDIO_REFRESH_SECS: u64 = 15 * 60;
/// How long the browser sign-in may take.
const YT_STUDIO_SIGN_IN_SECS: u64 = 300;

/// One 28-day window of channel analytics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct YtStudioSummary {
    pub views: u64,
    pub watch_hours: f64,
    pub subscribers_net: i64,
    /// `None` when the channel is not monetized (or revenue is not shared).
    pub revenue: Option<f64>,
}

/// What a slice of the channel's views was: YouTube Analytics' `creatorContentType`.
/// Channel posts have no content type of their own, so they fall under `Other`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum YtStudioContentType {
    #[default]
    Video,
    Shorts,
    Live,
    Story,
    Other,
}

impl YtStudioContentType {
    #[must_use]
    pub fn from_api(value: &str) -> Self {
        match value.trim().to_ascii_uppercase().as_str() {
            "VIDEO_ON_DEMAND" => Self::Video,
            "SHORTS" => Self::Shorts,
            "LIVE_STREAM" => Self::Live,
            "STORY" => Self::Story,
            _ => Self::Other,
        }
    }
}

/// 28-day metrics of one content type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct YtStudioTypeStats {
    pub kind: YtStudioContentType,
    pub views: u64,
    pub watch_minutes: f64,
    pub avg_view_secs: u64,
    pub likes: u64,
    pub shares: u64,
    /// Views of the previous 28 days, when that report answered.
    pub previous_views: Option<u64>,
}

/// One past Kick broadcast (its VOD).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KickVod {
    pub title: String,
    /// UTC start, Unix seconds.
    pub started_unix: i64,
    pub duration_secs: u64,
    /// Viewer count Kick reports for the broadcast.
    pub viewers: u64,
    /// Views of the recording.
    pub views: u64,
    pub category: String,
    /// Id of the recording page (`kick.com/<slug>/videos/<uuid>`).
    pub video_uuid: String,
}

/// The extra Kick data the widget's Kick page shows next to [`KickChannelStatus`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KickProfile {
    pub verified: bool,
    pub avatar_url: String,
    /// Profile picture cut to a circle, premultiplied BGRA.
    pub avatar: Option<std::sync::Arc<(u32, u32, Vec<u8>)>>,
    /// UTC start of the running broadcast, Unix seconds.
    pub live_started_unix: Option<i64>,
    /// Latest broadcasts first.
    pub vods: Vec<KickVod>,
}

/// Broadcasts the Kick page lists at most.
pub const KICK_VOD_LIMIT: usize = 20;

/// Reads the verified mark, the profile picture and the running broadcast's start
/// from a `/api/v2/channels/<slug>` body.
#[must_use]
pub fn parse_kick_profile(body: &str) -> Option<KickProfile> {
    let root: serde_json::Value = serde_json::from_str(body).ok()?;
    let avatar_url = root
        .get("user")
        .and_then(|user| user.get("profile_pic"))
        .and_then(serde_json::Value::as_str)
        .filter(|url| url.starts_with("https://"))
        .unwrap_or_default()
        .to_owned();
    let live_started_unix = root
        .get("livestream")
        .filter(|stream| stream.is_object())
        .and_then(|stream| {
            stream
                .get("start_time")
                .or_else(|| stream.get("created_at"))
        })
        .and_then(serde_json::Value::as_str)
        .and_then(parse_iso8601_unix_secs);
    Some(KickProfile {
        verified: root
            .get("verified")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        avatar_url,
        avatar: None,
        live_started_unix,
        vods: Vec::new(),
    })
}

/// Reads finished broadcasts from a `/api/v2/channels/<slug>/videos` body, latest first.
#[must_use]
pub fn parse_kick_vods(body: &str) -> Vec<KickVod> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(body)
    else {
        return Vec::new();
    };
    let text = |v: &serde_json::Value, key: &str| {
        v.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_owned()
    };
    let number = |v: &serde_json::Value, key: &str| {
        v.get(key)
            .and_then(|n| n.as_u64().or_else(|| n.as_str()?.parse().ok()))
            .unwrap_or(0)
    };
    let mut vods: Vec<KickVod> = items
        .iter()
        .filter(|item| item.get("is_live").and_then(serde_json::Value::as_bool) != Some(true))
        .filter_map(|item| {
            let started_unix = item
                .get("start_time")
                .or_else(|| item.get("created_at"))
                .and_then(serde_json::Value::as_str)
                .and_then(parse_iso8601_unix_secs)?;
            let video = item.get("video");
            Some(KickVod {
                title: text(item, "session_title"),
                started_unix,
                // Kick reports the duration in milliseconds.
                duration_secs: number(item, "duration") / 1000,
                viewers: number(item, "viewer_count"),
                views: video
                    .map_or(0, |v| number(v, "views"))
                    .max(number(item, "views")),
                category: item
                    .get("categories")
                    .and_then(serde_json::Value::as_array)
                    .and_then(|list| list.first())
                    .map(|c| text(c, "name"))
                    .unwrap_or_default(),
                video_uuid: video.map(|v| text(v, "uuid")).unwrap_or_default(),
            })
        })
        .collect();
    vods.sort_by_key(|vod| std::cmp::Reverse(vod.started_unix));
    vods.truncate(KICK_VOD_LIMIT);
    vods
}

fn kick_get(path: &str) -> Option<String> {
    let (status, body, _) = winhttp_json(
        "GET",
        KICK_API_HOST,
        path,
        &[("Accept", "application/json")],
        None,
    )?;
    (status == 200).then_some(body)
}

/// Fetches the channel status and the Kick page's profile, reusing `previous`'s decoded
/// picture while its URL is unchanged.
fn fetch_kick_page(
    slug: &str,
    previous: Option<&KickProfile>,
) -> Option<(KickChannelStatus, KickProfile)> {
    let body = kick_get(&format!("/api/v2/channels/{slug}"))?;
    let status = parse_kick_channel_json(&body, slug)?;
    let mut profile = parse_kick_profile(&body).unwrap_or_default();
    profile.vods = kick_get(&format!("/api/v2/channels/{slug}/videos"))
        .map(|body| parse_kick_vods(&body))
        .unwrap_or_default();
    profile.avatar = match previous {
        Some(prev) if prev.avatar_url == profile.avatar_url && prev.avatar.is_some() => {
            prev.avatar.clone()
        }
        _ if profile.avatar_url.is_empty() => None,
        _ => fetch_avatar(&profile.avatar_url),
    };
    Some((status, profile))
}

/// Everything the widget shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct YtStudioData {
    pub title: String,
    pub channel_id: String,
    pub subscribers: u64,
    pub total_views: u64,
    pub videos: u64,
    pub current: Option<YtStudioSummary>,
    pub previous: Option<YtStudioSummary>,
    /// ISO 4217 code of `YtStudioSummary::revenue`.
    pub currency: String,
    /// Views by content type over the summary window, most viewed first.
    pub content_types: Vec<YtStudioTypeStats>,
    /// Subscriber count from the lifetime Analytics totals, kept only when it agrees
    /// with the Data API's rounded `subscribers`.
    pub subscribers_exact: Option<u64>,
    pub kick: Option<KickChannelStatus>,
    /// The Kick page's picture, broadcasts and live start (with `kick`).
    pub kick_profile: Option<KickProfile>,
    /// Channel picture URL from the Data API snippet.
    pub avatar_url: String,
    /// Channel picture cut to a circle, premultiplied BGRA.
    pub avatar: Option<std::sync::Arc<(u32, u32, Vec<u8>)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YtStudioError {
    /// No OAuth client saved yet.
    NotConfigured,
    /// OAuth client saved but no Google sign-in.
    NotConnected,
    /// The sign-in was revoked or expired: sign in again.
    AuthExpired,
    Network,
    Api,
}

impl YtStudioError {
    pub fn status_key(self) -> &'static str {
        match self {
            Self::NotConfigured => "SocialStatusConfigure",
            Self::NotConnected => "YtStudioSignInNeeded",
            Self::AuthExpired => "YtStudioSignInAgain",
            Self::Network | Self::Api => "SocialStatusUnavailable",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct YtStudioCache {
    pub data: Option<YtStudioData>,
    pub error: Option<YtStudioError>,
    pub loading: bool,
    pub last_fetch: Option<Instant>,
    pub retry_at: Option<Instant>,
}

/// The process-wide cache of the widget.
pub fn yt_studio_cache() -> &'static Mutex<YtStudioCache> {
    static CACHE: OnceLock<Mutex<YtStudioCache>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// Whether an OAuth client is saved.
pub fn yt_studio_has_client() -> bool {
    has_dpapi_secret(YT_STUDIO_CLIENT_ID_KEY) && has_dpapi_secret(YT_STUDIO_CLIENT_SECRET_KEY)
}

/// Whether the user signed in with Google.
pub fn yt_studio_signed_in() -> bool {
    has_dpapi_secret(YT_STUDIO_REFRESH_TOKEN_KEY)
}

/// Forgets the Google sign-in (the OAuth client stays).
pub fn yt_studio_sign_out() {
    clear_dpapi_secret(YT_STUDIO_REFRESH_TOKEN_KEY);
    *access_token_slot()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    let mut cache = yt_studio_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *cache = YtStudioCache::default();
}

// ---- OAuth ----

fn random_token(bytes: usize) -> String {
    let mut out = Vec::with_capacity(bytes);
    while out.len() < bytes {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default(),
        );
        hasher.write_usize(out.len());
        out.extend_from_slice(&hasher.finish().to_le_bytes());
    }
    out.truncate(bytes);
    base64url(&out)
}

/// Unpadded base64url (RFC 4648 §5), as PKCE wants.
fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        let chars = chunk.len() + 1;
        for i in 0..chars {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

fn pkce_challenge(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

fn form_encode(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", percent_encode_query(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The value of `key` in a `a=1&b=2` query string, percent-decoded.
fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| percent_decode(v))
    })
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
                out.push(b'%');
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn token_request(form: &str) -> Result<Value, YtStudioError> {
    let (status, body, _) = winhttp_json(
        "POST",
        GOOGLE_TOKEN_HOST,
        "/token",
        &[
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Accept", "application/json"),
        ],
        Some(form),
    )
    .ok_or(YtStudioError::Network)?;
    let json: Value = serde_json::from_str(&body).map_err(|_| YtStudioError::Api)?;
    match status {
        200..=299 => Ok(json),
        400 | 401 => Err(YtStudioError::AuthExpired),
        _ => Err(YtStudioError::Api),
    }
}

/// Signs in with Google in the browser and stores the refresh token. Blocks until the
/// browser returns (or five minutes pass); call it off the UI thread. `open` opens the
/// sign-in page. `done_page` is the text the browser shows afterwards.
pub fn yt_studio_sign_in(open: impl FnOnce(&str), done_page: &str) -> Result<(), YtStudioError> {
    let client_id =
        read_dpapi_secret(YT_STUDIO_CLIENT_ID_KEY).ok_or(YtStudioError::NotConfigured)?;
    let client_secret =
        read_dpapi_secret(YT_STUDIO_CLIENT_SECRET_KEY).ok_or(YtStudioError::NotConfigured)?;
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").map_err(|_| YtStudioError::Network)?;
    let port = listener
        .local_addr()
        .map_err(|_| YtStudioError::Network)?
        .port();
    let redirect = format!("http://127.0.0.1:{port}");
    let verifier = random_token(48);
    let state = random_token(16);
    let url = format!(
        "{GOOGLE_AUTH_URL}?{}",
        form_encode(&[
            ("client_id", client_id.trim()),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", YT_STUDIO_SCOPES),
            ("access_type", "offline"),
            ("prompt", "consent"),
            ("code_challenge", &pkce_challenge(&verifier)),
            ("code_challenge_method", "S256"),
            ("state", &state),
        ])
    );
    open(&url);

    listener
        .set_nonblocking(true)
        .map_err(|_| YtStudioError::Network)?;
    let deadline = Instant::now() + Duration::from_secs(YT_STUDIO_SIGN_IN_SECS);
    let code = loop {
        if Instant::now() > deadline {
            return Err(YtStudioError::NotConnected);
        }
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]);
        let target = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("/");
        let query = target.split_once('?').map_or("", |(_, q)| q);
        let page = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>OpenTaskbar</title></head><body style=\"font-family:Segoe UI,sans-serif;padding:40px\"><h2>{}</h2></body></html>",
            done_page.replace('<', "&lt;")
        );
        let _ = stream.write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                page.len()
            )
            .as_bytes(),
        );
        // Browsers also ask for /favicon.ico; only the redirect carries a state.
        if query_value(query, "state").as_deref() != Some(state.as_str()) {
            continue;
        }
        match query_value(query, "code") {
            Some(code) => break code,
            None => return Err(YtStudioError::NotConnected),
        }
    };

    let json = token_request(&form_encode(&[
        ("code", &code),
        ("client_id", client_id.trim()),
        ("client_secret", client_secret.trim()),
        ("redirect_uri", &redirect),
        ("grant_type", "authorization_code"),
        ("code_verifier", &verifier),
    ]))?;
    let refresh = json
        .get("refresh_token")
        .and_then(Value::as_str)
        .ok_or(YtStudioError::Api)?;
    if !save_dpapi_secret(YT_STUDIO_REFRESH_TOKEN_KEY, refresh) {
        return Err(YtStudioError::Api);
    }
    remember_access_token(&json);
    Ok(())
}

fn access_token_slot() -> &'static Mutex<Option<(String, Instant)>> {
    static SLOT: OnceLock<Mutex<Option<(String, Instant)>>> = OnceLock::new();
    SLOT.get_or_init(Mutex::default)
}

fn remember_access_token(json: &Value) -> Option<String> {
    let token = json.get("access_token")?.as_str()?.to_owned();
    let ttl = json
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(3_600);
    *access_token_slot()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((
        token.clone(),
        Instant::now() + Duration::from_secs(ttl.saturating_sub(120)),
    ));
    Some(token)
}

fn access_token() -> Result<String, YtStudioError> {
    if let Some((token, until)) = access_token_slot()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        && Instant::now() < until
    {
        return Ok(token);
    }
    let client_id =
        read_dpapi_secret(YT_STUDIO_CLIENT_ID_KEY).ok_or(YtStudioError::NotConfigured)?;
    let client_secret =
        read_dpapi_secret(YT_STUDIO_CLIENT_SECRET_KEY).ok_or(YtStudioError::NotConfigured)?;
    let refresh =
        read_dpapi_secret(YT_STUDIO_REFRESH_TOKEN_KEY).ok_or(YtStudioError::NotConnected)?;
    let json = token_request(&form_encode(&[
        ("client_id", client_id.trim()),
        ("client_secret", client_secret.trim()),
        ("refresh_token", &refresh),
        ("grant_type", "refresh_token"),
    ]))?;
    remember_access_token(&json).ok_or(YtStudioError::Api)
}

// ---- API calls ----

fn google_get(host: &str, path: &str, token: &str) -> Result<Value, YtStudioError> {
    let auth = format!("Bearer {token}");
    let (status, body, _) = winhttp_json(
        "GET",
        host,
        path,
        &[("Accept", "application/json"), ("Authorization", &auth)],
        None,
    )
    .ok_or(YtStudioError::Network)?;
    match status {
        200..=299 => serde_json::from_str(&body).map_err(|_| YtStudioError::Api),
        401 => Err(YtStudioError::AuthExpired),
        _ => Err(YtStudioError::Api),
    }
}

fn number(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

/// Name and lifetime totals from `channels?part=snippet,statistics&mine=true`.
pub fn parse_yt_studio_channel(json: &Value) -> Option<YtStudioData> {
    let item = json.get("items")?.as_array()?.first()?;
    let stats = item.get("statistics")?;
    Some(YtStudioData {
        title: item.pointer("/snippet/title")?.as_str()?.trim().to_owned(),
        channel_id: item.get("id")?.as_str()?.to_owned(),
        subscribers: number(stats.get("subscriberCount")).unwrap_or(0.0) as u64,
        total_views: number(stats.get("viewCount")).unwrap_or(0.0) as u64,
        videos: number(stats.get("videoCount")).unwrap_or(0.0) as u64,
        avatar_url: ["medium", "default"]
            .iter()
            .find_map(|size| {
                item.pointer(&format!("/snippet/thumbnails/{size}/url"))?
                    .as_str()
            })
            .unwrap_or_default()
            .to_owned(),
        ..YtStudioData::default()
    })
}

/// Rows of an Analytics v2 report as `header name -> value` maps.
fn report_rows(json: &Value) -> Vec<HashMap<String, Value>> {
    let headers: Vec<String> = json
        .get("columnHeaders")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|h| Some(h.get("name")?.as_str()?.to_owned()))
        .collect();
    json.get("rows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .map(|row| headers.iter().cloned().zip(row.iter().cloned()).collect())
        .collect()
}

/// One summary from a `views,estimatedMinutesWatched,subscribersGained,subscribersLost` report.
pub fn parse_yt_studio_summary(json: &Value) -> Option<YtStudioSummary> {
    let rows = report_rows(json);
    let Some(row) = rows.first() else {
        // A channel with no activity in the window answers with no rows.
        return json
            .get("columnHeaders")
            .map(|_| YtStudioSummary::default());
    };
    let get = |k: &str| number(row.get(k)).unwrap_or(0.0);
    Some(YtStudioSummary {
        views: get("views") as u64,
        watch_hours: get("estimatedMinutesWatched") / 60.0,
        subscribers_net: (get("subscribersGained") - get("subscribersLost")) as i64,
        revenue: None,
    })
}

/// Rows of a `dimensions=creatorContentType` report, one per type, most viewed first.
pub fn parse_yt_studio_types(json: &Value) -> Vec<YtStudioTypeStats> {
    let mut types: Vec<YtStudioTypeStats> = Vec::new();
    for row in report_rows(json) {
        let kind = YtStudioContentType::from_api(
            row.get("creatorContentType")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        let get = |k: &str| number(row.get(k)).unwrap_or(0.0);
        let (views, minutes) = (get("views") as u64, get("estimatedMinutesWatched"));
        // Unknown values all land in `Other`: add them up.
        match types.iter_mut().find(|t| t.kind == kind) {
            Some(entry) => {
                entry.views += views;
                entry.watch_minutes += minutes;
                entry.likes += get("likes") as u64;
                entry.shares += get("shares") as u64;
                entry.avg_view_secs = if entry.views == 0 {
                    0
                } else {
                    (entry.watch_minutes * 60.0 / entry.views as f64).round() as u64
                };
            }
            None => types.push(YtStudioTypeStats {
                kind,
                views,
                watch_minutes: minutes,
                avg_view_secs: get("averageViewDuration") as u64,
                likes: get("likes") as u64,
                shares: get("shares") as u64,
                previous_views: None,
            }),
        }
    }
    types.retain(|t| t.views > 0);
    types.sort_by_key(|t| std::cmp::Reverse(t.views));
    types
}

/// Whether `exact` (lifetime subscribers gained minus lost) agrees with the Data
/// API's `rounded` count, which keeps three significant digits and drops the rest.
#[must_use]
pub fn plausible_exact_subscribers(exact: u64, rounded: u64) -> bool {
    if rounded < 1000 {
        return exact == rounded;
    }
    let digits = rounded.to_string().len() as u32;
    let step = 10u64.pow(digits.saturating_sub(3));
    exact >= rounded && exact < rounded + step
}

fn civil(days: i64) -> String {
    let (y, m, d) = opentaskbar_core::civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn report_path(start: i64, end: i64, rest: &str) -> String {
    format!(
        "/v2/reports?ids=channel%3D%3DMINE&startDate={}&endDate={}&{rest}",
        civil(start),
        civil(end)
    )
}

/// Revenue currency: the user's Windows region currency (e.g. TRY), else US dollars.
fn revenue_currency() -> String {
    const LOCALE_USER_DEFAULT: u32 = 0x0400;
    const LOCALE_SINTLSYMBOL: u32 = 0x0015;
    let mut buf = [0u16; 16];
    // SAFETY: `buf` is a valid writable buffer of the length passed.
    let len = unsafe {
        GetLocaleInfoW(
            LOCALE_USER_DEFAULT,
            LOCALE_SINTLSYMBOL,
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    let code = String::from_utf16_lossy(&buf[..(len.max(1) as usize - 1).min(buf.len())]);
    if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) {
        code
    } else {
        "USD".to_owned()
    }
}

fn summary(
    token: &str,
    start: i64,
    end: i64,
    currency: &str,
) -> Result<YtStudioSummary, YtStudioError> {
    let json = google_get(
        YT_ANALYTICS_HOST,
        &report_path(
            start,
            end,
            "metrics=views%2CestimatedMinutesWatched%2CsubscribersGained%2CsubscribersLost",
        ),
        token,
    )?;
    let mut summary = parse_yt_studio_summary(&json).ok_or(YtStudioError::Api)?;
    // Revenue needs a monetized channel; anything else answers 403 and is left out.
    summary.revenue = google_get(
        YT_ANALYTICS_HOST,
        &report_path(
            start,
            end,
            &format!("metrics=estimatedRevenue&currency={currency}"),
        ),
        token,
    )
    .ok()
    .and_then(|json| number(report_rows(&json).first()?.get("estimatedRevenue")));
    Ok(summary)
}

fn content_types(token: &str, start: i64, end: i64) -> Vec<YtStudioTypeStats> {
    google_get(
        YT_ANALYTICS_HOST,
        &report_path(
            start,
            end,
            "dimensions=creatorContentType&metrics=views%2CestimatedMinutesWatched%2CaverageViewDuration%2Clikes%2Cshares&sort=-views",
        ),
        token,
    )
    .map(|json| parse_yt_studio_types(&json))
    .unwrap_or_default()
}

/// 2006-01-01 in days since the Unix epoch: the lifetime report's start.
const LIFETIME_START_DAYS: i64 = 13_149;

fn exact_subscribers(token: &str, today: i64, rounded: u64) -> Option<u64> {
    let json = google_get(
        YT_ANALYTICS_HOST,
        &report_path(
            LIFETIME_START_DAYS,
            today,
            "metrics=subscribersGained%2CsubscribersLost",
        ),
        token,
    )
    .ok()?;
    let row = report_rows(&json).into_iter().next()?;
    let net = number(row.get("subscribersGained"))? - number(row.get("subscribersLost"))?;
    let exact = net.max(0.0).round() as u64;
    plausible_exact_subscribers(exact, rounded).then_some(exact)
}

/// Edge of the decoded channel picture, in pixels.
const AVATAR_PX: u32 = 112;

/// Downloads the channel picture and cuts it to an anti-aliased circle.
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

fn fetch_yt_studio(kick_slug: &str) -> Result<YtStudioData, YtStudioError> {
    let token = access_token()?;
    let channel = google_get(
        YOUTUBE_API_HOST,
        "/youtube/v3/channels?part=snippet%2Cstatistics&mine=true",
        &token,
    )?;
    let mut data = parse_yt_studio_channel(&channel).ok_or(YtStudioError::Api)?;
    let today = now_unix_sec().unwrap_or_default().div_euclid(86_400);
    let currency = revenue_currency();
    data.current = Some(summary(&token, today - 27, today, &currency)?);
    data.previous = summary(&token, today - 55, today - 28, &currency).ok();
    data.currency = currency;
    let mut types = content_types(&token, today - 27, today);
    let previous = content_types(&token, today - 55, today - 28);
    for entry in &mut types {
        entry.previous_views = previous
            .iter()
            .find(|p| p.kind == entry.kind)
            .map(|p| p.views);
    }
    data.content_types = types;
    data.subscribers_exact = exact_subscribers(&token, today, data.subscribers);
    // The pictures rarely change: reuse the decoded ones while their URLs stay the same.
    let cached = yt_studio_cache().lock().ok().and_then(|cache| {
        cache.data.as_ref().map(|d| {
            (
                d.avatar_url.clone(),
                d.avatar.clone(),
                d.kick_profile.clone(),
            )
        })
    });
    let previous_kick = cached.as_ref().and_then(|(_, _, kick)| kick.clone());
    if let Some((status, profile)) = normalize_kick_channel(kick_slug)
        .and_then(|slug| fetch_kick_page(&slug, previous_kick.as_ref()))
    {
        data.kick = Some(status);
        data.kick_profile = Some(profile);
    }
    let cached = cached.map(|(url, avatar, _)| (url, avatar));
    data.avatar = match cached {
        Some((url, Some(avatar))) if url == data.avatar_url => Some(avatar),
        _ => fetch_avatar(&data.avatar_url),
    };
    Ok(data)
}

/// Refreshes the cache in the background every [`YT_STUDIO_REFRESH_SECS`] (or now when
/// `force`), then runs `on_done`.
pub fn refresh_yt_studio(kick_slug: &str, force: bool, on_done: Option<Box<dyn FnOnce() + Send>>) {
    let now = Instant::now();
    {
        let mut cache = yt_studio_cache()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.loading {
            return;
        }
        if !yt_studio_has_client() || !yt_studio_signed_in() {
            cache.error = Some(if yt_studio_has_client() {
                YtStudioError::NotConnected
            } else {
                YtStudioError::NotConfigured
            });
            cache.data = None;
            return;
        }
        let fresh = cache
            .last_fetch
            .is_some_and(|at| now.duration_since(at) < Duration::from_secs(YT_STUDIO_REFRESH_SECS));
        let cooling = cache.retry_at.is_some_and(|at| now < at);
        if !force && (fresh || cooling) {
            return;
        }
        cache.loading = true;
    }
    let kick_slug = kick_slug.trim().to_owned();
    let spawned = std::thread::Builder::new()
        .name("otb-yt-studio".to_owned())
        .spawn(move || {
            let result = fetch_yt_studio(&kick_slug);
            {
                let mut cache = yt_studio_cache()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                cache.loading = false;
                cache.last_fetch = Some(Instant::now());
                match result {
                    Ok(data) => {
                        cache.data = Some(data);
                        cache.error = None;
                        cache.retry_at = None;
                    }
                    Err(err) => {
                        if err == YtStudioError::AuthExpired {
                            cache.data = None;
                        }
                        cache.error = Some(err);
                        cache.retry_at = Some(Instant::now() + Duration::from_secs(120));
                    }
                }
            }
            if let Some(cb) = on_done {
                cb();
            }
        });
    if spawned.is_err() {
        yt_studio_cache()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .loading = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_rfc_example() {
        // RFC 7636 appendix B.
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(random_token(48).len(), 64);
    }

    #[test]
    fn reads_the_redirect_query() {
        let q = "state=abc&code=4%2F0Ab_x&scope=a+b";
        assert_eq!(query_value(q, "code").as_deref(), Some("4/0Ab_x"));
        assert_eq!(query_value(q, "scope").as_deref(), Some("a b"));
        assert_eq!(query_value(q, "error"), None);
    }

    #[test]
    fn the_avatar_mask_keeps_the_center_and_clears_the_corners() {
        let mut img = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        circle_mask(&mut img);
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(4, 4).0[3], 255);
    }

    #[test]
    fn parses_reports() {
        let json: Value = serde_json::from_str(
            r#"{"columnHeaders":[{"name":"views"},{"name":"estimatedMinutesWatched"},{"name":"subscribersGained"},{"name":"subscribersLost"}],"rows":[[2300000,6276000,1500,200]]}"#,
        )
        .unwrap();
        let s = parse_yt_studio_summary(&json).unwrap();
        assert_eq!(s.views, 2_300_000);
        assert!((s.watch_hours - 104_600.0).abs() < 0.1);
        assert_eq!(s.subscribers_net, 1_300);

        let empty: Value = serde_json::from_str(r#"{"columnHeaders":[{"name":"views"}]}"#).unwrap();
        assert_eq!(
            parse_yt_studio_summary(&empty),
            Some(YtStudioSummary::default())
        );

        let types: Value = serde_json::from_str(
            r#"{"columnHeaders":[{"name":"creatorContentType"},{"name":"views"},{"name":"estimatedMinutesWatched"}],
                "rows":[["VIDEO_ON_DEMAND",4100,900],["SHORTS",9000,300],["UNSPECIFIED",50,0],["NEW_KIND",25,0],["STORY",0,0]]}"#,
        )
        .unwrap();
        let rows = parse_yt_studio_types(&types);
        assert_eq!(
            rows.iter().map(|r| (r.kind, r.views)).collect::<Vec<_>>(),
            vec![
                (YtStudioContentType::Shorts, 9_000),
                (YtStudioContentType::Video, 4_100),
                (YtStudioContentType::Other, 75),
            ]
        );
    }

    #[test]
    fn exact_subscribers_must_round_to_the_public_count() {
        assert!(plausible_exact_subscribers(120_835, 120_000));
        assert!(!plausible_exact_subscribers(121_002, 120_000));
        assert!(!plausible_exact_subscribers(119_990, 120_000));
        assert!(plausible_exact_subscribers(1_234_567, 1_230_000));
        assert!(!plausible_exact_subscribers(1_240_000, 1_230_000));
        assert!(plausible_exact_subscribers(987, 987));
    }

    #[test]
    fn kick_vods_are_finished_broadcasts_latest_first() {
        let body = r#"[
            {"session_title": "Older", "start_time": "2026-12-01 10:00:00", "is_live": false,
             "duration": 7200000, "viewer_count": 40, "views": 0,
             "video": {"uuid": "aaa", "views": 300},
             "categories": [{"name": "Just Chatting"}]},
            {"session_title": "Running", "start_time": "2026-12-08 10:00:00", "is_live": true,
             "duration": 0, "viewer_count": 99},
            {"session_title": "Newer", "start_time": "2026-12-05 21:30:00", "is_live": false,
             "duration": "5400000", "viewer_count": 12, "views": 50}
        ]"#;
        let vods = parse_kick_vods(body);
        assert_eq!(vods.len(), 2);
        assert_eq!(vods[0].title, "Newer");
        assert_eq!(vods[0].duration_secs, 5400);
        assert_eq!(vods[0].views, 50);
        assert_eq!(vods[1].title, "Older");
        assert_eq!(vods[1].views, 300);
        assert_eq!(vods[1].category, "Just Chatting");
        assert_eq!(vods[1].video_uuid, "aaa");
        assert_eq!(parse_kick_vods("{}"), Vec::new());
    }

    #[test]
    fn kick_profile_reads_the_picture_and_live_start() {
        let live = r#"{"verified": true,
            "user": {"profile_pic": "https://files.kick.com/images/user/1/profile.webp"},
            "livestream": {"start_time": "2026-12-08 18:00:00"}}"#;
        let profile = parse_kick_profile(live).unwrap_or_default();
        assert!(profile.verified);
        assert!(profile.avatar_url.starts_with("https://files.kick.com/"));
        assert!(profile.live_started_unix.is_some());

        let offline = r#"{"user": {"profile_pic": "http://insecure/pic.png"}, "livestream": null}"#;
        let profile = parse_kick_profile(offline).unwrap_or_default();
        assert_eq!(profile.avatar_url, "");
        assert_eq!(profile.live_started_unix, None);
    }
}
