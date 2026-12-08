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

/// One of the most viewed videos of the recent window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct YtStudioTopVideo {
    pub id: String,
    pub title: String,
    pub views: u64,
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
    pub top: Vec<YtStudioTopVideo>,
    /// Hours the `top` list covers (48 normally, longer while Analytics lags).
    pub top_window_hours: u16,
    pub kick: Option<KickChannelStatus>,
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

/// `(video id, views)` rows of a `dimensions=video` report.
pub fn parse_yt_studio_top(json: &Value) -> Vec<(String, u64)> {
    report_rows(json)
        .iter()
        .filter_map(|row| {
            let id = row.get("video")?.as_str()?.to_owned();
            Some((id, number(row.get("views")).unwrap_or(0.0) as u64))
        })
        .collect()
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

fn top_videos(token: &str, today: i64) -> Result<(Vec<YtStudioTopVideo>, u16), YtStudioError> {
    // Analytics lags a day or two; widen the window until it has data.
    for (days, hours) in [(1, 48u16), (6, 168), (27, 672)] {
        let json = google_get(
            YT_ANALYTICS_HOST,
            &report_path(
                today - days,
                today,
                "dimensions=video&metrics=views&sort=-views&maxResults=3",
            ),
            token,
        )?;
        let rows = parse_yt_studio_top(&json);
        if rows.is_empty() {
            continue;
        }
        let ids: Vec<&str> = rows.iter().map(|(id, _)| id.as_str()).collect();
        let titles = google_get(
            YOUTUBE_API_HOST,
            &format!("/youtube/v3/videos?part=snippet&id={}", ids.join("%2C")),
            token,
        )?;
        let title_of = |id: &str| {
            titles
                .get("items")?
                .as_array()?
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(id))?
                .pointer("/snippet/title")?
                .as_str()
                .map(str::to_owned)
        };
        let top = rows
            .iter()
            .map(|(id, views)| YtStudioTopVideo {
                title: title_of(id).unwrap_or_else(|| id.clone()),
                id: id.clone(),
                views: *views,
            })
            .collect();
        return Ok((top, hours));
    }
    Ok((Vec::new(), 48))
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
    let (top, hours) = top_videos(&token, today).unwrap_or_default();
    data.top = top;
    data.top_window_hours = hours;
    data.kick = normalize_kick_channel(kick_slug).and_then(|slug| fetch_kick_channel_status(&slug));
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

        let top: Value = serde_json::from_str(
            r#"{"columnHeaders":[{"name":"video"},{"name":"views"}],"rows":[["abc",4100],["def",2300]]}"#,
        )
        .unwrap();
        assert_eq!(
            parse_yt_studio_top(&top),
            vec![("abc".to_owned(), 4_100), ("def".to_owned(), 2_300)]
        );
    }
}
