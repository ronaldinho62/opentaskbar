use crate::telemetry::*;

// --- In-Process WinHTTP HTTPS Helper (delegates to `platform::http`) ---

#[cfg(test)]
use opentaskbar_platform::http::parse_retry_after as parse_retry_after_header;

/// Whether a response status warrants an immediate retry: only server errors. A 429 is not
/// retried within the same request, since retrying seconds later only extends the rate limit;
/// callers back off for the provider's `Retry-After` instead. The mere *presence* of
/// `Retry-After` never makes a response retryable.
pub fn is_retryable_status(status: u32) -> bool {
    (500..=599).contains(&status)
}

pub struct HttpCfg<'a> {
    method: &'a str,
    host: &'a str,
    path: &'a str,
    headers: &'a [(&'a str, &'a str)],
    body: Option<&'a str>,
    timeouts: (i32, i32, i32, i32),
    /// Only AI full-detail requests need `Retry-After`; weather calls skip the extra query.
    retry_after: bool,
    follow_redirects: bool,
}

pub struct HttpReply {
    pub(crate) status: u32,
    pub(crate) body: String,
    pub(crate) retry_after: Option<u32>,
}

/// One HTTPS request pipeline shared by `winhttp_get` and `winhttp_json`.
pub fn winhttp_request(cfg: &HttpCfg<'_>) -> Option<HttpReply> {
    let mut http_cfg = opentaskbar_platform::http::HttpCfg::new(HTTP_USER_AGENT);
    http_cfg.port = HTTPS_PORT;
    http_cfg.follow_redirects = cfg.follow_redirects;
    http_cfg.timeouts = [
        cfg.timeouts.0 as u32,
        cfg.timeouts.1 as u32,
        cfg.timeouts.2 as u32,
        cfg.timeouts.3 as u32,
    ];
    http_cfg.headers = cfg
        .headers
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    if let Some(body) = cfg.body {
        http_cfg.body = body.as_bytes().to_vec();
    }
    http_cfg.max_response_bytes = Some(HTTP_MAX_BODY_BYTES);
    let mut raw = Vec::new();
    let (status, retry_after) = opentaskbar_platform::http::request_with_meta(
        &http_cfg,
        cfg.host,
        cfg.path,
        cfg.method,
        cfg.retry_after,
        |chunk| {
            raw.extend_from_slice(chunk);
            true
        },
    )?;
    Some(HttpReply {
        status,
        body: String::from_utf8_lossy(&raw).into_owned(),
        retry_after,
    })
}

/// Fast GET (weather / CLI snapshots). No `Retry-After` query, 4/4/5/6 s timeouts.
pub fn winhttp_get(
    host: &str,
    path: &str,
    extra_headers: &[(&str, &str)],
) -> Option<(u32, String)> {
    winhttp_request(&HttpCfg {
        method: "GET",
        host,
        path,
        headers: extra_headers,
        body: None,
        timeouts: HTTP_TIMEOUTS_FAST,
        retry_after: false,
        follow_redirects: true,
    })
    .map(|reply| (reply.status, reply.body))
}

/// Arbitrary method with optional UTF-8 body and `Retry-After` (AI full-detail requests).
pub fn winhttp_json(
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> Option<(u32, String, Option<u32>)> {
    winhttp_request(&HttpCfg {
        method,
        host,
        path,
        headers,
        body,
        timeouts: HTTP_TIMEOUTS_AI,
        retry_after: true,
        follow_redirects: true,
    })
    .map(|reply| (reply.status, reply.body, reply.retry_after))
}

/// Developer API requests never follow redirects, keeping tokens on their configured host.
pub(super) fn winhttp_developer_json(
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> Option<(u32, String, Option<u32>)> {
    winhttp_request(&HttpCfg {
        method: if body.is_some() { "POST" } else { "GET" },
        host,
        path,
        headers,
        body,
        timeouts: HTTP_TIMEOUTS_FAST,
        retry_after: true,
        follow_redirects: false,
    })
    .map(|reply| (reply.status, reply.body, reply.retry_after))
}

/// Bounded response size for calendar `.ics` feeds (2 MiB).
pub const CALENDAR_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// HTTPS-only calendar `.ics` GET with optional `If-None-Match` ETag, `Retry-After`, and a 2 MiB cap.
/// HTTPS-to-HTTP downgrade redirects are rejected in `opentaskbar_platform::http`.
pub(super) fn winhttp_calendar_ics(
    host: &str,
    port: u16,
    path: &str,
    etag: Option<&str>,
) -> Option<(u32, String, Option<u32>, Option<String>)> {
    let mut http_cfg = opentaskbar_platform::http::HttpCfg::new(HTTP_USER_AGENT);
    http_cfg.port = port;
    http_cfg.secure = true;
    http_cfg.follow_redirects = true;
    http_cfg.timeouts = [
        HTTP_TIMEOUTS_AI.0 as u32,
        HTTP_TIMEOUTS_AI.1 as u32,
        HTTP_TIMEOUTS_AI.2 as u32,
        HTTP_TIMEOUTS_AI.3 as u32,
    ];
    http_cfg.headers.push((
        "Accept".to_owned(),
        "text/calendar, text/plain;q=0.9".to_owned(),
    ));
    if let Some(tag) = etag.map(str::trim).filter(|t| !t.is_empty()) {
        http_cfg
            .headers
            .push(("If-None-Match".to_owned(), tag.to_owned()));
    }
    http_cfg.max_response_bytes = Some(CALENDAR_MAX_BODY_BYTES);
    let mut raw = Vec::new();
    let (status, retry_after, next_etag) =
        opentaskbar_platform::http::request_with_etag(&http_cfg, host, path, "GET", |chunk| {
            raw.extend_from_slice(chunk);
            true
        })?;
    Some((
        status,
        String::from_utf8_lossy(&raw).into_owned(),
        retry_after,
        next_etag,
    ))
}
