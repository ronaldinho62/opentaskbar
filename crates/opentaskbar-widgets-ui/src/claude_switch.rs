//! Fork: the Claude account switcher that used to be the separate "Claude Hesap" tray app.
//!
//! - Switching to an account points the user's `CLAUDE_CONFIG_DIR` (Claude Code) at its
//!   config folder and swaps the Claude desktop app's sign-in pieces for the ones saved for
//!   that account, closing and reopening the app around the swap. Only those pieces move:
//!   the app's data folder (chats, settings) stays shared by both accounts.
//! - Each account's 5-hour and weekly quota comes from `claude-hesap-kota.json` in its
//!   config folder, written by the Claude Code status-line script and by the window
//!   starter below.
//! - A toast warns once per quota window when an account passes 90 %.
//! - When an account's 5-hour window has ended (or is unknown) and its weekly quota is not
//!   used up, one tiny hidden Claude Code request ("merhaba", Haiku, no tools, no session
//!   kept) starts a new window. Its `rate_limit_event` gives the exact reset times.
//!
//! The state files stay in `~/.claude-hesap` so the old tray app's saved sign-ins,
//! warned windows and desktop account carry over.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use opentaskbar_core::i18n as loc;
use opentaskbar_core::log;
use opentaskbar_core::settings::DockSettings;
use serde_json::Value;

use super::telemetry;

/// Settings key: start a new 5-hour window once the last one ended (on by default).
pub const AUTO_START_SETTING: &str = "AiClaudeAutoStartWindow";
/// Settings key: warn when an account's quota passes [`QUOTA_ALERT_PERCENT`] (on by default).
pub const QUOTA_ALERT_SETTING: &str = "AiClaudeQuotaAlert";
/// Used share (percent) at which the quota toast fires.
pub const QUOTA_ALERT_PERCENT: f64 = 90.0;

const QUOTA_FILE: &str = "claude-hesap-kota.json";
const DESKTOP_PACKAGE: &str = "claude_pzs8sxrjxfjjc";
const DESKTOP_TARGET: &str = r"shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude";
/// Files that make up the desktop app's sign-in. The cookies and the token cache are
/// encrypted with the key in `Local State`, so they always move together.
const LOGIN_FILES: [&str; 3] = [
    "Local State",
    r"Network\Cookies",
    r"Network\Cookies-journal",
];
/// Sign-in fields of the desktop app's `config.json`.
const LOGIN_FIELDS: [&str; 3] = [
    "oauth:tokenCacheV2",
    "lastKnownAccountUuid",
    "nonHardwareKey",
];
const TICK_EVERY: Duration = Duration::from_secs(120);
const START_TIMEOUT: Duration = Duration::from_secs(180);
const START_RETRY_SECS: i64 = 15 * 60;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn extra_bool(settings: &DockSettings, key: &str, default: bool) -> bool {
    settings
        .extra
        .get(key)
        .and_then(|value| {
            value
                .as_bool()
                .or_else(|| value.as_str().map(|s| s.eq_ignore_ascii_case("true")))
        })
        .unwrap_or(default)
}

/// Whether a new 5-hour window starts on its own once the last one ended.
#[must_use]
pub fn auto_start_enabled(settings: &DockSettings) -> bool {
    extra_bool(settings, AUTO_START_SETTING, true)
}

/// Whether a toast warns when an account's quota passes 90 %.
#[must_use]
pub fn quota_alert_enabled(settings: &DockSettings) -> bool {
    extra_bool(settings, QUOTA_ALERT_SETTING, true)
}

fn now_secs() -> i64 {
    telemetry::unix_now_ms() / 1000
}

fn hesap_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".claude-hesap"))
}

// --- Quota file -------------------------------------------------------------------------

/// One quota window: the used share in percent and when it resets (Unix seconds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuotaWindow {
    pub used: f64,
    pub resets_at: i64,
}

impl QuotaWindow {
    /// The used share while the window still runs; `None` once it has reset.
    #[must_use]
    pub fn live_percent(&self, now: i64) -> Option<f64> {
        (self.resets_at > now).then_some(self.used)
    }
}

/// An account's quota as last recorded.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quota {
    /// When it was recorded (Unix seconds).
    pub updated: i64,
    pub five_hour: Option<QuotaWindow>,
    pub seven_day: Option<QuotaWindow>,
}

fn number(value: Option<&Value>) -> Option<f64> {
    value.and_then(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()))
}

fn quota_window(value: Option<&Value>) -> Option<QuotaWindow> {
    let value = value?;
    Some(QuotaWindow {
        used: number(value.get("used_percentage"))?,
        resets_at: number(value.get("resets_at"))? as i64,
    })
}

