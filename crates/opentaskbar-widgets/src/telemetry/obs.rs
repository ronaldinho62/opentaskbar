//! OBS Studio widget data: recording, streaming and performance read from OBS's
//! built-in obs-websocket server (protocol v5) on this machine.
//!
//! One background worker keeps a single connection open while the widget is in
//! use (so OBS logs one client, not one per poll), reads the status every second
//! and forwards start / stop commands. The port and password come from OBS's own
//! obs-websocket settings file, found next to the running `obs64.exe` (portable
//! installs) or under `%APPDATA%\obs-studio`.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use sha2::{Digest, Sha256};

/// Widget id of the OBS widget.
pub const OBS_ID: &str = "obs";

/// How often the worker reads OBS's status.
const OBS_POLL: Duration = Duration::from_secs(1);
/// Poll cadence right after a command, until OBS reports the new state.
const OBS_FAST_POLL: Duration = Duration::from_millis(100);
/// How long a command's expected state is shown before OBS's own reading wins.
const OBS_EXPECT_FOR: Duration = Duration::from_secs(3);
/// Wait before trying again while OBS is closed or its server is off.
const OBS_RETRY: Duration = Duration::from_secs(3);
/// The worker stops once nothing has asked for OBS data for this long.
const OBS_IDLE_STOP: Duration = Duration::from_secs(15);

/// Why there is no OBS data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObsError {
    /// OBS is not running.
    NotRunning,
    /// OBS runs but its WebSocket server is off (or on another port).
    ServerOff,
    /// The server refused the password from OBS's settings file.
    AuthFailed,
    /// Anything else: an unexpected reply or a dropped connection.
    Unavailable,
}

impl ObsError {
    /// Locale key of the note shown for this state.
    pub fn status_key(self) -> &'static str {
        match self {
            Self::NotRunning => "ObsNotRunning",
            Self::ServerOff => "ObsServerOff",
            Self::AuthFailed => "ObsAuthFailed",
            Self::Unavailable => "SystemDataUnavailable",
        }
    }
}

/// One reading of OBS's state.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct ObsSnapshot {
    pub version: String,
    pub scene: String,
    pub recording: bool,
    pub record_paused: bool,
    pub record_ms: u64,
    pub record_bytes: u64,
    /// Recording bitrate measured between the last two readings, in kbit/s.
    pub record_kbps: f64,
    pub record_dir: String,
    pub streaming: bool,
    pub stream_reconnecting: bool,
    pub stream_ms: u64,
    pub stream_bytes: u64,
    /// Streaming bitrate measured between the last two readings, in kbit/s.
    pub stream_kbps: f64,
    /// Network congestion, `0` (none) to `1`.
    pub stream_congestion: f64,
    pub stream_dropped: u64,
    pub stream_frames: u64,
    /// `None` when the replay buffer is not set up in OBS.
    pub replay_buffer: Option<bool>,
    /// File of the last replay saved from the buffer during this OBS session.
    pub replay_last: String,
    pub virtual_cam: Option<bool>,
    pub cpu_percent: f64,
    pub memory_mb: f64,
    pub disk_free_mb: f64,
    pub fps: f64,
    pub render_ms: f64,
    pub render_skipped: u64,
    pub render_frames: u64,
    pub encode_skipped: u64,
    pub encode_frames: u64,
    /// When this reading was taken; running timers are extrapolated from it.
    pub taken_at: Option<Instant>,
}

impl ObsSnapshot {
    fn since_taken_ms(&self) -> u64 {
        self.taken_at.map_or(0, |at| {
            u64::try_from(at.elapsed().as_millis()).unwrap_or(u64::MAX)
        })
    }

    /// Recording time now: the last reading plus the time since, while recording runs.
    #[must_use]
    pub fn record_ms_now(&self) -> u64 {
        if self.recording && !self.record_paused {
            self.record_ms.saturating_add(self.since_taken_ms())
        } else {
            self.record_ms
        }
    }

