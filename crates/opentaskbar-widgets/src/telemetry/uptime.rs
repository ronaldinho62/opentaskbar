//! Site Uptime Monitor polling engine.
//!
//! Zero network traffic happens until the widget is enabled and at least one
//! validated `http(s)` URL is configured: `poll_uptime` only spawns a worker
//! when the URL list is non-empty, coalesces concurrent polls through an
//! in-flight flag, and throttles automatic sweeps to one per
//! [`UPTIME_POLL_SECS`] (manual "Check now" refreshes bypass the throttle).
//!
//! Each endpoint is probed with a WinHTTP `HEAD` request (6 s timeouts),
//! falling back to a capped `GET` when the server rejects `HEAD` with `405`.
//! The probe records the HTTP status code, round-trip latency in milliseconds
//! and a rolling [`UPTIME_HISTORY_LEN`] latency history per endpoint, plus the
//! overall [`UptimeMood`].

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::telemetry::{HTTP_USER_AGENT, HTTPS_PORT};

/// `SiteUptimeWidget.MaxEndpoints` — at most eight monitored URLs.
pub const UPTIME_MAX_ENDPOINTS: usize = 8;
/// WinHTTP resolve/connect/send/receive timeout for every uptime probe.
pub const UPTIME_TIMEOUT_MS: u32 = 6_000;
/// Automatic sweep cadence while the widget is enabled and configured.
pub const UPTIME_POLL_SECS: u64 = 60;
/// Rolling latency samples kept per endpoint for the flyout sparkline.
pub const UPTIME_HISTORY_LEN: usize = 12;
/// Latency above this many milliseconds marks the overall mood `Degraded`.
pub const UPTIME_DEGRADED_LATENCY_MS: u32 = 500;
/// HTTP status that triggers the capped `GET` fallback after a `HEAD` probe.
const HEAD_REJECTED_STATUS: u32 = 405;
/// A `GET` fallback never reads more than one small chunk; latency is what matters.
const PROBE_MAX_BODY_BYTES: usize = 4 * 1024;

/// Overall health of every monitored endpoint, driving the chip, flyout and
/// its bespoke `SurfaceAtmosphere::Uptime` wash.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UptimeMood {
    /// Every endpoint answered with a sub-4xx status under the latency threshold.
    AllUp,
    /// Every endpoint answered, but at least one exceeded [`UPTIME_DEGRADED_LATENCY_MS`].
    Degraded,
    /// At least one endpoint is unreachable or answered with a 5xx status.
    Down,
    /// The widget is enabled but no URLs are configured.
    #[default]
    Idle,
}

impl UptimeMood {
    /// Dock chip / flyout glyph color for the mood, adapted per theme family.
    pub fn status_color(self, dark: bool) -> (u8, u8, u8) {
        match self {
            Self::AllUp => {
                if dark {
                    (0x34, 0xd3, 0x99)
                } else {
                    (0x0f, 0x76, 0x63)
                }
            }
            Self::Degraded => {
                if dark {
                    (0xfb, 0xbf, 0x24)
                } else {
                    (0xb4, 0x53, 0x09)
                }
            }
            Self::Down => {
                if dark {
                    (0xf8, 0x71, 0x71)
                } else {
                    (0xb9, 0x1c, 0x1c)
                }
            }
            Self::Idle => {
                if dark {
                    (0x94, 0xa3, 0xb8)
                } else {
                    (0x64, 0x74, 0x8b)
                }
            }
        }
    }
}

/// One endpoint probe result.
#[derive(Clone, Debug, PartialEq)]
pub struct UptimeEndpoint {
    /// Monitored URL exactly as configured.
    pub url: String,
    /// Hostname shown on the chip / flyout rows (URL authority without userinfo).
    pub host: String,
    /// HTTP status code (`None` when the request failed at the transport level).
    pub status: Option<u32>,
    /// Round-trip latency in milliseconds (`None` when the request failed).
    pub latency_ms: Option<u32>,
}