/// Parses a `claude-hesap-kota.json` text.
#[must_use]
pub fn parse_quota(text: &str) -> Option<Quota> {
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    Some(Quota {
        updated: number(value.get("guncelleme")).map_or(0, |n| n as i64),
        five_hour: quota_window(value.get("five_hour")),
        seven_day: quota_window(value.get("seven_day")),
    })
}

fn quota_json(quota: &Quota) -> String {
    let window = |w: Option<QuotaWindow>| {
        w.map_or(
            Value::Null,
            |w| serde_json::json!({ "used_percentage": w.used, "resets_at": w.resets_at }),
        )
    };
    serde_json::to_string_pretty(&serde_json::json!({
        "guncelleme": quota.updated,
        "five_hour": window(quota.five_hour),
        "seven_day": window(quota.seven_day),
    }))
    .unwrap_or_default()
}

/// The quota recorded in the config folder `dir`.
#[must_use]
pub fn read_quota(dir: &Path) -> Option<Quota> {
    parse_quota(&std::fs::read_to_string(dir.join(QUOTA_FILE)).ok()?)
}

fn write_quota(dir: &Path, quota: &Quota) -> std::io::Result<()> {
    let tmp = dir.join(format!("claude-hesap-kota.{}.tmp", std::process::id()));
    std::fs::write(&tmp, quota_json(quota))?;
    std::fs::rename(&tmp, dir.join(QUOTA_FILE))
}

/// The quota in the last `rate_limit_event` of Claude Code's `stream-json` output.
#[must_use]
pub fn quota_from_stream(output: &str, now: i64) -> Option<Quota> {
    let window = |value: Option<&Value>| {
        let value = value?;
        Some(QuotaWindow {
            used: number(value.get("utilization"))? * 100.0,
            resets_at: number(value.get("resetsAt"))? as i64,
        })
    };
    let mut found = None;
    for line in output
        .lines()
        .filter(|line| line.contains("rate_limit_event"))
    {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if event.get("type").and_then(Value::as_str) != Some("rate_limit_event") {
            continue;
        }
        if let Some(windows) = event.pointer("/rate_limit_info/unifiedWindows") {
            found = Some(windows.clone());
        }
    }
    let windows = found?;
    let five_hour = window(windows.get("five_hour"))?;
    Some(Quota {
        updated: now,
        five_hour: Some(five_hour),
        seven_day: window(windows.get("seven_day")),
    })
}

/// Whether an account needs a request to open a new 5-hour window: its window ended or is
/// unknown, and its weekly quota is not used up.
#[must_use]
pub fn window_start_due(quota: Option<&Quota>, now: i64) -> bool {
    let Some(quota) = quota else {
        return true;
    };
    if quota.five_hour.is_some_and(|w| w.resets_at > now) {
        return false;
    }
    !quota
        .seven_day
        .is_some_and(|w| w.used >= 100.0 && w.resets_at > now)
}

/// Short quota text of one account for its menu row, e.g. `5h 12% · week 43%`.
#[must_use]
pub fn quota_summary(quota: Option<&Quota>, now: i64) -> String {
    let Some(quota) = quota else {
        return loc::t("ClaudeQuotaNoData").to_owned();
    };
    let percent = |w: Option<QuotaWindow>| {
        w.and_then(|w| w.live_percent(now)).map_or_else(
            || "–".to_owned(),
            |p| loc::t_fmt("Percent", &[&format!("{}", p.round() as i64)]),
        )
    };
    loc::t_fmt(
        "ClaudeQuotaSummary",
        &[&percent(quota.five_hour), &percent(quota.seven_day)],
    )
}

/// Detail lines of one account's quota: each window with its reset, then the data age.
#[must_use]
pub fn quota_details(quota: Option<&Quota>, now: i64) -> Vec<String> {
    let Some(quota) = quota else {
        return vec![loc::t("ClaudeQuotaNoDataHint").to_owned()];
    };
    let line = |key: &str, w: Option<QuotaWindow>| {
        let name = loc::t(key);
        match w {
            None => loc::t_fmt("ClaudeQuotaWindowNoData", &[name]),
            Some(w) if w.resets_at <= now => loc::t_fmt("ClaudeQuotaWindowReset", &[name]),
            Some(w) => loc::t_fmt(
                "ClaudeQuotaWindowLine",
                &[
                    name,
                    &loc::t_fmt("Percent", &[&format!("{}", w.used.round() as i64)]),
                    &telemetry::countdown_from_unix(w.resets_at, now.max(0) as u64)
                        .unwrap_or_default(),
                ],
            ),
        }
    };
    let mut lines = vec![
        line("ClaudeQuotaFiveHour", quota.five_hour),
        line("ClaudeQuotaWeek", quota.seven_day),
    ];
    if quota.updated > 0 {
        let minutes = (now - quota.updated).max(0) / 60;
        lines.push(if minutes < 1 {
            loc::t("ClaudeQuotaAgeNow").to_owned()
        } else {
            let age = telemetry::countdown_from_unix(now + minutes * 60, now.max(0) as u64)
                .unwrap_or_default();
            loc::t_fmt("ClaudeQuotaAge", &[&age])
        });
    }
    lines
}