    /// Streaming time now, extrapolated like [`Self::record_ms_now`].
    #[must_use]
    pub fn stream_ms_now(&self) -> u64 {
        if self.streaming {
            self.stream_ms.saturating_add(self.since_taken_ms())
        } else {
            self.stream_ms
        }
    }

    /// Whether a timer is running, so the chip needs a repaint every second.
    #[must_use]
    pub const fn is_ticking(&self) -> bool {
        (self.recording && !self.record_paused) || self.streaming
    }

    fn state_key(&self) -> (bool, bool, bool, bool, Option<bool>, String) {
        (
            self.recording,
            self.record_paused,
            self.streaming,
            self.stream_reconnecting,
            self.replay_buffer,
            format!("{}\u{1f}{}", self.scene, self.replay_last),
        )
    }
}

/// Last known OBS state, shared with the dock.
#[derive(Clone, Debug, Default)]
pub struct ObsCache {
    pub data: Option<ObsSnapshot>,
    pub error: Option<ObsError>,
    /// No reading yet since the widget started asking.
    pub connecting: bool,
}

/// Something to ask OBS to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObsCommand {
    StartRecord,
    StopRecord,
    ToggleRecordPause,
    StartStream,
    StopStream,
    ToggleReplayBuffer,
    SaveReplayBuffer,
    ToggleVirtualCam,
}

impl ObsCommand {
    fn request_type(self) -> &'static str {
        match self {
            Self::StartRecord => "StartRecord",
            Self::StopRecord => "StopRecord",
            Self::ToggleRecordPause => "ToggleRecordPause",
            Self::StartStream => "StartStream",
            Self::StopStream => "StopStream",
            Self::ToggleReplayBuffer => "ToggleReplayBuffer",
            Self::SaveReplayBuffer => "SaveReplayBuffer",
            Self::ToggleVirtualCam => "ToggleVirtualCam",
        }
    }
}

/// The state a command should lead to, shown at once and kept until OBS agrees.
#[derive(Clone, Copy, Debug)]
enum ObsExpect {
    Recording(bool),
    Paused(bool),
    Streaming(bool),
    Replay(bool),
}

impl ObsExpect {
    const fn met_by(self, snap: &ObsSnapshot) -> bool {
        match self {
            Self::Recording(on) => snap.recording == on,
            Self::Paused(on) => !snap.recording || snap.record_paused == on,
            Self::Streaming(on) => snap.streaming == on,
            Self::Replay(on) => match snap.replay_buffer {
                Some(active) => active == on,
                None => true,
            },
        }
    }

    fn apply(self, snap: &mut ObsSnapshot) {
        let now_record = snap.record_ms_now();
        let now_stream = snap.stream_ms_now();
        snap.taken_at = Some(Instant::now());
        match self {
            Self::Recording(on) => {
                snap.recording = on;
                snap.record_paused = false;
                snap.record_ms = 0;
                snap.record_bytes = 0;
                snap.record_kbps = 0.0;
                snap.stream_ms = now_stream;
            }
            Self::Paused(on) => {
                snap.record_paused = on;
                snap.record_ms = now_record;
                snap.stream_ms = now_stream;
            }
            Self::Streaming(on) => {
                snap.streaming = on;
                snap.stream_ms = 0;
                snap.stream_kbps = 0.0;
                snap.record_ms = now_record;
            }
            Self::Replay(on) => {
                if snap.replay_buffer.is_some() {
                    snap.replay_buffer = Some(on);
                }
                snap.record_ms = now_record;
                snap.stream_ms = now_stream;
            }
        }
    }
}

type ObsListener = dyn Fn() + Send + Sync;

fn listeners() -> &'static Mutex<Vec<Weak<ObsListener>>> {
    static LISTENERS: OnceLock<Mutex<Vec<Weak<ObsListener>>>> = OnceLock::new();
    LISTENERS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Calls `listener` whenever OBS's state changes (recording, streaming, scene or
