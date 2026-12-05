//! NetSpeed multi-stream throughput test: a TCP connect-latency probe, then a
//! download and an upload phase of parallel HTTP streams against Cloudflare or
//! a LibreSpeed server, with cancel / run-again and a collapsible result grid.
//! All network work runs on detached worker threads behind an `AtomicBool`
//! cancellation flag so the dock UI thread never blocks.
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy paths assume invariants established by the caller; migration tracked separately.
#![allow(clippy::expect_used)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::cast_lossless, clippy::single_match_else)]

use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use opentaskbar_core::{i18n as loc, log};

use crate::design;
use crate::platform::http;
use crate::ui::flyout::{BarTone, FlyoutBlock};

/// `NetSpeedWidget.StreamCount`.
pub const STREAM_COUNT: usize = 6;
/// Measurement window of each phase (download, then upload).
pub const TEST_WINDOW_MS: u64 = 5_000;
const CONNECT_TIMEOUT_MS: u64 = 2_000;
/// WinHTTP resolve / connect / send / receive budget of one request. Six
/// parallel streams on a busy link can wait seconds for their first bytes.
const REQUEST_TIMEOUT_MS: u32 = 8_000;
/// Bytes asked for per download request. Cloudflare refuses requests of
/// 100 MB and more, so each stream repeats smaller requests until the window ends.
const DOWNLOAD_REQUEST_BYTES: u64 = 25_000_000;
/// Body size of one upload request, written in [`UPLOAD_CHUNK_BYTES`] pieces
/// so a stream stops on time without finishing the body.
const UPLOAD_REQUEST_BYTES: u32 = 25_000_000;
const UPLOAD_CHUNK_BYTES: usize = 64 * 1024;
/// Extra time a stream may spend connecting before it moves any data.
const SETUP_GRACE: Duration = Duration::from_secs(6);
/// Widget setting holding the chosen LibreSpeed server; absent means Cloudflare.
pub const NET_SPEED_TEST_SERVER_SETTING: &str = "NetSpeedTestServer";
/// Public LibreSpeed server list.
pub const LIBRESPEED_SERVER_LIST_URL: &str = "https://librespeed.org/backend-servers/servers.php";
/// The list is a few KB; anything far larger is not the list.
const SERVER_LIST_MAX_BYTES: usize = 256 * 1024;
/// NetSpeed flyout click ids owned by the speed test.
pub const SPEEDTEST_START_ID: u32 = 1;
pub const SPEEDTEST_CANCEL_ID: u32 = 2;
pub const SPEEDTEST_RUN_AGAIN_ID: u32 = 4;
pub const SPEEDTEST_DETAILS_ID: u32 = 6;

/// Lifecycle of a speed test, mirroring `NetSpeedWidget.SpeedTestState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeedTestState {
    #[default]
    Idle,
    MeasuringPing,
    Downloading,
    Uploading,
    Finished,
    Cancelled,
    Failed,
}

impl SpeedTestState {
    pub fn label(self) -> String {
        match self {
            Self::Idle => loc::t("Idle"),
            Self::MeasuringPing => loc::t("SpeedTestTestingPing"),
            Self::Downloading => loc::t("SpeedTestTestingDownload"),
            Self::Uploading => loc::t("SpeedTestTestingUpload"),
            Self::Finished => loc::t("SpeedTestComplete"),
            Self::Cancelled => loc::t("Cancelled"),
            Self::Failed => loc::t("QuickUnavailable"),
        }
    }

    pub fn is_running(self) -> bool {
        matches!(
            self,
            Self::MeasuringPing | Self::Downloading | Self::Uploading
        )
    }

    /// Phases the worker publishes through its shared phase byte.
    fn from_phase(phase: u8) -> Self {
        match phase {
            1 => Self::Downloading,
            2 => Self::Uploading,
            _ => Self::MeasuringPing,
        }
    }
}

/// How a server sizes download requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServerKind {
    /// `/__down?bytes=N`.
    Cloudflare,
    /// `garbage.php?ckSize=N` with N in MiB.
    LibreSpeed,
}

/// Where a test runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeedTestServer {
    pub name: String,
    kind: ServerKind,
    host: String,
    port: u16,
    secure: bool,
    download_path: String,
    upload_path: String,
    /// The LibreSpeed list entry this server came from, saved as the setting.
    entry: Option<serde_json::Value>,
}

impl Default for SpeedTestServer {
    fn default() -> Self {
        Self::cloudflare()
    }
}