// --- Quota alerts -----------------------------------------------------------------------

/// Windows of `quota` at or over the alert level that were not announced yet:
/// `(key, window name key, percent, reset)`. The key matches the old tray app's.
#[must_use]
pub(crate) fn due_alerts(
    label: &str,
    quota: &Quota,
    now: i64,
    announced: &HashSet<String>,
) -> Vec<(String, &'static str, f64, i64)> {
    [
        ("five_hour", "ClaudeQuotaFiveHour", quota.five_hour),
        ("seven_day", "ClaudeQuotaWeek", quota.seven_day),
    ]
    .into_iter()
    .filter_map(|(id, name, window)| {
        let window = window?;
        let used = window.live_percent(now)?;
        let key = format!("{label}|{id}|{}", window.resets_at);
        (used >= QUOTA_ALERT_PERCENT && !announced.contains(&key)).then_some((
            key,
            name,
            used,
            window.resets_at,
        ))
    })
    .collect()
}

fn read_announced() -> HashSet<String> {
    let Some(path) = hesap_dir().map(|dir| dir.join("bildirimler.json")) else {
        return HashSet::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashSet::new();
    };
    match serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        Ok(Value::String(item)) => HashSet::from([item]),
        _ => HashSet::new(),
    }
}

fn write_announced(keys: &HashSet<String>, now: i64) {
    let Some(dir) = hesap_dir() else {
        return;
    };
    let mut kept: Vec<&String> = keys
        .iter()
        .filter(|key| {
            key.rsplit('|')
                .next()
                .and_then(|reset| reset.parse::<i64>().ok())
                .is_some_and(|reset| reset > now)
        })
        .collect();
    kept.sort();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(text) = serde_json::to_string_pretty(&kept) {
        let _ = std::fs::write(dir.join("bildirimler.json"), text);
    }
}

fn check_alerts(accounts: &[telemetry::ClaudeAccount], now: i64) {
    let mut announced = read_announced();
    let mut messages = Vec::new();
    for account in accounts {
        let Some(quota) = read_quota(&account.dir) else {
            continue;
        };
        for (key, name, used, _) in due_alerts(&account.label, &quota, now, &announced) {
            messages.push(loc::t_fmt(
                "ClaudeQuotaAlertToast",
                &[
                    &account.label,
                    loc::t(name),
                    &loc::t_fmt("Percent", &[&format!("{}", used.round() as i64)]),
                ],
            ));
            announced.insert(key);
        }
    }
    if !messages.is_empty() {
        write_announced(&announced, now);
        let _ = opentaskbar_platform::toast::show_info_toast(&messages.join("\n"));
    }
}

// --- Starting a new 5-hour window -------------------------------------------------------

#[derive(Default)]
struct StarterState {
    running: HashSet<PathBuf>,
    retry_after: HashMap<PathBuf, i64>,
    warned: HashSet<PathBuf>,
}

static STARTER: Mutex<Option<StarterState>> = Mutex::new(None);
static LAST_TICK: Mutex<Option<Instant>> = Mutex::new(None);

fn with_starter<R>(f: impl FnOnce(&mut StarterState) -> R) -> R {
    let mut guard = STARTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(guard.get_or_insert_with(StarterState::default))
}

/// Runs one hidden "merhaba" request in `dir` and returns Claude Code's output.
fn run_window_request(dir: &Path) -> Result<String, String> {
    let program = telemetry::claude_cli_program();
    let mut command = std::process::Command::new(program);
    command
        .args([
            "-p",
            "merhaba",
            "--model",
            "haiku",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--tools",
            "",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--setting-sources",
            "",
        ])
        .env("CLAUDE_CONFIG_DIR", dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(work) = hesap_dir().filter(|work| work.is_dir()) {
        command.current_dir(work);
    }
    let mut child = command
        .spawn()
        .map_err(|_| loc::t("ClaudeStartNoCli").to_owned())?;
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(out) = stdout.as_mut() {
            let _ = out.read_to_string(&mut text);
        }
        text
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() >= START_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(loc::t("ClaudeStartTimeout").to_owned());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(500)),
            Err(_) => break,
        }
    }
    reader
        .join()
        .map_err(|_| loc::t("ClaudeStartNoAnswer").to_owned())
}