/// reachability), for as long as the caller keeps its `Arc`.
pub fn subscribe_obs_updates(listener: &Arc<ObsListener>) {
    let mut list = listeners()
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

fn notify_obs_change() {
    let live: Vec<_> = {
        let mut list = listeners()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        list.retain(|l| l.strong_count() > 0);
        list.iter().filter_map(Weak::upgrade).collect()
    };
    for listener in live {
        listener();
    }
}

/// Replaces the cache under `update` and tells the listeners if the visible state
/// changed.
fn publish(update: impl FnOnce(&mut ObsCache)) {
    type StateKey = (
        Option<(bool, bool, bool, bool, Option<bool>, String)>,
        Option<ObsError>,
    );
    fn key(cache: &ObsCache) -> StateKey {
        (cache.data.as_ref().map(ObsSnapshot::state_key), cache.error)
    }
    let mut cache = obs_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let before = key(&cache);
    update(&mut cache);
    let changed = before != key(&cache);
    drop(cache);
    if changed {
        notify_obs_change();
    }
}

struct Worker {
    running: bool,
    last_demand: Instant,
    commands: Option<Sender<(ObsCommand, Option<ObsExpect>)>>,
}

fn worker() -> &'static Mutex<Worker> {
    static WORKER: OnceLock<Mutex<Worker>> = OnceLock::new();
    WORKER.get_or_init(|| {
        Mutex::new(Worker {
            running: false,
            last_demand: Instant::now(),
            commands: None,
        })
    })
}

/// The shared OBS state.
pub fn obs_cache() -> &'static Mutex<ObsCache> {
    static CACHE: OnceLock<Mutex<ObsCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(ObsCache::default()))
}

fn set_cache(update: impl FnOnce(&mut ObsCache)) {
    let mut cache = obs_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    update(&mut cache);
}

/// Keeps the OBS worker running (starting it if needed). Call it whenever the widget
/// shows; the worker stops by itself once nobody has called this for a while.
pub fn refresh_obs() {
    let mut state = worker()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    state.last_demand = Instant::now();
    if state.running {
        return;
    }
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("otb-obs".to_owned())
        .spawn(move || run_worker(&rx));
    if spawned.is_ok() {
        state.running = true;
        state.commands = Some(tx);
        drop(state);
        set_cache(|cache| cache.connecting = cache.data.is_none() && cache.error.is_none());
    }
}

/// Sends `command` to OBS (through the running worker). Recording and streaming
/// commands show their new state at once; OBS's own reading takes over as soon as it
/// agrees (or after a few seconds if the command did not take effect).
pub fn obs_command(command: ObsCommand) {
    refresh_obs();
    let current = obs_cache().lock().ok().and_then(|c| c.data.clone());
    let expect = current.as_ref().and_then(|snap| match command {
        ObsCommand::StartRecord => Some(ObsExpect::Recording(true)),
        ObsCommand::StopRecord => Some(ObsExpect::Recording(false)),
        ObsCommand::ToggleRecordPause if snap.recording => {
            Some(ObsExpect::Paused(!snap.record_paused))
        }
        ObsCommand::StartStream => Some(ObsExpect::Streaming(true)),
        ObsCommand::StopStream => Some(ObsExpect::Streaming(false)),
        ObsCommand::ToggleReplayBuffer => {
            snap.replay_buffer.map(|active| ObsExpect::Replay(!active))
        }
        _ => None,
    });
    let sent = {
        let state = worker()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state
            .commands
            .as_ref()
            .is_some_and(|tx| tx.send((command, expect)).is_ok())
    };
    if sent && let Some(expect) = expect {
        publish(|cache| {
            if let Some(snap) = cache.data.as_mut() {
                expect.apply(snap);
            }
        });
    }
}