impl SpeedTestServer {
    pub fn cloudflare() -> Self {
        Self {
            name: "Cloudflare".to_owned(),
            kind: ServerKind::Cloudflare,
            host: "speed.cloudflare.com".to_owned(),
            port: 443,
            secure: true,
            download_path: "/__down".to_owned(),
            upload_path: "/__up".to_owned(),
            entry: None,
        }
    }

    /// Reads one LibreSpeed list entry (`name`, `server`, `dlURL`, `ulURL`).
    pub fn from_librespeed_entry(entry: &serde_json::Value) -> Option<Self> {
        let text = |key: &str| entry.get(key).and_then(serde_json::Value::as_str);
        let name = text("name")?.trim();
        let base = text("server")?.trim();
        let download = text("dlURL")?.trim();
        let upload = text("ulURL")?.trim();
        if name.is_empty() || download.is_empty() || upload.is_empty() {
            return None;
        }
        // Some entries are protocol-relative (`//host/`).
        let base = if base.starts_with("//") {
            format!("https:{base}")
        } else {
            base.to_owned()
        };
        let (host, port, secure, base_path) = http::parse_url(&base)?;
        let join = |path: &str| {
            format!(
                "{}/{}",
                base_path.trim_end_matches('/'),
                path.trim_start_matches('/')
            )
        };
        Some(Self {
            name: name.to_owned(),
            kind: ServerKind::LibreSpeed,
            host,
            port,
            secure,
            download_path: join(download),
            upload_path: join(upload),
            entry: Some(serde_json::json!({
                "name": name,
                "server": base,
                "dlURL": download,
                "ulURL": upload,
            })),
        })
    }

    /// The server saved in the widget setting; Cloudflare when none or unreadable.
    pub fn from_setting(value: Option<&serde_json::Value>) -> Self {
        value
            .and_then(Self::from_librespeed_entry)
            .unwrap_or_default()
    }

    /// The setting value that selects this server; `Null` selects Cloudflare.
    pub fn setting_value(&self) -> serde_json::Value {
        self.entry.clone().unwrap_or(serde_json::Value::Null)
    }

    fn download_request(&self) -> String {
        let separator = if self.download_path.contains('?') {
            '&'
        } else {
            '?'
        };
        match self.kind {
            ServerKind::Cloudflare => format!(
                "{}{separator}bytes={DOWNLOAD_REQUEST_BYTES}",
                self.download_path
            ),
            ServerKind::LibreSpeed => format!(
                "{}{separator}ckSize={}",
                self.download_path,
                DOWNLOAD_REQUEST_BYTES / 1_000_000
            ),
        }
    }

    fn http_cfg(&self) -> http::HttpCfg {
        let mut cfg = http::HttpCfg::new("OpenTaskbar/1.0");
        cfg.port = self.port;
        cfg.secure = self.secure;
        cfg.timeouts = [REQUEST_TIMEOUT_MS; 4];
        cfg
    }
}

/// Parses the LibreSpeed server list, skipping malformed entries.
pub fn parse_librespeed_servers(json: &str) -> Vec<SpeedTestServer> {
    serde_json::from_str::<Vec<serde_json::Value>>(json)
        .map(|entries| {
            entries
                .iter()
                .filter_map(SpeedTestServer::from_librespeed_entry)
                .collect()
        })
        .unwrap_or_default()
}

/// Downloads the LibreSpeed server list. Blocking; call it off the UI thread.
pub fn fetch_librespeed_servers() -> Vec<SpeedTestServer> {
    let Some((host, port, secure, path)) = http::parse_url(LIBRESPEED_SERVER_LIST_URL) else {
        return Vec::new();
    };
    let mut cfg = http::HttpCfg::new("OpenTaskbar/1.0");
    cfg.port = port;
    cfg.secure = secure;
    cfg.timeouts = [5_000, 5_000, 10_000, 10_000];
    cfg.max_response_bytes = Some(SERVER_LIST_MAX_BYTES);
    let mut body = Vec::new();
    let status = http::request(&cfg, &host, &path, "GET", |chunk| {
        body.extend_from_slice(chunk);
    });
    if status != Some(200) {
        return Vec::new();
    }
    parse_librespeed_servers(&String::from_utf8_lossy(&body))
}

/// Result of one completed test run.
#[derive(Clone, Debug, Default)]
pub struct SpeedTestResult {
    pub ping_ms: Option<u32>,
    pub down_bps: u64,
    pub up_bps: u64,
    /// Download throughput of each stream.
    pub per_stream_bps: Vec<u64>,
    pub elapsed_ms: u64,
    pub server: String,
}