fn start_window(account: telemetry::ClaudeAccount) {
    let result = run_window_request(&account.dir).and_then(|output| {
        quota_from_stream(&output, now_secs())
            .ok_or_else(|| loc::t("ClaudeStartNoAnswer").to_owned())
    });
    let failure = match result {
        Ok(quota) => write_quota(&account.dir, &quota)
            .err()
            .map(|error| error.to_string()),
        Err(reason) => Some(reason),
    };
    let warn = with_starter(|state| {
        state.running.remove(&account.dir);
        if failure.is_none() {
            state.retry_after.remove(&account.dir);
            state.warned.remove(&account.dir);
            false
        } else {
            state
                .retry_after
                .insert(account.dir.clone(), now_secs() + START_RETRY_SECS);
            state.warned.insert(account.dir.clone())
        }
    });
    if let Some(reason) = failure {
        log::warn(format!(
            "Claude window start for {} failed: {reason}",
            account.label
        ));
        if warn {
            let _ = opentaskbar_platform::toast::show_info_toast(&loc::t_fmt(
                "ClaudeStartFailedToast",
                &[&account.label, &reason],
            ));
        }
    }
}

fn start_due_windows(accounts: &[telemetry::ClaudeAccount], now: i64) {
    for account in accounts {
        if !window_start_due(read_quota(&account.dir).as_ref(), now) {
            continue;
        }
        let claimed = with_starter(|state| {
            if state.running.contains(&account.dir)
                || state
                    .retry_after
                    .get(&account.dir)
                    .is_some_and(|&after| after > now)
            {
                return false;
            }
            state.running.insert(account.dir.clone())
        });
        if claimed {
            let account = account.clone();
            std::thread::spawn(move || start_window(account));
        }
    }
}

/// Periodic work of the Claude widget: quota alerts and starting ended 5-hour windows.
/// Called from the widget refresh; it acts at most every two minutes across all docks.
pub fn tick(settings: &DockSettings) {
    if !settings.is_widget_enabled("aiusage_claude") {
        return;
    }
    {
        let mut last = LAST_TICK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.is_some_and(|at| at.elapsed() < TICK_EVERY) {
            return;
        }
        *last = Some(Instant::now());
    }
    let alerts = quota_alert_enabled(settings);
    let auto_start = auto_start_enabled(settings);
    std::thread::spawn(move || {
        let accounts = telemetry::claude_accounts();
        let now = now_secs();
        if auto_start {
            start_due_windows(&accounts, now);
        }
        if alerts {
            check_alerts(&accounts, now);
        }
    });
}

/// Makes the next [`tick`] run at once (after the menu's "Refresh now").
pub fn tick_soon() {
    *LAST_TICK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

// --- Switching accounts -----------------------------------------------------------------

/// The account Claude Code signs in with: the one `CLAUDE_CONFIG_DIR` names.
#[must_use]
pub fn active_account_dir() -> Option<PathBuf> {
    telemetry::claude_config_dir_from_user_environment()
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_lowercase()
    };
    norm(a) == norm(b)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn set_config_dir(dir: &Path) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let value = wide(&dir.to_string_lossy());
    let (subkey, name) = (wide("Environment"), wide("CLAUDE_CONFIG_DIR"));
    // SAFETY: all strings are NUL-terminated; the data length covers `value` in bytes.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    };
    if status != 0 {
        return Err(loc::t("ClaudeSwitchEnvFailed").to_owned());
    }
    let area = wide("Environment");
    let mut result = 0usize;
    // SAFETY: `area` is NUL-terminated and outlives the call; `result` is a valid out pointer.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            area.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            3000,
            &raw mut result,
        );
    }
    Ok(())
}

fn desktop_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|local| {
            PathBuf::from(local)
                .join("Claude-Data")
                .join(DESKTOP_PACKAGE)
        })
        .filter(|dir| dir.is_dir())
}

fn desktop_active_file() -> Option<PathBuf> {
    hesap_dir().map(|dir| dir.join("masaustu-aktif.txt"))
}