impl UptimeEndpoint {
    /// `true` when the endpoint is unreachable or answered with a 5xx status.
    pub fn is_down(&self) -> bool {
        self.status.is_none_or(|status| status >= 500)
    }

    /// `true` when the endpoint answered but exceeded the degraded latency threshold.
    pub fn is_slow(&self) -> bool {
        self.latency_ms
            .is_some_and(|ms| ms > UPTIME_DEGRADED_LATENCY_MS)
    }
}

/// Latest sweep across every configured endpoint.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UptimeSnapshot {
    pub endpoints: Vec<UptimeEndpoint>,
    /// `true` while a background sweep is running (drives the "Checking…" state).
    pub checking: bool,
}

impl UptimeSnapshot {
    /// Overall mood of the sweep: any down endpoint wins, then degraded latency.
    pub fn mood(&self) -> UptimeMood {
        classify_uptime_mood(&self.endpoints)
    }

    /// Healthy endpoints (`n/m` shown on the chip).
    pub fn healthy_count(&self) -> usize {
        self.endpoints.iter().filter(|e| !e.is_down()).count()
    }

    /// Mean latency across the endpoints that answered, in milliseconds.
    pub fn avg_latency_ms(&self) -> Option<u32> {
        uptime_avg_latency(&self.endpoints)
    }

    /// Number of endpoints currently unreachable or in a 5xx state.
    pub fn down_count(&self) -> usize {
        self.endpoints.iter().filter(|e| e.is_down()).count()
    }
}

/// Shared monitor state owned by the widget runtime and written by workers.
#[derive(Default)]
pub struct UptimeCache {
    /// Last completed (or in-flight) sweep, keyed for the chip and flyout.
    pub snapshot: UptimeSnapshot,
    /// Rolling [`UPTIME_HISTORY_LEN`] latency samples per configured URL.
    history: HashMap<String, VecDeque<u32>>,
    /// URL list the in-flight (or last completed) sweep was started with.
    urls: Vec<String>,
    in_flight: bool,
    last_completed: Option<Instant>,
    generation: u64,
}

impl UptimeCache {
    /// `true` while a sweep worker is probing endpoints.
    pub fn in_flight(&self) -> bool {
        self.in_flight
    }

    /// URL list of the current/last sweep (used to detect config changes).
    pub fn urls(&self) -> &[String] {
        &self.urls
    }

    /// Clears all cached sweep results and bumps the generation so any in-flight
    /// worker from before the reset cannot repopulate the cache after disable.
    pub fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.snapshot = UptimeSnapshot::default();
        self.history.clear();
        self.urls.clear();
        self.in_flight = false;
        self.last_completed = None;
    }

    /// Publishes a finished sweep, advancing the per-endpoint latency history.
    pub fn record(&mut self, endpoints: Vec<UptimeEndpoint>) {
        for endpoint in &endpoints {
            let samples = self.history.entry(endpoint.url.clone()).or_default();
            if let Some(ms) = endpoint.latency_ms {
                samples.push_back(ms);
                while samples.len() > UPTIME_HISTORY_LEN {
                    samples.pop_front();
                }
            }
        }
        // Drop history for endpoints the user removed.
        self.history
            .retain(|url, _| endpoints.iter().any(|e| &e.url == url));
        self.snapshot = UptimeSnapshot {
            endpoints,
            checking: false,
        };
        self.in_flight = false;
        self.last_completed = Some(Instant::now());
    }

    /// Raw rolling latency samples for `url`, oldest first.
    pub fn history_for(&self, url: &str) -> Vec<u32> {
        self.history
            .get(url)
            .map_or_else(Vec::new, |q| q.iter().copied().collect())
    }
}

/// `true` when a configured URL is a valid `http://` or `https://` endpoint.
#[must_use]
pub fn valid_uptime_url(url: &str) -> bool {
    split_uptime_url(url).is_some()
}