impl SpeedTestResult {
    pub fn is_success(&self) -> bool {
        self.down_bps > 0
    }
}

struct RunningTest {
    cancel: Arc<AtomicBool>,
    phase: Arc<AtomicU8>,
    handle: JoinHandle<SpeedTestResult>,
}

/// Owns a single in-flight test. `poll()` joins a finished worker and publishes its result.
#[derive(Default)]
pub struct SpeedTestController {
    state: SpeedTestState,
    running: Option<RunningTest>,
    /// Cancelled workers are kept here until `poll()` can reap them; dropping a
    /// `JoinHandle` detaches the thread instead of joining it.
    reaper: Vec<JoinHandle<SpeedTestResult>>,
    result: Option<SpeedTestResult>,
}

impl SpeedTestController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> SpeedTestState {
        self.state
    }

    pub fn result(&self) -> Option<&SpeedTestResult> {
        self.result.as_ref()
    }

    /// Starts a fresh test against `server`, cancelling one in flight.
    pub fn start(&mut self, server: SpeedTestServer) {
        self.cancel();
        let cancel = Arc::new(AtomicBool::new(false));
        let phase = Arc::new(AtomicU8::new(0));
        let worker_cancel = Arc::clone(&cancel);
        let worker_phase = Arc::clone(&phase);
        let handle = thread::Builder::new()
            .name("otb-speedtest".to_owned())
            .spawn(move || run_speed_test(&server, &worker_cancel, &worker_phase));
        match handle {
            Ok(handle) => {
                self.running = Some(RunningTest {
                    cancel,
                    phase,
                    handle,
                });
                self.state = SpeedTestState::MeasuringPing;
            }
            Err(_) => {
                // No worker exists, so `poll()` would return early forever.
                self.running = None;
                self.state = SpeedTestState::Failed;
            }
        }
    }

    /// `CancelSpeedTest`: flips the flag; workers check it between chunks and requests.
    pub fn cancel(&mut self) {
        if let Some(run) = self.running.take() {
            run.cancel.store(true, Ordering::Release);
            // Do not join here — the worker may be mid-connect. Keep the handle
            // so `poll()` can reap it without blocking the UI thread.
            self.reaper.push(run.handle);
        }
        if self.state.is_running() {
            self.state = SpeedTestState::Cancelled;
        }
    }

    /// Advances the state machine; returns `true` when a run just ended.
    /// Must be called from the flyout's live tick / timer.
    pub fn poll(&mut self) -> bool {
        // Reap cancelled workers. `is_finished()` guarantees the join cannot block.
        if !self.reaper.is_empty() {
            let mut pending = Vec::with_capacity(self.reaper.len());
            for handle in std::mem::take(&mut self.reaper) {
                if handle.is_finished() {
                    let _ = handle.join();
                } else {
                    pending.push(handle);
                }
            }
            self.reaper = pending;
        }
        let Some(run) = self.running.as_ref() else {
            return false;
        };
        if !run.handle.is_finished() {
            self.state = SpeedTestState::from_phase(run.phase.load(Ordering::Acquire));
            return false;
        }
        let done = self.running.take().expect("checked above");
        self.state = match done.handle.join() {
            _ if done.cancel.load(Ordering::Acquire) => SpeedTestState::Cancelled,
            Ok(result) if result.is_success() => {
                self.result = Some(result);
                SpeedTestState::Finished
            }
            _ => SpeedTestState::Failed,
        };
        true
    }
}

fn run_speed_test(
    server: &SpeedTestServer,
    cancel: &Arc<AtomicBool>,
    phase: &AtomicU8,
) -> SpeedTestResult {
    let started = Instant::now();
    let ping_ms = measure_ping(server, cancel);
    let mut result = SpeedTestResult {
        ping_ms,
        server: server.name.clone(),
        ..Default::default()
    };
    if cancel.load(Ordering::Acquire) {
        return result;
    }
    phase.store(1, Ordering::Release);
    result.per_stream_bps = run_phase(server, cancel, download_stream);
    result.down_bps = result.per_stream_bps.iter().sum();
    if result.down_bps == 0 || cancel.load(Ordering::Acquire) {
        return result;
    }
    phase.store(2, Ordering::Release);
    result.up_bps = run_phase(server, cancel, upload_stream).iter().sum();
    result.elapsed_ms = (started.elapsed().as_millis() as u64).max(1);
    result
}