/// Name of the account whose sign-in the desktop app holds now (`None` before the first
/// switch, when no account was recorded).
fn desktop_account() -> Option<String> {
    let text = std::fs::read_to_string(desktop_active_file()?).ok()?;
    let name = text.trim_start_matches('\u{feff}').trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Whether the image path belongs to the Claude desktop app or runs from its data folder.
#[must_use]
pub fn is_desktop_process(image: &str, data_dir: &str) -> bool {
    let image = image.to_lowercase();
    let data = format!("{}\\", data_dir.trim_end_matches('\\').to_lowercase());
    (image.contains("\\windowsapps\\claude_") && image.contains("pzs8sxrjxfjjc"))
        || image.starts_with(&data)
}

fn desktop_processes(data_dir: &Path) -> Vec<u32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    let mut pids = vec![0u32; 4096];
    let mut bytes = 0u32;
    // SAFETY: the buffer and its byte size are valid; `bytes` is a valid out pointer.
    if unsafe { EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &raw mut bytes) } == 0 {
        return Vec::new();
    }
    pids.truncate(bytes as usize / 4);
    let own = std::process::id();
    let data = data_dir.to_string_lossy();
    pids.into_iter()
        .filter(|&pid| pid != 0 && pid != own)
        .filter(|&pid| {
            // SAFETY: plain query access; the handle is closed below.
            let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            if handle.is_null() {
                return false;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            // SAFETY: `buf`/`len` describe a writable buffer; `handle` is open.
            let ok = unsafe {
                QueryFullProcessImageNameW(
                    handle,
                    PROCESS_NAME_WIN32,
                    buf.as_mut_ptr(),
                    &raw mut len,
                )
            } != 0;
            // SAFETY: `handle` came from `OpenProcess`.
            unsafe { CloseHandle(handle) };
            ok && is_desktop_process(&String::from_utf16_lossy(&buf[..len as usize]), &data)
        })
        .collect()
}

/// Whether the Claude desktop app (or anything started from its data folder) runs.
#[must_use]
pub fn desktop_running() -> bool {
    desktop_data_dir().is_some_and(|data| !desktop_processes(&data).is_empty())
}