/// Splits a validated URL into `(secure, host, port, path)`.
///
/// Deliberately minimal: scheme check, non-empty authority, no userinfo
/// credentials, no whitespace and no control characters. Query strings and
/// fragments stay part of the request path.
#[must_use]
pub fn split_uptime_url(url: &str) -> Option<(bool, String, u16, String)> {
    let trimmed = url.trim();
    if trimmed.len() > 512 || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let (secure, rest) = if let Some(rest) = trimmed.strip_prefix("https://") {
        (true, rest)
    } else {
        (false, trimmed.strip_prefix("http://")?)
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()?),
        None => (authority, if secure { HTTPS_PORT } else { 80 }),
    };
    if host.is_empty() || !host.contains('.') || host.starts_with('.') || host.ends_with('.') {
        return None;
    }
    Some((secure, host.to_ascii_lowercase(), port, path.to_owned()))
}

/// Hostname of a validated URL (already lower-cased by [`split_uptime_url`]).
#[must_use]
pub fn uptime_host(url: &str) -> Option<String> {
    split_uptime_url(url).map(|(_, host, _, _)| host)
}

/// Trims, validates, de-duplicates (case-insensitively) and caps the URL list.
#[must_use]
pub fn sanitize_uptime_urls(urls: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(urls.len().min(UPTIME_MAX_ENDPOINTS));
    for url in urls {
        let trimmed = url.trim();
        if trimmed.is_empty() || !valid_uptime_url(trimmed) {
            continue;
        }
        if out
            .iter()
            .any(|kept: &String| kept.eq_ignore_ascii_case(trimmed))
        {
            continue;
        }
        out.push(trimmed.to_owned());
        if out.len() == UPTIME_MAX_ENDPOINTS {
            break;
        }
    }
    out
}

/// Overall mood classification: any unreachable/5xx endpoint is `Down`, any
/// answered endpoint slower than [`UPTIME_DEGRADED_LATENCY_MS`] is `Degraded`,
/// an empty list is `Idle`, and everything else is `AllUp`.
#[must_use]
pub fn classify_uptime_mood(endpoints: &[UptimeEndpoint]) -> UptimeMood {
    if endpoints.is_empty() {
        return UptimeMood::Idle;
    }
    if endpoints.iter().any(UptimeEndpoint::is_down) {
        return UptimeMood::Down;
    }
    if endpoints.iter().any(UptimeEndpoint::is_slow) {
        return UptimeMood::Degraded;
    }
    UptimeMood::AllUp
}

/// Mean latency across the endpoints that answered, in milliseconds.
#[must_use]
pub fn uptime_avg_latency(endpoints: &[UptimeEndpoint]) -> Option<u32> {
    let answered: Vec<u32> = endpoints
        .iter()
        .filter_map(|endpoint| endpoint.latency_ms)
        .collect();
    if answered.is_empty() {
        return None;
    }
    let total: u64 = answered.iter().copied().map(u64::from).sum();
    u32::try_from(total / answered.len() as u64).ok()
}

/// Pure poll-throttle decision shared by the runtime tick and tests.
/// `since_last_completed` is the age of the last finished sweep.
#[must_use]
pub fn uptime_poll_due(
    in_flight: bool,
    since_last_completed: Option<Duration>,
    urls_changed: bool,
) -> bool {
    if in_flight {
        return false;
    }
    if urls_changed {
        return true;
    }
    since_last_completed.is_none_or(|since| since >= Duration::from_secs(UPTIME_POLL_SECS))
}