/// Runs `stream` on [`STREAM_COUNT`] threads and returns each stream's
/// throughput in bytes per second.
fn run_phase(
    server: &SpeedTestServer,
    cancel: &Arc<AtomicBool>,
    stream: fn(&SpeedTestServer, &AtomicBool, Instant) -> u64,
) -> Vec<u64> {
    let started = Instant::now();
    let handles: Vec<_> = (0..STREAM_COUNT)
        .filter_map(|idx| {
            let server = server.clone();
            let flag = Arc::clone(cancel);
            thread::Builder::new()
                .name(format!("otb-speed-stream-{idx}"))
                .spawn(move || stream(&server, &flag, started))
                .ok()
        })
        .collect();
    handles
        .into_iter()
        .map(|handle| handle.join().unwrap_or(0))
        .collect()
}

/// When a stream that started moving data at `first` stops: one measurement
/// window later, or at the phase's hard stop when setting up took long.
fn stream_end(phase_start: Instant, first: Option<Instant>) -> Instant {
    let window = Duration::from_millis(TEST_WINDOW_MS);
    let hard_stop = phase_start + window + SETUP_GRACE;
    first.map_or(hard_stop, |first| (first + window).min(hard_stop))
}

/// Bytes per second between a stream's first data and `end`.
fn stream_rate(bytes: u64, first: Option<Instant>, end: Instant) -> u64 {
    let Some(first) = first else {
        return 0;
    };
    let secs = end.saturating_duration_since(first).as_secs_f64().max(0.1);
    (bytes as f64 / secs) as u64
}

fn resolve_host(host: &str, port: u16) -> Option<std::net::SocketAddr> {
    (host, port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut iter| iter.next())
}

/// TCP connect latency in milliseconds (`NetSpeedWidget.MeasurePing`).
fn measure_ping(server: &SpeedTestServer, cancel: &AtomicBool) -> Option<u32> {
    let addr = resolve_host(&server.host, server.port)?;
    let started = Instant::now();
    let stream =
        TcpStream::connect_timeout(&addr, Duration::from_millis(CONNECT_TIMEOUT_MS)).ok()?;
    let ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
    drop(stream);
    if cancel.load(Ordering::Acquire) {
        None
    } else {
        Some(ms)
    }
}

/// Download throughput of one stream, timed from its first received byte so a
/// slow connection setup on a busy link does not count as slow transfer.
fn download_stream(server: &SpeedTestServer, cancel: &AtomicBool, phase_start: Instant) -> u64 {
    let cfg = server.http_cfg();
    let path = server.download_request();
    let mut total = 0u64;
    let mut first = None;
    while Instant::now() < stream_end(phase_start, first) && !cancel.load(Ordering::Acquire) {
        let status = http::request_with_meta(&cfg, &server.host, &path, "GET", false, |chunk| {
            let now = Instant::now();
            let started = *first.get_or_insert(now);
            if now >= stream_end(phase_start, Some(started)) || cancel.load(Ordering::Acquire) {
                return false;
            }
            total = total.saturating_add(chunk.len() as u64);
            true
        })
        .map(|(status, _)| status);
        if !status.is_some_and(|status| (200..300).contains(&status)) {
            if total == 0 && !cancel.load(Ordering::Acquire) {
                log_failed_request(server, "download", status);
            }
            break;
        }
    }
    stream_rate(
        total,
        first,
        stream_end(phase_start, first).min(Instant::now()),
    )
}

/// Upload throughput of one stream: request bodies are written in chunks
/// over an open connection, timed from the first chunk.
fn upload_stream(server: &SpeedTestServer, cancel: &AtomicBool, phase_start: Instant) -> u64 {
    let mut cfg = server.http_cfg();
    cfg.headers.push((
        "Content-Type".to_owned(),
        "application/octet-stream".to_owned(),
    ));
    let chunk = vec![0u8; UPLOAD_CHUNK_BYTES];
    let mut total = 0u64;
    let mut first = None;
    while Instant::now() < stream_end(phase_start, first) && !cancel.load(Ordering::Acquire) {
        let (written, status) = http::send_streaming(
            &cfg,
            &server.host,
            &server.upload_path,
            "POST",
            UPLOAD_REQUEST_BYTES,
            &chunk,
            || {
                let now = Instant::now();
                let started = *first.get_or_insert(now);
                now < stream_end(phase_start, Some(started)) && !cancel.load(Ordering::Acquire)
            },
        );
        total = total.saturating_add(written);
        // A body cut short at the window's end is the normal way a stream stops.
        if written < u64::from(UPLOAD_REQUEST_BYTES) {
            if total == 0 && !cancel.load(Ordering::Acquire) {
                log_failed_request(server, "upload", status);
            }
            break;
        }
        if !status.is_some_and(|status| (200..300).contains(&status)) {
            log_failed_request(server, "upload", status);
            break;
        }
    }
    stream_rate(
        total,
        first,
        stream_end(phase_start, first).min(Instant::now()),
    )
}