fn stop_desktop(data_dir: &Path) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    for _ in 0..20 {
        let pids = desktop_processes(data_dir);
        if pids.is_empty() {
            return true;
        }
        for pid in pids {
            // SAFETY: terminate access only; the handle is closed right after.
            let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
            if !handle.is_null() {
                // SAFETY: `handle` is open with terminate access.
                unsafe {
                    TerminateProcess(handle, 1);
                    CloseHandle(handle);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    desktop_processes(data_dir).is_empty()
}

/// Copies with retries: a process that just ended may hold its file locks a little longer.
fn copy_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut last = Ok(0);
    for _ in 0..20 {
        last = std::fs::copy(from, to);
        if last.is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    last.map(|_| ())
}

/// Makes the login files of `to` match `from`. A file missing in `from` is removed from
/// `to`: a stale cookie journal must not be applied to the other account's cookies.
fn sync_login_files(from: &Path, to: &Path) -> std::io::Result<()> {
    for name in LOGIN_FILES {
        let (source, target) = (from.join(name), to.join(name));
        if source.is_file() {
            copy_file(&source, &target)?;
        } else if target.is_file() {
            std::fs::remove_file(&target)?;
        }
    }
    Ok(())
}

fn read_json(path: &Path) -> Option<serde_json::Map<String, Value>> {
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

fn write_json(path: &Path, map: serde_json::Map<String, Value>) -> std::io::Result<()> {
    let text = serde_json::to_string(&Value::Object(map)).map_err(std::io::Error::other)?;
    std::fs::write(path, text)
}

/// The sign-in fields of a desktop `config.json`.
#[must_use]
pub fn login_fields(config: &serde_json::Map<String, Value>) -> serde_json::Map<String, Value> {
    LOGIN_FIELDS
        .iter()
        .filter_map(|&field| config.get(field).map(|v| (field.to_owned(), v.clone())))
        .collect()
}

/// `config` with its sign-in fields replaced by `saved`'s (fields `saved` lacks are removed).
#[must_use]
pub fn apply_login_fields(
    mut config: serde_json::Map<String, Value>,
    saved: &serde_json::Map<String, Value>,
) -> serde_json::Map<String, Value> {
    for field in LOGIN_FIELDS {
        config.remove(field);
        if let Some(value) = saved.get(field) {
            config.insert(field.to_owned(), value.clone());
        }
    }
    config
}

fn login_dir(name: &str) -> Option<PathBuf> {
    hesap_dir().map(|dir| dir.join("giris").join(name))
}

fn save_login(data_dir: &Path, name: &str) -> std::io::Result<()> {
    let target = login_dir(name).ok_or_else(|| std::io::Error::other("no profile folder"))?;
    sync_login_files(data_dir, &target)?;
    let config = read_json(&data_dir.join("config.json")).unwrap_or_default();
    std::fs::create_dir_all(&target)?;
    write_json(&target.join("config-giris.json"), login_fields(&config))
}

fn restore_login(name: &str, data_dir: &Path) -> std::io::Result<()> {
    let source = login_dir(name).ok_or_else(|| std::io::Error::other("no profile folder"))?;
    sync_login_files(&source, data_dir)?;
    let saved = read_json(&source.join("config-giris.json")).unwrap_or_default();
    let config = read_json(&data_dir.join("config.json")).unwrap_or_default();
    write_json(
        &data_dir.join("config.json"),
        apply_login_fields(config, &saved),
    )
}

/// An account without a saved sign-in gets an empty one (the app opens on its sign-in
/// screen and the sign-in is saved at the next switch), or the folder an older layout
/// kept beside the data folder (`<data>.<Name>`).
fn ensure_login(name: &str, data_dir: &Path) -> std::io::Result<()> {
    let dir = login_dir(name).ok_or_else(|| std::io::Error::other("no profile folder"))?;
    if dir.join("config-giris.json").is_file() {
        return Ok(());
    }
    let mut legacy = data_dir.as_os_str().to_owned();
    legacy.push(format!(".{name}"));
    let legacy = PathBuf::from(legacy);
    if legacy.is_dir() {
        return save_login(&legacy, name);
    }
    std::fs::create_dir_all(&dir)?;
    write_json(&dir.join("config-giris.json"), serde_json::Map::new())
}

fn switch_desktop(target: &str, accounts: &[telemetry::ClaudeAccount]) -> Result<bool, String> {
    let Some(data_dir) = desktop_data_dir() else {
        return Ok(false);
    };
    // Before the first switch the desktop app holds the account Claude Code used.
    let current = desktop_account().or_else(|| {
        let active = active_account_dir()?;
        accounts
            .iter()
            .find(|account| same_dir(&account.dir, &active))
            .map(|account| account.label.clone())
    });
    if current.as_deref() == Some(target) {
        return Ok(false);
    }
    let was_running = !desktop_processes(&data_dir).is_empty();
    if !stop_desktop(&data_dir) {
        return Err(loc::t("ClaudeSwitchDesktopBusy").to_owned());
    }
    let swap = || -> std::io::Result<()> {
        ensure_login(target, &data_dir)?;
        if let Some(current) = current.as_deref() {
            save_login(&data_dir, current)?;
        }
        restore_login(target, &data_dir)
    };
    if let Err(error) = swap() {
        if let Some(current) = current.as_deref() {
            let _ = restore_login(current, &data_dir);
        }
        if was_running {
            opentaskbar_platform::pins::launch(DESKTOP_TARGET.to_owned());
        }
        return Err(error.to_string());
    }
    if let Some(file) = desktop_active_file() {
        let _ = std::fs::write(file, target);
    }
    if was_running {
        opentaskbar_platform::pins::launch(DESKTOP_TARGET.to_owned());
    }
    Ok(true)
}

/// What a switch would close: whether the Claude desktop app must restart for it.
#[must_use]
pub fn switch_restarts_desktop(target: &telemetry::ClaudeAccount) -> bool {
    desktop_account().as_deref() != Some(target.label.as_str()) && desktop_running()
}

/// Whether `target` is already the account of both Claude Code and the desktop app.
#[must_use]
pub fn already_active(target: &telemetry::ClaudeAccount) -> bool {
    let code = active_account_dir().is_some_and(|dir| same_dir(&dir, &target.dir));
    let desktop =
        desktop_data_dir().is_none() || desktop_account().as_deref() == Some(target.label.as_str());
    code && desktop
}

static SWITCHING: AtomicBool = AtomicBool::new(false);

/// Switches Claude Code and the desktop app to `target` on a worker thread, then calls
/// `done` there and shows a toast with the outcome.
pub fn switch_to(target: telemetry::ClaudeAccount, done: impl FnOnce() + Send + 'static) {
    if SWITCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        let accounts = telemetry::claude_accounts();
        let result =
            set_config_dir(&target.dir).and_then(|()| switch_desktop(&target.label, &accounts));
        SWITCHING.store(false, Ordering::Release);
        done();
        let message = match result {
            Ok(_) => loc::t_fmt("ClaudeSwitchDone", &[&target.label]),
            Err(reason) => {
                log::warn(format!("Claude account switch failed: {reason}"));
                loc::t_fmt("ClaudeSwitchFailed", &[&reason])
            }
        };
        let _ = opentaskbar_platform::toast::show_info_toast(&message);
    });
}

// --- Right-click menu of the Claude chip ------------------------------------------------

const MENU_ACCOUNT_BASE: u32 = opentaskbar_ui::context_menu::MENU_WIDGET_EXTRA_BASE;
const MENU_ACCOUNT_MAX: u32 = MENU_ACCOUNT_BASE + 39;
const MENU_REFRESH: u32 = MENU_ACCOUNT_BASE + 40;
const MENU_AUTO_START: u32 = MENU_ACCOUNT_BASE + 41;
const MENU_QUOTA_ALERT: u32 = MENU_ACCOUNT_BASE + 42;
const MENU_INFO: u32 = MENU_ACCOUNT_BASE + 43;

/// What the user picked from the Claude part of the chip menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuChoice {
    Switch(telemetry::ClaudeAccount),
    Refresh,
    ToggleAutoStart,
    ToggleQuotaAlert,
    None,
}

/// The Claude entries of the chip menu and the accounts they list.
pub struct AccountMenu {
    pub entries: Vec<opentaskbar_ui::menu::MenuEntry>,
    accounts: Vec<telemetry::ClaudeAccount>,
}

/// Builds the Claude entries: one row per signed-in account (the active one checked, its
/// quota on the right), the quota details, "Refresh now" and the two options.
#[must_use]
pub fn account_menu(settings: &DockSettings) -> AccountMenu {
    use opentaskbar_ui::menu::{MenuEntry, MenuIcon};
    let accounts: Vec<_> = telemetry::claude_accounts()
        .into_iter()
        .take((MENU_ACCOUNT_MAX - MENU_ACCOUNT_BASE + 1) as usize)
        .collect();
    let mut entries = Vec::new();
    if accounts.is_empty() {
        return AccountMenu { entries, accounts };
    }
    let now = now_secs();
    let active = active_account_dir();
    let mut details = Vec::new();
    for (index, account) in accounts.iter().enumerate() {
        let quota = read_quota(&account.dir);
        let is_active = active
            .as_deref()
            .is_some_and(|dir| same_dir(dir, &account.dir));
        entries.push(
            MenuEntry::with_shortcut(
                MENU_ACCOUNT_BASE + index as u32,
                MenuIcon::None,
                account.label.clone(),
                quota_summary(quota.as_ref(), now),
            )
            .flush()
            .checked(is_active),
        );
        if index > 0 {
            details.push(MenuEntry::Separator);
        }
        for line in quota_details(quota.as_ref(), now) {
            details.push(
                MenuEntry::item(
                    MENU_INFO,
                    MenuIcon::None,
                    format!("{} · {line}", account.label),
                )
                .flush(),
            );
        }
    }
    entries.push(MenuEntry::submenu(
        MenuIcon::Activity,
        loc::t("ClaudeQuotaDetails"),
        details,
    ));
    entries.push(MenuEntry::item(
        MENU_REFRESH,
        MenuIcon::Refresh,
        loc::t("ClaudeRefreshNow"),
    ));
    entries.push(
        MenuEntry::item(
            MENU_AUTO_START,
            MenuIcon::Play,
            loc::t("ClaudeAutoStartWindow"),
        )
        .checked(auto_start_enabled(settings)),
    );
    entries.push(
        MenuEntry::item(MENU_QUOTA_ALERT, MenuIcon::Bell, loc::t("ClaudeQuotaAlert"))
            .checked(quota_alert_enabled(settings)),
    );
    AccountMenu { entries, accounts }
}

impl AccountMenu {
    /// The choice behind menu id `id`.
    #[must_use]
    pub fn choice(&self, id: u32) -> MenuChoice {
        match id {
            MENU_ACCOUNT_BASE..=MENU_ACCOUNT_MAX => self
                .accounts
                .get((id - MENU_ACCOUNT_BASE) as usize)
                .cloned()
                .map_or(MenuChoice::None, MenuChoice::Switch),
            MENU_REFRESH => MenuChoice::Refresh,
            MENU_AUTO_START => MenuChoice::ToggleAutoStart,
            MENU_QUOTA_ALERT => MenuChoice::ToggleQuotaAlert,
            _ => MenuChoice::None,
        }
    }
}

/// Asks before a switch that closes the Claude desktop app (its open chats and Claude Code
/// sessions stop). Returns whether to go on.
#[must_use]
pub fn confirm_switch(hwnd: usize, target: &telemetry::ClaudeAccount) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO, MessageBoxW,
    };
    let text = wide(&loc::t_fmt("ClaudeSwitchConfirm", &[&target.label]));
    let title = wide("Claude");
    // SAFETY: both strings are NUL-terminated and outlive the modal call.
    let answer = unsafe {
        MessageBoxW(
            hwnd as _,
            text.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND,
        )
    };
    answer == IDYES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_status_line_quota_file() {
        let quota = parse_quota(
            "\u{feff}{\"guncelleme\": 1797172356, \"five_hour\": {\"used_percentage\": 1, \
             \"resets_at\": 1797190200}, \"seven_day\": {\"used_percentage\": 43.5, \
             \"resets_at\": 1797555600}}",
        )
        .expect("quota");
        assert_eq!(quota.updated, 1_797_172_356);
        assert_eq!(
            quota.five_hour,
            Some(QuotaWindow {
                used: 1.0,
                resets_at: 1_797_190_200
            })
        );
        assert_eq!(quota.seven_day.map(|w| w.used), Some(43.5));
        let round = parse_quota(&quota_json(&quota)).expect("round trip");
        assert_eq!(round, quota);
    }

    #[test]
    fn reads_the_last_rate_limit_event() {
        let output = concat!(
            "{\"type\":\"system\"}\n",
            "{\"type\":\"rate_limit_event\",\"rate_limit_info\":{\"unifiedWindows\":",
            "{\"five_hour\":{\"utilization\":0.1,\"resetsAt\":100}}}}\n",
            "{\"type\":\"rate_limit_event\",\"rate_limit_info\":{\"unifiedWindows\":",
            "{\"five_hour\":{\"utilization\":0.02,\"resetsAt\":200},",
            "\"seven_day\":{\"utilization\":0.5,\"resetsAt\":900}}}}\n",
            "{\"type\":\"result\"}\n"
        );
        let quota = quota_from_stream(output, 50).expect("quota");
        assert_eq!(quota.updated, 50);
        assert_eq!(quota.five_hour.map(|w| w.resets_at), Some(200));
        assert!((quota.five_hour.map_or(0.0, |w| w.used) - 2.0).abs() < 1e-9);
        assert_eq!(quota.seven_day.map(|w| w.used), Some(50.0));
        assert!(quota_from_stream("{\"type\":\"result\"}", 50).is_none());
    }

    #[test]
    fn a_new_window_starts_only_when_the_last_ended_and_the_week_has_room() {
        let window = |used, resets_at| Some(QuotaWindow { used, resets_at });
        let quota = |five, week| Quota {
            updated: 0,
            five_hour: five,
            seven_day: week,
        };
        assert!(window_start_due(None, 100));
        assert!(!window_start_due(Some(&quota(window(5.0, 200), None)), 100));
        assert!(window_start_due(Some(&quota(window(5.0, 50), None)), 100));
        assert!(!window_start_due(
            Some(&quota(window(5.0, 50), window(100.0, 500))),
            100
        ));
        assert!(window_start_due(
            Some(&quota(window(5.0, 50), window(100.0, 90))),
            100
        ));
    }

    #[test]
    fn alerts_fire_once_per_window_over_the_level() {
        let quota = Quota {
            updated: 0,
            five_hour: Some(QuotaWindow {
                used: 91.0,
                resets_at: 500,
            }),
            seven_day: Some(QuotaWindow {
                used: 96.0,
                resets_at: 50,
            }),
        };
        let mut announced = HashSet::new();
        let due = due_alerts("Ana", &quota, 100, &announced);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].0, "Ana|five_hour|500");
        announced.insert(due[0].0.clone());
        assert_eq!(
            due_alerts("Ana", &quota, 100, &announced),
            [] as [(std::string::String, &str, f64, i64); 0]
        );
    }

    #[test]
    fn login_fields_move_without_touching_the_rest_of_the_config() {
        let config: serde_json::Map<String, Value> = serde_json::from_str(
            r#"{"theme":"dark","oauth:tokenCacheV2":"a","lastKnownAccountUuid":"u1","nonHardwareKey":"k"}"#,
        )
        .expect("config");
        let saved = login_fields(&config);
        assert_eq!(saved.len(), 3);
        assert!(!saved.contains_key("theme"));
        let other: serde_json::Map<String, Value> =
            serde_json::from_str(r#"{"lastKnownAccountUuid":"u2"}"#).expect("saved");
        let applied = apply_login_fields(config, &other);
        assert_eq!(applied.get("theme"), Some(&Value::from("dark")));
        assert_eq!(
            applied.get("lastKnownAccountUuid"),
            Some(&Value::from("u2"))
        );
        assert!(!applied.contains_key("oauth:tokenCacheV2"));
        assert!(!applied.contains_key("nonHardwareKey"));
    }

    #[test]
    fn desktop_processes_are_the_store_app_and_its_data_folder() {
        let data = r"C:\Users\u\AppData\Local\Claude-Data\claude_pzs8sxrjxfjjc";
        assert!(is_desktop_process(
            r"C:\Program Files\WindowsApps\Claude_1.2.3.0_x64__pzs8sxrjxfjjc\app\claude.exe",
            data
        ));
        assert!(is_desktop_process(
            r"C:\Users\u\AppData\Local\Claude-Data\claude_pzs8sxrjxfjjc\bin\claude.exe",
            data
        ));
        assert!(!is_desktop_process(
            r"C:\Users\u\.local\bin\claude.exe",
            data
        ));
        assert!(!is_desktop_process(
            r"C:\Users\u\AppData\Local\Claude-Data\claude_pzs8sxrjxfjjc.Yedek\x.exe",
            data
        ));
    }
}