fn run_worker(commands: &Receiver<(ObsCommand, Option<ObsExpect>)>) {
    let mut conn: Option<ObsConnection> = None;
    let mut last: Option<(Instant, u64, u64)> = None;
    let mut expect: Option<(ObsExpect, Instant)> = None;
    loop {
        let mut state = worker()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.last_demand.elapsed() > OBS_IDLE_STOP {
            state.running = false;
            state.commands = None;
            drop(state);
            break;
        }
        drop(state);
        if conn.is_none() {
            match ObsConnection::open() {
                Ok(c) => conn = Some(c),
                Err(error) => {
                    publish(|cache| {
                        cache.data = None;
                        cache.error = Some(error);
                        cache.connecting = false;
                    });
                    last = None;
                    expect = None;
                    // Commands while OBS is unreachable are dropped.
                    while commands.try_recv().is_ok() {}
                    if matches!(
                        commands.recv_timeout(OBS_RETRY),
                        Err(RecvTimeoutError::Disconnected)
                    ) {
                        break;
                    }
                    continue;
                }
            }
        }
        let Some(c) = conn.as_mut() else { continue };
        let mut failed = false;
        while let Ok((command, wanted)) = commands.try_recv() {
            if c.request(command.request_type()).is_err() {
                failed = true;
                break;
            }
            c.refresh_slow_requests();
            if let Some(wanted) = wanted {
                expect = Some((wanted, Instant::now()));
            }
        }
        if !failed {
            match c.snapshot() {
                Ok(mut snap) => {
                    let now = Instant::now();
                    snap.taken_at = Some(now);
                    if let Some((at, rec, stream)) = last {
                        let secs = now.duration_since(at).as_secs_f64().max(0.001);
                        let kbps = |now_b: u64, then_b: u64| {
                            now_b.saturating_sub(then_b) as f64 * 8.0 / 1000.0 / secs
                        };
                        if snap.recording && !snap.record_paused {
                            snap.record_kbps = kbps(snap.record_bytes, rec);
                        }
                        if snap.streaming {
                            snap.stream_kbps = kbps(snap.stream_bytes, stream);
                        }
                    }
                    last = Some((now, snap.record_bytes, snap.stream_bytes));
                    // Until OBS reports what a command asked for, keep showing the
                    // expected state instead of flicking back to the old one.
                    let waiting = expect.is_some_and(|(wanted, since)| {
                        !wanted.met_by(&snap) && since.elapsed() < OBS_EXPECT_FOR
                    });
                    if !waiting {
                        expect = None;
                    }
                    publish(|cache| {
                        if waiting {
                            if let Some(shown) = cache.data.as_mut() {
                                // Fresh numbers, expected state.
                                let keep = (
                                    shown.recording,
                                    shown.record_paused,
                                    shown.record_ms_now(),
                                    shown.streaming,
                                    shown.stream_ms_now(),
                                    shown.replay_buffer,
                                );
                                *shown = ObsSnapshot {
                                    recording: keep.0,
                                    record_paused: keep.1,
                                    record_ms: keep.2,
                                    streaming: keep.3,
                                    stream_ms: keep.4,
                                    replay_buffer: keep.5,
                                    ..snap
                                };
                            }
                        } else {
                            cache.data = Some(snap);
                        }
                        cache.error = None;
                        cache.connecting = false;
                    });
                }
                Err(_) => failed = true,
            }
        }
        if failed {
            conn = None;
            last = None;
            expect = None;
            publish(|cache| {
                cache.data = None;
                cache.error = Some(if obs_process_path().is_some() {
                    ObsError::Unavailable
                } else {
                    ObsError::NotRunning
                });
            });
            continue;
        }
        // Wait for the next poll, waking early for a command; poll fast while a
        // command's result is still pending.
        let wait = if expect.is_some() {
            OBS_FAST_POLL
        } else {
            OBS_POLL
        };
        match commands.recv_timeout(wait) {
            Ok((command, wanted)) => {
                if let Some(c) = conn.as_mut() {
                    if c.request(command.request_type()).is_err() {
                        conn = None;
                    } else {
                        c.refresh_slow_requests();
                    }
                }
                if let Some(wanted) = wanted {
                    expect = Some((wanted, Instant::now()));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

// ---- Locating OBS and its WebSocket settings ----

/// Full path of the running `obs64.exe`, if OBS is running.
#[cfg(windows)]
fn obs_process_path() -> Option<PathBuf> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    let mut pids = vec![0u32; 4096];
    let mut needed = 0u32;
    // SAFETY: `pids` is a live buffer; `needed` receives the byte count written.
    if unsafe {
        EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * size_of::<u32>()) as u32,
            &raw mut needed,
        )
    } == 0
    {
        return None;
    }
    let count = (needed as usize / size_of::<u32>()).min(pids.len());
    let mut buffer = [0u16; 1024];
    for &pid in &pids[..count] {
        if pid == 0 {
            continue;
        }
        // SAFETY: the handle is closed below; the buffer outlives the call.
        let path = unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                continue;
            }
            let mut len = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &raw mut len) != 0;
            let _ = CloseHandle(process);
            if !ok {
                continue;
            }
            String::from_utf16_lossy(&buffer[..len as usize])
        };
        let name = Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if name.eq_ignore_ascii_case("obs64.exe") || name.eq_ignore_ascii_case("obs.exe") {
            return Some(PathBuf::from(path));
        }
    }
    None
}