/// One line per failing stream, at most [`STREAM_COUNT`] per phase of a
/// user-started test, so a failed test leaves its reason in the log.
fn log_failed_request(server: &SpeedTestServer, phase: &str, status: Option<u32>) {
    let reason = status.map_or_else(|| "no response".to_owned(), |code| format!("HTTP {code}"));
    log::warn(format!(
        "Speed test {phase} request to {} failed: {reason}",
        server.host
    ));
}

/// Formats throughput in reference style (`Mbit/s` above 1 Mbit, else `kbit/s`).
pub fn format_throughput(bps: u64) -> String {
    let mbit = bps as f64 * 8.0 / 1_000_000.0;
    if mbit >= 1.0 {
        format!("{mbit:.1} Mbit/s")
    } else {
        format!("{:.0} kbit/s", mbit * 1000.0)
    }
}

pub fn format_ping(ping_ms: Option<u32>) -> String {
    ping_ms.map_or("—".to_owned(), |ms| format!("{ms} ms"))
}

/// Speed-test section of the NetSpeed flyout: its status, the download and
/// upload results, the remaining figures behind a details toggle, and the
/// start / cancel / run-again button.
pub fn speedtest_blocks(
    state: SpeedTestState,
    result: Option<&SpeedTestResult>,
    details_open: bool,
    is_dark: bool,
) -> Vec<FlyoutBlock> {
    let mut blocks = vec![FlyoutBlock::StatRow {
        label: loc::t("SpeedTestTitle"),
        value: state.label(),
    }];
    if let Some(result) = result {
        blocks.push(FlyoutBlock::MetricTiles(vec![
            (
                loc::t("SpeedTestDownload"),
                format_throughput(result.down_bps),
            ),
            (loc::t("SpeedTestUpload"), format_throughput(result.up_bps)),
        ]));
        blocks.push(FlyoutBlock::GlyphActionRow {
            id: SPEEDTEST_DETAILS_ID,
            // Chevron up / down.
            glyph: if details_open { 0xE70E } else { 0xE70D },
            glyph_color: design::palette(is_dark).text_secondary,
            title: loc::t("SpeedTestDetails"),
            subtitle: None,
            badge: None,
        });
        if details_open {
            blocks.extend(result_details(result));
        }
    }
    let (action_id, action_key) = match state {
        SpeedTestState::Idle => (SPEEDTEST_START_ID, "Start"),
        SpeedTestState::MeasuringPing | SpeedTestState::Downloading | SpeedTestState::Uploading => {
            (SPEEDTEST_CANCEL_ID, "SpeedTestCancel")
        }
        SpeedTestState::Finished | SpeedTestState::Cancelled | SpeedTestState::Failed => {
            (SPEEDTEST_RUN_AGAIN_ID, "SpeedTestRunAgain")
        }
    };
    blocks.push(FlyoutBlock::ButtonBar(vec![(
        action_id,
        loc::t(action_key),
        true,
    )]));
    blocks
}

/// Latency, streams, duration, server and the per-stream download bars.
fn result_details(result: &SpeedTestResult) -> Vec<FlyoutBlock> {
    let mut blocks = vec![FlyoutBlock::MetricTiles(vec![
        (loc::t("SpeedTestPing"), format_ping(result.ping_ms)),
        (
            loc::t("SpeedTestStreams"),
            loc::t_fmt(
                "SpeedTestStreamsActive",
                &[&result
                    .per_stream_bps
                    .iter()
                    .filter(|&&bps| bps > 0)
                    .count()
                    .to_string()],
            ),
        ),
        (
            loc::t("SeekDuration"),
            format!("{:.1}s", result.elapsed_ms as f64 / 1000.0),
        ),
        (loc::t("SpeedTestServer"), result.server.clone()),
    ])];
    let max_stream_bps = result
        .per_stream_bps
        .iter()
        .copied()
        .max()
        .unwrap_or(1)
        .max(1);
    for (idx, bps) in result.per_stream_bps.iter().enumerate() {
        blocks.push(FlyoutBlock::ProgressBar {
            label: loc::t_fmt("SpeedTestStream", &[&(idx + 1).to_string()]),
            value_text: format_throughput(*bps),
            ratio: (*bps as f32 / max_stream_bps as f32).clamp(0.0, 1.0),
            tone: BarTone::Accent,
        });
    }
    blocks
}

#[cfg(test)]
mod tests;
