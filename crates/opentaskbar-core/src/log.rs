//! Minimal zero-thread append-only logger with size-capped rotation.
//!
//! In addition to the level-tagged lines, this module hosts the structured
//! shell telemetry used by the recovery/shell integration layer:
//! `EVENT <name> seq=<n> key=value ...` and
//! `Result(reason/ok/verified/ms/error)` records.

// Logging is best-effort by design: a failed directory create, rename or write
// must never take down the dock, and there is nowhere to report the error.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 512 * 1024;
/// Check file size for rotation every N writes instead of calling `metadata()` on every line.
const ROTATE_CHECK_STRIDE: u64 = 16;
/// Rotation destination for the shared `log.txt`, matching the original build's naming.
pub const RUST_LOG_BACKUP_FILE_NAME: &str = "log.old.txt";
/// Short-lived Rust-only log name used before the shared `log.txt` path was restored.
const PRE_SHARED_LOG_FILE_NAME: &str = "opentaskbar.log";

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static ROTATE_LOCK: Mutex<()> = Mutex::new(());
static WRITE_COUNT: AtomicU64 = AtomicU64::new(0);
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// If the default shared log does not exist yet but the former Rust-only log does,
/// move it over once so users only ever see a single diagnostics file.
fn migration_source(path: &Path) -> Option<PathBuf> {
    let is_shared_log = path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(crate::paths::RUST_LOG_FILE_NAME));
    if !is_shared_log || path.exists() {
        return None;
    }
    let legacy = path.with_file_name(PRE_SHARED_LOG_FILE_NAME);
    legacy.is_file().then_some(legacy)
}

pub fn init(path: PathBuf) {
    // Honor the caller's path; only the default shared path gets the one-time migration.
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Some(legacy) = migration_source(&path) {
        let _ = fs::rename(legacy, &path);
    }
    if LOG_PATH.set(path).is_err() {
        // `eprintln!` rather than `warn!`: the logger is already initialized and writing a
        // warning through it would obscure the fact that this call was ignored.
        eprintln!("log: init called more than once; keeping the first log path");
    }
}

/// Rotation destination. The shared `log.txt` always rotates to `log.old.txt`;
/// a relocated/custom log path keeps its own name plus `.old`.
fn rotated_log_path(path: &Path) -> PathBuf {
    let is_shared_log = path.file_name().is_some_and(|name| {
        name.eq_ignore_ascii_case(crate::paths::RUST_LOG_FILE_NAME)
            || name.eq_ignore_ascii_case(crate::paths::LEGACY_RUST_LOG_FILE_NAME)
    });
    if is_shared_log {
        path.with_file_name(RUST_LOG_BACKUP_FILE_NAME)
    } else {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        path.with_file_name(format!("{name}.old"))
    }
}

fn write_line(level: &str, message: &str) {
    let Some(path) = LOG_PATH.get() else {
        return;
    };
    let count = WRITE_COUNT.fetch_add(1, Ordering::Relaxed);
    if count.is_multiple_of(ROTATE_CHECK_STRIDE)
        && let Ok(_rotate_guard) = ROTATE_LOCK.try_lock()
        && fs::metadata(path).is_ok_and(|m| m.len() > MAX_LOG_BYTES)
    {
        let backup = rotated_log_path(path);
        let _ = fs::rename(path, backup);
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let line = format!("[{ts}] [{level}] {message}\n");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

pub fn info(message: impl AsRef<str>) {
    write_line("INFO", message.as_ref());
}

pub fn warn(message: impl AsRef<str>) {
    write_line("WARN", message.as_ref());
}

pub fn error(message: impl AsRef<str>) {
    write_line("ERROR", message.as_ref());
}

pub fn debug(message: impl AsRef<str>) {
    if std::env::var_os("OT_VERBOSE_LOG").is_some_and(|v| v == "1") {
        write_line("DEBUG", message.as_ref());
    }
}

// ---- Structured shell telemetry -------------------------------------------------

/// Monotonically increasing per-process event/broadcast sequence (never 0).
/// Mirrors `ShellTelemetry.NextSequence()` so a broadcast we sent ourselves
/// can be distinguished from a real Explorer restart during log correlation.
pub fn next_sequence() -> u64 {
    SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1
}

/// Writes a shell event with named fields in `key=value` form.
/// Use the `shell_event!` macro for the reference-style `EVENT name key=value` sugar.
pub fn event(name: &str, fields: &[(&str, String)]) {
    if fields.is_empty() {
        info(format!("EVENT {name}"));
        return;
    }
    let parts: Vec<String> = fields
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    info(format!("EVENT {name} {}", parts.join(" ")));
}

/// Logs a reconciliation/repair result with reason, success, verification and
/// optional extra fields. Mirrors `ShellTelemetry.Result(...)`.
pub fn result(operation: &str, reason: &str, ok: bool, verified: bool, fields: &[(&str, String)]) {
    let mut all = Vec::with_capacity(fields.len() + 3);
    all.push(("reason", reason.to_owned()));
    all.push(("ok", ok.to_string()));
    all.push(("verified", verified.to_string()));
    all.extend(fields.iter().map(|(k, v)| (*k, v.clone())));
    event(operation, &all);
}

/// Returns elapsed whole milliseconds since `start`, for `ms=` telemetry fields.
pub fn elapsed_ms(start: Instant) -> u128 {
    start.elapsed().as_millis()
}

/// Builds `EVENT name key=value` fields with the same shape as `ShellTelemetry`.
#[macro_export]
macro_rules! shell_event {
    ($name:expr $(, $key:ident = $value:expr)* $(,)?) => {{
        let fields: &[(&str, String)] = &[ $( (stringify!($key), ::std::string::ToString::to_string(&$value)) ),* ];
        $crate::log::event($name, fields);
    }};
}

/// Builds a `Result(reason/ok/verified)` event with optional extra fields.
#[macro_export]
macro_rules! shell_result {
    ($operation:expr, $reason:expr, $ok:expr, $verified:expr $(, $key:ident = $value:expr)* $(,)?) => {{
        let fields: &[(&str, String)] = &[ $( (stringify!($key), ::std::string::ToString::to_string(&$value)) ),* ];
        $crate::log::result($operation, $reason, $ok, $verified, fields);
    }};
}

// ---- Failure reporting ----------------------------------------------------------

/// Resolves a localization key the way `AppLog.ResolveMessage` does. The
/// locale catalog is owned by WS-H; core deliberately falls back to the key
/// itself (and substitutes `{0}`-style arguments) so logging never depends on
/// a UI crate or throws on a missing key.
pub fn resolve_message(message_key: &str, arguments: &[&str]) -> String {
    if message_key.trim().is_empty() {
        return String::new();
    }
    // Same single-pass substitution as `i18n::t_fmt`: sequential `str::replace` calls also
    // rewrote `{n}` sequences that arrived inside previously inserted argument text.
    crate::i18n::substitute_placeholders(message_key, arguments)
}

/// Writes one structured failure record (localization key + resolved text).
pub fn report_error(message_key: &str, arguments: &[&str]) {
    error(format!(
        "Failure key={message_key} | message={}",
        resolve_message(message_key, arguments)
    ));
}

#[cfg(test)]
#[path = "../tests/unit/log_tests.rs"]
mod tests;