/// One WinHTTP probe of `url`: `HEAD` first, capped `GET` on `405`, 6 s timeouts.
#[must_use]
pub fn probe_uptime_endpoint(url: &str) -> UptimeEndpoint {
    let Some((secure, host, port, path)) = split_uptime_url(url) else {
        return UptimeEndpoint {
            url: url.trim().to_owned(),
            host: String::new(),
            status: None,
            latency_ms: None,
        };
    };
    let request = |method: &str| -> Option<u32> {
        let mut cfg = opentaskbar_platform::http::HttpCfg::new(HTTP_USER_AGENT);
        cfg.port = port;
        cfg.secure = secure;
        cfg.timeouts = [
            UPTIME_TIMEOUT_MS,
            UPTIME_TIMEOUT_MS,
            UPTIME_TIMEOUT_MS,
            UPTIME_TIMEOUT_MS,
        ];
        cfg.max_response_bytes = Some(PROBE_MAX_BODY_BYTES);
        opentaskbar_platform::http::request_with_meta(&cfg, &host, &path, method, false, |_| false)
            .map(|(status, _)| status)
    };
    let started = Instant::now();
    let mut status = request("HEAD");
    if status == Some(HEAD_REJECTED_STATUS) {
        // Some servers only answer `GET`; the capped read stops after 4 KiB.
        status = request("GET");
    }
    let latency_ms =
        u32::try_from(started.elapsed().as_millis().min(u128::from(u32::MAX))).unwrap_or_default();
    UptimeEndpoint {
        url: url.trim().to_owned(),
        host,
        status,
        latency_ms: status.map(|_| latency_ms),
    }
}

/// Runs one sweep of every configured URL on a worker thread and publishes it
/// into the shared cache. Concurrent sweeps are coalesced; a config change
/// always starts a fresh sweep once no worker is running. `notify` runs on the
/// worker after the sweep lands (the open flyout uses it to repaint).
pub fn poll_uptime(cache: &Arc<Mutex<UptimeCache>>, urls: &[String], force: bool) {
    poll_uptime_with(cache, urls, force, probe_uptime_endpoint);
}

/// [`poll_uptime`] with an injectable probe function, so tests can exercise the
/// sweep lifecycle without touching the network.
pub fn poll_uptime_with(
    cache: &Arc<Mutex<UptimeCache>>,
    urls: &[String],
    force: bool,
    probe: impl Fn(&str) -> UptimeEndpoint + Send + 'static,
) {
    if urls.is_empty() {
        // Idle widget: no configured endpoints, therefore zero network traffic.
        return;
    }
    let mut guard = match cache.lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    let urls_changed = guard.urls() != urls;
    let due = !guard.in_flight()
        && (force
            || uptime_poll_due(
                guard.in_flight(),
                guard.last_completed.map(|at| at.elapsed()),
                urls_changed,
            ));
    if !due {
        return;
    }
    guard.snapshot.checking = true;
    guard.in_flight = true;
    guard.urls = urls.to_vec();
    let generation = guard.generation;
    let worker = Arc::clone(cache);
    let urls = urls.to_vec();
    let spawned = std::thread::Builder::new()
        .name("otb-uptime".to_owned())
        .spawn(move || {
            struct InFlightGuard {
                cache: Arc<Mutex<UptimeCache>>,
                generation: u64,
                published: bool,
            }
            impl Drop for InFlightGuard {
                fn drop(&mut self) {
                    if !self.published
                        && let Ok(mut guard) = self.cache.lock()
                        && guard.generation == self.generation
                    {
                        guard.in_flight = false;
                        guard.snapshot.checking = false;
                    }
                }
            }
            let mut flight = InFlightGuard {
                cache: Arc::clone(&worker),
                generation,
                published: false,
            };
            let endpoints: Vec<UptimeEndpoint> = urls.iter().map(|url| probe(url)).collect();
            if let Ok(mut guard) = worker.lock()
                && guard.generation == generation
            {
                guard.record(endpoints);
                flight.published = true;
            }
        })
        .is_ok();
    // Drop the sweep lock before the rollback path so a failed spawn can re-lock it.
    drop(guard);
    if !spawned
        && let Ok(mut guard) = cache.lock()
        && guard.generation == generation
    {
        // Roll the in-flight state back so a later tick can retry the sweep.
        guard.in_flight = false;
        guard.snapshot.checking = false;
    }
}

#[cfg(test)]
#[path = "../../tests/unit/uptime_tests.rs"]
mod tests;