#[cfg(not(windows))]
fn obs_process_path() -> Option<PathBuf> {
    None
}

/// Candidate obs-websocket settings files, portable install first.
fn obs_config_candidates(exe: Option<&Path>) -> Vec<PathBuf> {
    const REL: &str = "obs-studio/plugin_config/obs-websocket/config.json";
    let mut out = Vec::new();
    // <root>\bin\64bit\obs64.exe → <root>\config\obs-studio\...
    if let Some(root) = exe
        .and_then(Path::parent)
        .and_then(Path::parent)
        .and_then(Path::parent)
    {
        out.push(root.join("config").join(REL));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        out.push(PathBuf::from(appdata).join(REL));
    }
    out
}

/// Port and password of OBS's WebSocket server, from its settings file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObsServerConfig {
    pub enabled: bool,
    pub port: u16,
    pub password: Option<String>,
}

/// Parses an obs-websocket `config.json`.
pub fn parse_obs_server_config(json: &str) -> Option<ObsServerConfig> {
    let root: serde_json::Value = serde_json::from_str(json).ok()?;
    let auth = root
        .get("auth_required")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    Some(ObsServerConfig {
        enabled: root
            .get("server_enabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        port: root
            .get("server_port")
            .and_then(serde_json::Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or(4455),
        password: root
            .get("server_password")
            .and_then(serde_json::Value::as_str)
            .filter(|p| auth && !p.is_empty())
            .map(str::to_owned),
    })
}

fn obs_server_config(exe: Option<&Path>) -> ObsServerConfig {
    obs_config_candidates(exe)
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .and_then(|raw| parse_obs_server_config(&raw))
        .unwrap_or(ObsServerConfig {
            enabled: true,
            port: 4455,
            password: None,
        })
}

// ---- obs-websocket v5 over a minimal WebSocket client ----

/// The `authentication` string of an Identify message.
pub fn obs_auth_response(password: &str, salt: &str, challenge: &str) -> String {
    let secret = B64.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    B64.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

fn random_bytes<const N: usize>() -> [u8; N] {
    use std::hash::{BuildHasher, Hasher};
    let mut out = [0u8; N];
    for chunk in out.chunks_mut(8) {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        let bytes = hasher.finish().to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    out
}

/// One client-to-server text frame (masked, as the protocol requires).
pub fn ws_encode_text(payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x81);
    match payload.len() {
        n @ 0..=125 => frame.push(0x80 | n as u8),
        n @ 126..=0xFFFF => {
            frame.push(0xFE);
            frame.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            frame.push(0xFF);
            frame.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    frame
}

struct ObsConnection {
    stream: TcpStream,
    next_id: u64,
    /// Status readings taken on this connection.
    polls: u64,
    /// Values of the slow requests, kept between the readings that skip them.
    version: String,
    record_dir: String,
    replay_last: String,
    replay_active: bool,
}

impl ObsConnection {
    fn open() -> Result<Self, ObsError> {
        let exe = obs_process_path().ok_or(ObsError::NotRunning)?;
        let config = obs_server_config(Some(&exe));
        let addr = SocketAddr::from(([127, 0, 0, 1], config.port));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500))
            .map_err(|_| ObsError::ServerOff)?;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
        let mut conn = Self {
            stream,
            next_id: 0,
            polls: 0,
            version: String::new(),
            record_dir: String::new(),
            replay_last: String::new(),
            replay_active: false,
        };
        conn.handshake(config.port)
            .map_err(|_| ObsError::Unavailable)?;
        let hello = conn.read_message().map_err(|_| ObsError::Unavailable)?;
        if hello.get("op").and_then(serde_json::Value::as_u64) != Some(0) {
            return Err(ObsError::Unavailable);
        }
        let mut identify = serde_json::json!({
            "op": 1,
            "d": { "rpcVersion": 1, "eventSubscriptions": 0 }
        });
        if let Some(auth) = hello.pointer("/d/authentication") {
            let password = config.password.as_deref().ok_or(ObsError::AuthFailed)?;
            let salt = auth
                .get("salt")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let challenge = auth
                .get("challenge")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            identify["d"]["authentication"] =
                serde_json::Value::String(obs_auth_response(password, salt, challenge));
        }
        conn.send(&identify).map_err(|_| ObsError::Unavailable)?;
        // A wrong password closes the socket (code 4009) instead of answering.
        match conn.read_message() {
            Ok(reply) if reply.get("op").and_then(serde_json::Value::as_u64) == Some(2) => Ok(conn),
            Ok(_) => Err(ObsError::Unavailable),
            Err(WsError::Closed(4009)) => Err(ObsError::AuthFailed),
            Err(_) => Err(if config.password.is_some() {
                ObsError::AuthFailed
            } else {
                ObsError::Unavailable
            }),
        }
    }

    fn handshake(&mut self, port: u16) -> std::io::Result<()> {
        let key = B64.encode(random_bytes::<16>());
        let request = format!(
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Protocol: obswebsocket.json\r\n\r\n"
        );
        self.stream.write_all(request.as_bytes())?;
        // Read the response head byte by byte so no frame bytes are swallowed.
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            self.stream.read_exact(&mut byte)?;
            head.push(byte[0]);
            if head.len() > 8192 {
                return Err(std::io::Error::other("oversized handshake"));
            }
        }
        let status = String::from_utf8_lossy(&head);
        if status.starts_with("HTTP/1.1 101") {
            Ok(())
        } else {
            Err(std::io::Error::other("upgrade refused"))
        }
    }

    fn send(&mut self, message: &serde_json::Value) -> Result<(), WsError> {
        let frame = ws_encode_text(message.to_string().as_bytes(), random_bytes::<4>());
        self.stream.write_all(&frame).map_err(|_| WsError::Io)
    }

    fn read_frame(&mut self) -> Result<(u8, Vec<u8>), WsError> {
        let mut head = [0u8; 2];
        self.stream.read_exact(&mut head).map_err(|_| WsError::Io)?;
        let opcode = head[0] & 0x0F;
        let masked = head[1] & 0x80 != 0;
        let len = match head[1] & 0x7F {
            126 => {
                let mut b = [0u8; 2];
                self.stream.read_exact(&mut b).map_err(|_| WsError::Io)?;
                u64::from(u16::from_be_bytes(b))
            }
            127 => {
                let mut b = [0u8; 8];
                self.stream.read_exact(&mut b).map_err(|_| WsError::Io)?;
                u64::from_be_bytes(b)
            }
            n => u64::from(n),
        };
        if len > 16 * 1024 * 1024 {
            return Err(WsError::Io);
        }
        let mut mask = [0u8; 4];
        if masked {
            self.stream.read_exact(&mut mask).map_err(|_| WsError::Io)?;
        }
        let mut payload = vec![0u8; len as usize];
        self.stream
            .read_exact(&mut payload)
            .map_err(|_| WsError::Io)?;
        if masked {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
        }
        Ok((head[0] & 0x80 | opcode, payload))
    }

    /// The next JSON message, answering pings and joining fragments.
    fn read_message(&mut self) -> Result<serde_json::Value, WsError> {
        let mut data = Vec::new();
        loop {
            let (fin_op, payload) = self.read_frame()?;
            match fin_op & 0x0F {
                0x8 => {
                    let code = payload
                        .get(..2)
                        .map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
                    return Err(WsError::Closed(code));
                }
                0x9 => {
                    // Pong with the same payload.
                    let mut frame = ws_encode_text(&payload, random_bytes::<4>());
                    frame[0] = 0x8A;
                    self.stream.write_all(&frame).map_err(|_| WsError::Io)?;
                }
                0xA => {}
                _ => {
                    data.extend_from_slice(&payload);
                    if fin_op & 0x80 != 0 {
                        return serde_json::from_slice(&data).map_err(|_| WsError::Io);
                    }
                }
            }
        }
    }

    /// Sends one request and waits for its response.
    fn request(&mut self, request_type: &str) -> Result<serde_json::Value, WsError> {
        self.next_id += 1;
        let id = format!("r{}", self.next_id);
        self.send(&serde_json::json!({
            "op": 6,
            "d": { "requestType": request_type, "requestId": id }
        }))?;
        loop {
            let message = self.read_message()?;
            if message.get("op").and_then(serde_json::Value::as_u64) == Some(7)
                && message
                    .pointer("/d/requestId")
                    .and_then(serde_json::Value::as_str)
                    == Some(id.as_str())
            {
                return Ok(message);
            }
        }
    }

    fn snapshot(&mut self) -> Result<ObsSnapshot, WsError> {
        self.next_id += 1;
        let id = format!("b{}", self.next_id);
        let names = obs_status_requests(self.polls, self.replay_active);
        self.polls += 1;
        let requests: Vec<_> = names
            .iter()
            .map(|r| serde_json::json!({ "requestType": r }))
            .collect();
        self.send(&serde_json::json!({
            "op": 8,
            "d": { "requestId": id, "haltOnFailure": false, "requests": requests }
        }))?;
        loop {
            let message = self.read_message()?;
            if message.get("op").and_then(serde_json::Value::as_u64) == Some(9)
                && message
                    .pointer("/d/requestId")
                    .and_then(serde_json::Value::as_str)
                    == Some(id.as_str())
            {
                let mut snap = parse_obs_batch(&message);
                let asked = |name: &str| names.contains(&name);
                keep_or_store(asked("GetVersion"), &mut snap.version, &mut self.version);
                keep_or_store(
                    asked("GetRecordDirectory"),
                    &mut snap.record_dir,
                    &mut self.record_dir,
                );
                keep_or_store(
                    asked("GetLastReplayBufferReplay"),
                    &mut snap.replay_last,
                    &mut self.replay_last,
                );
                self.replay_active = snap.replay_buffer == Some(true);
                return Ok(snap);
            }
        }
    }

    /// Makes the next reading include the slow requests (after a command such as
    /// saving a replay, whose result they report).
    fn refresh_slow_requests(&mut self) {
        self.polls = 0;
    }
}

/// Stores a freshly read value, or fills a skipped one from the stored copy.
fn keep_or_store(asked: bool, value: &mut String, stored: &mut String) {
    if asked {
        stored.clone_from(value);
    } else {
        value.clone_from(stored);
    }
}

impl Drop for ObsConnection {
    fn drop(&mut self) {
        // Close politely so OBS logs a clean disconnect.
        let mut frame = ws_encode_text(&1000u16.to_be_bytes(), random_bytes::<4>());
        frame[0] = 0x88;
        let _ = self.stream.write_all(&frame);
    }
}

#[derive(Debug)]
enum WsError {
    Io,
    Closed(u16),
}

/// The requests every status reading makes.
const OBS_STATUS_REQUESTS: [&str; 6] = [
    "GetRecordStatus",
    "GetStreamStatus",
    "GetStats",
    "GetCurrentProgramScene",
    "GetReplayBufferStatus",
    "GetVirtualCamStatus",
];

/// Readings between two asks for values that rarely change (version, folder).
const OBS_SLOW_EVERY: u64 = 30;

/// Requests of the `poll`-th reading on a connection: the live status every
/// time, the OBS version and recording folder on the first reading and then
/// every [`OBS_SLOW_EVERY`] readings, and the last saved replay only while the
/// replay buffer runs (or with the slow requests).
pub fn obs_status_requests(poll: u64, replay_active: bool) -> Vec<&'static str> {
    let mut names = OBS_STATUS_REQUESTS.to_vec();
    let slow = poll.is_multiple_of(OBS_SLOW_EVERY);
    if slow {
        names.extend(["GetVersion", "GetRecordDirectory"]);
    }
    if slow || replay_active {
        names.push("GetLastReplayBufferReplay");
    }
    names
}

/// Reads a `RequestBatchResponse` (op 9) into a snapshot; failed requests leave
/// their fields at the default.
pub fn parse_obs_batch(message: &serde_json::Value) -> ObsSnapshot {
    let mut snap = ObsSnapshot::default();
    let Some(results) = message
        .pointer("/d/results")
        .and_then(serde_json::Value::as_array)
    else {
        return snap;
    };
    for result in results {
        let ok = result
            .pointer("/requestStatus/result")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let Some(kind) = result
            .get("requestType")
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        let empty = serde_json::Value::Null;
        let data = result.get("responseData").unwrap_or(&empty);
        let b = |k: &str| {
            data.get(k)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        };
        let u = |k: &str| {
            data.get(k)
                .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f.max(0.0) as u64)))
                .unwrap_or(0)
        };
        let f = |k: &str| {
            data.get(k)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0)
        };
        let s = |k: &str| {
            data.get(k)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        match kind {
            "GetVersion" if ok => snap.version = s("obsVersion"),
            "GetRecordStatus" if ok => {
                snap.recording = b("outputActive");
                snap.record_paused = b("outputPaused");
                snap.record_ms = u("outputDuration");
                snap.record_bytes = u("outputBytes");
            }
            "GetStreamStatus" if ok => {
                snap.streaming = b("outputActive");
                snap.stream_reconnecting = b("outputReconnecting");
                snap.stream_ms = u("outputDuration");
                snap.stream_bytes = u("outputBytes");
                snap.stream_congestion = f("outputCongestion").clamp(0.0, 1.0);
                snap.stream_dropped = u("outputSkippedFrames");
                snap.stream_frames = u("outputTotalFrames");
            }
            "GetStats" if ok => {
                snap.cpu_percent = f("cpuUsage");
                snap.memory_mb = f("memoryUsage");
                snap.disk_free_mb = f("availableDiskSpace");
                snap.fps = f("activeFps");
                snap.render_ms = f("averageFrameRenderTime");
                snap.render_skipped = u("renderSkippedFrames");
                snap.render_frames = u("renderTotalFrames");
                snap.encode_skipped = u("outputSkippedFrames");
                snap.encode_frames = u("outputTotalFrames");
            }
            "GetCurrentProgramScene" if ok => {
                data.get("sceneName")
                    .or_else(|| data.get("currentProgramSceneName"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .clone_into(&mut snap.scene);
            }
            "GetReplayBufferStatus" => snap.replay_buffer = ok.then(|| b("outputActive")),
            "GetVirtualCamStatus" => snap.virtual_cam = ok.then(|| b("outputActive")),
            "GetRecordDirectory" if ok => snap.record_dir = s("recordDirectory"),
            "GetLastReplayBufferReplay" if ok => snap.replay_last = s("savedReplayPath"),
            _ => {}
        }
    }
    snap
}

/// `h:mm:ss` (or `m:ss` under an hour) of a duration in milliseconds.
pub fn obs_duration_text(ms: u64) -> String {
    let secs = ms / 1000;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Compact size of a byte count (`850 MB`, `2.4 GB`).
pub fn obs_bytes_text(bytes: u64) -> String {
    let mb = bytes as f64 / 1_000_000.0;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{mb:.0} MB")
    }
}

#[cfg(test)]
#[path = "../../tests/unit/obs_tests.rs"]
mod tests;
