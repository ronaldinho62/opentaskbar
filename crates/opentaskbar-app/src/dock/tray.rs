//! Native Background Apps (System Tray) enumeration and shared `DockFlyout` integration.
//!
//! Compact icon-bearing rows, scrollable overflow, toggle-close on the tray button,
//! and right-click context menu to Open, Close Window, or End Process.
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::ref_as_ptr)]
// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::borrow_as_ptr, clippy::undocumented_unsafe_blocks)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or)]

use opentaskbar_core::i18n as loc;
use opentaskbar_core::settings::DockSettings;

use std::collections::HashMap;
use std::path::Path;

use opentaskbar_shell::tracker::{self, RunningWindow};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, POINT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
    TerminateProcess,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowExW, GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, MB_ICONWARNING, MB_OK, MessageBoxW,
    PostMessageW, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow, WM_APP, WM_CLOSE, WM_USER,
    WS_EX_TOOLWINDOW,
};

use crate::platform::tray_host::{self, TrayIconInfo};
use crate::platform::{icon_cache, pins};
use crate::ui::flyout::{self, FlyoutAction, FlyoutBlock, FlyoutIcon, FlyoutOptions, FlyoutSpec};
use crate::ui::menu::{self, BorderStyle, MenuEntry, MenuIcon};

/// Remapped ids for the target app's own menu so its command ids (often `1`,
/// `2`, ...) cannot collide with tray row ids or the footer ButtonBar ids.
const NATIVE_MENU_COMMAND_BASE: u32 = 5000;

/// First id reserved for background-app flyout rows (`ButtonBar` uses `1`/`2`).
const APP_ROW_ID_BASE: u32 = 100;
/// Ids allocated per `FlyoutBlock::AppRow`: `open | pin | stop | close`.
const APP_ROW_ID_STRIDE: u32 = 4;
/// Offset of the open action within a row's id group.
const APP_ROW_OPEN_OFFSET: u32 = 0;
/// Offset of the pin action within a row's id group.
const APP_ROW_PIN_OFFSET: u32 = 1;
/// Offset of the stop (force-terminate) action within a row's id group.
const APP_ROW_STOP_OFFSET: u32 = 2;
/// Offset of the graceful-close action within a row's id group.
const APP_ROW_CLOSE_OFFSET: u32 = 3;

/// Pure id → `(row index, action offset)` decode for background-app rows.
/// `None` for ids outside the row id space (footer buttons, native menu ids).
#[must_use]
fn decode_app_row_id(id: u32) -> Option<(usize, u32)> {
    let offset = id.checked_sub(APP_ROW_ID_BASE)?;
    Some((
        (offset / APP_ROW_ID_STRIDE) as usize,
        offset % APP_ROW_ID_STRIDE,
    ))
}

/// Ids allocated for one row, starting at `id`. Kept pure so the stride contract
/// is unit-testable without a Win32 flyout.
#[must_use]
fn app_row_ids(id: u32) -> (u32, u32, u32, u32) {
    (
        id + APP_ROW_OPEN_OFFSET,
        id + APP_ROW_PIN_OFFSET,
        id + APP_ROW_STOP_OFFSET,
        id + APP_ROW_CLOSE_OFFSET,
    )
}

/// Pure id remapping for the target's native menu. Kept separate from Win32 so
/// the no-collision contract can be unit tested.
fn remap_native_menu_entries(entries: Vec<MenuEntry>) -> (Vec<(u32, u32)>, Vec<MenuEntry>) {
    let mut commands = Vec::new();
    let mut next = 0u32;
    let items = remap_entries_inner(entries, &mut commands, &mut next);
    (commands, items)
}

fn remap_entries_inner(
    entries: Vec<MenuEntry>,
    commands: &mut Vec<(u32, u32)>,
    next: &mut u32,
) -> Vec<MenuEntry> {
    let mut items = Vec::new();
    for entry in entries {
        let offset = *next;
        *next += 1;
        let remapped = NATIVE_MENU_COMMAND_BASE + offset;
        match entry {
            MenuEntry::Item {
                id,
                icon,
                image,
                label,
                shortcut,
                destructive,
            } => {
                commands.push((remapped, id));
                items.push(MenuEntry::Item {
                    id: remapped,
                    icon,
                    image,
                    label,
                    shortcut,
                    destructive,
                });
            }
            MenuEntry::Submenu {
                icon,
                label,
                items: children,
            } => items.push(MenuEntry::Submenu {
                icon,
                label,
                items: remap_entries_inner(children, commands, next),
            }),
            MenuEntry::Separator => items.push(MenuEntry::Separator),
        }
    }
    items
}

#[derive(Clone, Debug)]
pub struct BackgroundApp {
    pub name: String,
    pub exe_path: String,
    /// Actionable top-level window; `0` when the tray owner has no eligible window.
    pub hwnd: usize,
    /// Owning process; `0` when no live process could be matched.
    pub pid: u32,
    /// Canonical registry pin key, when this row came from `NotifyIconSettings`.
    pub key: Option<String>,
}

fn process_image_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        (ok != 0 && len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

#[link(name = "version")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeW(path: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(
        path: *const u16,
        handle: u32,
        size: u32,
        data: *mut std::ffi::c_void,
    ) -> i32;
    fn VerQueryValueW(
        data: *const std::ffi::c_void,
        key: *const u16,
        value: *mut *mut std::ffi::c_void,
        len: *mut u32,
    ) -> i32;
}

/// Reads the PE `VERSIONINFO` `FileDescription` (then `ProductName`) for an
/// executable, trying its own translation table before the en-US fallbacks.
fn version_name(path: &str) -> Option<String> {
    let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `path` is a NUL-terminated UTF-16 buffer that outlives the call.
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return None;
    }
    // `u32` storage keeps the version block 4-byte aligned for `VerQueryValueW`.
    let mut data = vec![0u32; (size as usize).div_ceil(4)];
    // SAFETY: `data` holds at least `size` bytes.
    if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let query = |key: &str| {
        let key: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
        let mut value = std::ptr::null_mut();
        let mut len = 0;
        // SAFETY: `data` is a valid version block; the returned pointer points into it.
        let ok =
            unsafe { VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut value, &mut len) };
        (ok != 0 && !value.is_null()).then_some((value.cast::<u16>(), len as usize))
    };
    let mut translations = Vec::new();
    if let Some((ptr, bytes)) = query(r"\VarFileInfo\Translation") {
        // SAFETY: the translation value is `bytes` long and lives inside `data`.
        for pair in unsafe { std::slice::from_raw_parts(ptr, bytes / 2) }
            .as_chunks::<2>()
            .0
        {
            translations.push((pair[0], pair[1]));
        }
    }
    translations.extend([(0x0409, 0x04b0), (0x0409, 0x04e4)]);
    select_version_name(|field| {
        translations.iter().find_map(|(lang, page)| {
            let key = format!(r"\StringFileInfo\{lang:04X}{page:04X}\{field}");
            let (ptr, len) = query(&key)?;
            // SAFETY: string values are `len` UTF-16 units inside `data`.
            let units = unsafe { std::slice::from_raw_parts(ptr, len) };
            let name = String::from_utf16_lossy(units)
                .trim_end_matches('\0')
                .trim()
                .to_owned();
            (!name.is_empty()).then_some(name)
        })
    })
}

/// `FileDescription` wins over `ProductName`; blank values are skipped.
fn select_version_name(mut lookup: impl FnMut(&str) -> Option<String>) -> Option<String> {
    ["FileDescription", "ProductName"]
        .into_iter()
        .find_map(|key| lookup(key).filter(|s| !s.trim().is_empty()))
}

/// Friendly app name for tray rows and pinned tray icons: the executable's PE
/// `FileDescription` / `ProductName`, cached per path, falling back to the
/// capitalized file stem.
pub(super) fn friendly_name(exe_path: &str) -> String {
    use std::sync::{Mutex, OnceLock, PoisonError};
    static NAMES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let names = NAMES.get_or_init(Default::default);
    let key = exe_path.to_lowercase();
    if let Some(name) = names
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
    {
        return name.clone();
    }
    // Resolve outside the lock: version-info reads touch the disk.
    let name = version_name(exe_path).unwrap_or_else(|| stem_name(exe_path));
    names
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key, name.clone());
    name
}

fn stem_name(exe_path: &str) -> String {
    let fallback = loc::t("TrayAppNameFallback");
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::to_owned)
        .unwrap_or_else(|| fallback.clone());
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => fallback,
    }
}

/// True for tool/helper windows and cloaked (hidden virtual-desktop) windows.
/// These are *never* background app rows: they are the invisible helper HWNDs
/// that the old enumeration mistook for tray icons.
fn is_utility_window(hwnd: HWND) -> bool {
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return true;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize;
        if style & (WS_EX_TOOLWINDOW as usize) != 0 {
            return true;
        }
        let mut cloaked = 0u32;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        );
        hr != 0 || cloaked != 0
    }
}

fn exe_lower(path: &str) -> String {
    path.trim().to_lowercase()
}

fn file_lower(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_lowercase()
}

/// Pure: pick a window owned by `pid` from a snapshot. Hidden windows are
/// accepted here — tray-only apps frequently expose their menu-bearing HWND
/// without a visible top-level window.
fn hwnd_for_pid(windows: &[RunningWindow], pid: u32) -> usize {
    if pid == 0 {
        return 0;
    }
    windows
        .iter()
        .find(|win| win.pid == pid && win.hwnd != 0)
        .map_or(0, |win| win.hwnd)
}

#[repr(C)]
struct ProcessEntry32W {
    size: u32,
    usage: u32,
    process_id: u32,
    default_heap_id: usize,
    module_id: u32,
    threads: u32,
    parent_process_id: u32,
    base_priority: i32,
    flags: u32,
    exe_file: [u16; 260],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> HWND;
    fn Process32FirstW(snapshot: HWND, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: HWND, entry: *mut ProcessEntry32W) -> i32;
}

/// Process snapshot built once per enumeration (`CreateToolhelp32Snapshot`),
/// replacing per-icon snapshot churn in `enumerate_background_apps`.
struct RunningProcessMap {
    /// Lowercased executable filename (`"discord.exe"`) -> live PIDs.
    by_file: HashMap<String, Vec<u32>>,
    /// Lazily resolved `pid -> Option<full_image_path_lower>` cache so `OpenProcess`
    /// only runs for processes matching a tray candidate filename.
    full_paths: HashMap<u32, Option<String>>,
}

impl RunningProcessMap {
    fn capture() -> Self {
        let mut by_file: HashMap<String, Vec<u32>> = HashMap::new();
        // SAFETY: TH32CS_SNAPPROCESS takes no process id and returns a snapshot handle.
        let snapshot = unsafe { CreateToolhelp32Snapshot(0x0000_0002, 0) };
        if snapshot != (-1isize) as HWND && !snapshot.is_null() {
            let mut entry: ProcessEntry32W = unsafe { std::mem::zeroed() };
            entry.size = size_of::<ProcessEntry32W>() as u32;
            // SAFETY: `entry` is initialized with its required size; snapshot outlives the loop.
            unsafe {
                if Process32FirstW(snapshot, &mut entry) != 0 {
                    loop {
                        let end = entry
                            .exe_file
                            .iter()
                            .position(|&unit| unit == 0)
                            .unwrap_or(entry.exe_file.len());
                        let name = file_lower(&String::from_utf16_lossy(&entry.exe_file[..end]));
                        if !name.is_empty() && entry.process_id != 0 {
                            by_file.entry(name).or_default().push(entry.process_id);
                        }
                        if Process32NextW(snapshot, &mut entry) == 0 {
                            break;
                        }
                    }
                }
                CloseHandle(snapshot);
            }
        }
        Self {
            by_file,
            full_paths: HashMap::new(),
        }
    }

    fn full_path_lower(&mut self, pid: u32) -> Option<&str> {
        self.full_paths
            .entry(pid)
            .or_insert_with(|| process_image_path(pid).map(|p| exe_lower(&p)))
            .as_deref()
    }

    /// Resolves a live PID for `exe_path`. Returns `(pid, exact_path_match)`.
    /// When all live PIDs for that filename report a *different* full executable path
    /// (for example a stale uninstalled `Discord\app-1.0.9100\Discord.exe` registry row
    /// while `app-1.0.9200\Discord.exe` is running), returns `(0, false)` so the stale
    /// ghost row is filtered out instead of stealing the live process's PID.
    fn resolve_live_pid(&mut self, exe_path: &str) -> (u32, bool) {
        let wanted_file = file_lower(exe_path);
        if wanted_file.is_empty() {
            return (0, false);
        }
        let Some(pids) = self.by_file.get(&wanted_file).cloned() else {
            return (0, false);
        };
        let wanted_full = exe_lower(exe_path);
        let mut fallback_unknown_path_pid = 0u32;
        for pid in pids {
            match self.full_path_lower(pid) {
                Some(live_full) if live_full == wanted_full => return (pid, true),
                Some(_) => {}
                None if fallback_unknown_path_pid == 0 => fallback_unknown_path_pid = pid,
                None => {}
            }
        }
        if fallback_unknown_path_pid != 0
            && (Path::new(exe_path).exists() || wanted_full.contains(r"\windowsapps\"))
        {
            (fallback_unknown_path_pid, false)
        } else {
            (0, false)
        }
    }
}

/// Pure: fill an actionable `hwnd` for rows that still lack one, using only
/// the window snapshot. `preferred` is the result of `find_app_window(pid)`.
/// Rows whose process is unknown are left untouched.
fn apply_hwnd_fallback(apps: &mut [BackgroundApp], windows: &[RunningWindow], preferred: &[usize]) {
    for (app, preferred_hwnd) in apps.iter_mut().zip(preferred.iter().copied()) {
        if app.hwnd != 0 || app.pid == 0 {
            continue;
        }
        let hwnd = if preferred_hwnd != 0 {
            preferred_hwnd
        } else {
            hwnd_for_pid(windows, app.pid)
        };
        app.hwnd = hwnd;
    }
}

/// Attaches live PIDs from a single process snapshot and resolves actionable HWNDs
/// without creating per-item Toolhelp32 snapshots.
fn attach_hwnd_fallbacks_with_snapshot(
    apps: &mut [BackgroundApp],
    windows: &[RunningWindow],
    processes: &mut RunningProcessMap,
) {
    let mut preferred = Vec::with_capacity(apps.len());
    for app in apps.iter_mut() {
        if app.pid == 0 {
            let (pid, _) = processes.resolve_live_pid(&app.exe_path);
            app.pid = pid;
        }
        if app.hwnd != 0 {
            preferred.push(0);
            continue;
        }
        preferred.push(if app.pid == 0 {
            0
        } else {
            tracker::find_app_window(app.pid).unwrap_or(0)
        });
    }
    apply_hwnd_fallback(apps, windows, &preferred);
}

/// Pure: removes stale non-running rows (`pid == 0`) and deduplicates identical
/// executables and aliases for the same process, keeping the best live entry
/// (preferring an entry with a live `hwnd` and an existing executable path).
fn filter_and_deduplicate_live_apps(
    apps: Vec<BackgroundApp>,
    path_exists: impl Fn(&str) -> bool,
) -> Vec<BackgroundApp> {
    let mut out: Vec<BackgroundApp> = Vec::with_capacity(apps.len());
    let mut by_exe: HashMap<String, usize> = HashMap::new();
    let mut by_process: HashMap<(u32, String, String), usize> = HashMap::new();

    let score = |app: &BackgroundApp| -> (u8, u8, u8) {
        (
            u8::from(path_exists(&app.exe_path)),
            u8::from(app.hwnd != 0),
            u8::from(app.key.is_some()),
        )
    };

    for app in apps {
        if app.pid == 0 {
            continue;
        }
        let exe_key = exe_lower(&app.exe_path);
        let process_key = (
            app.pid,
            file_lower(&app.exe_path),
            app.name.trim().to_lowercase(),
        );
        let existing_idx = by_exe
            .get(&exe_key)
            .copied()
            .or_else(|| by_process.get(&process_key).copied());
        if let Some(idx) = existing_idx {
            if score(&app) > score(&out[idx]) {
                out[idx] = app;
            }
        } else {
            let idx = out.len();
            by_exe.insert(exe_key, idx);
            by_process.insert(process_key, idx);
            out.push(app);
        }
    }
    out.sort_by_key(|app| app.name.to_lowercase());
    out
}

/// Returns `true` when the user opted into OpenTaskBar's custom tray context menu
/// (`extra["TrayUseCustomMenu"] == true`). Defaults to `false`: right-clicking a
/// background-app row shows only the target's own `GetMenu` / `GetSystemMenu`
/// menu and opens nothing when the app has no such menu.
#[must_use]
pub(crate) fn tray_use_custom_menu(settings: &DockSettings) -> bool {
    extra_flag(settings, "TrayUseCustomMenu")
}

/// Returns `true` when pinned background apps live only at the top of the
/// tray flyout (`extra["TrayPinsInFlyoutOnly"] == true`) instead of as icons
/// beside the tray button. Defaults to `false`.
#[must_use]
pub(crate) fn tray_pins_in_flyout_only(settings: &DockSettings) -> bool {
    extra_flag(settings, "TrayPinsInFlyoutOnly")
}

/// Boolean `extra` setting, accepting the legacy `"true"` string form.
fn extra_flag(settings: &DockSettings, key: &str) -> bool {
    settings
        .extra
        .get(key)
        .and_then(|v| {
            v.as_bool()
                .or_else(|| v.as_str().map(|s| s.eq_ignore_ascii_case("true")))
        })
        .unwrap_or(false)
}

/// Which menu a right-clicked background-app row opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AppRowMenu {
    /// The target's own `GetMenu` / `GetSystemMenu` entries.
    Native,
    /// OpenTaskBar's menu (explicit `TrayUseCustomMenu` opt-in only).
    Custom,
    /// The target exposes no Win32 menu: open nothing instead of our own menu.
    None,
}

/// Pure policy for the row context menu. Background apps that draw their own
/// tray popup expose no `GetMenu` commands, so waiting for native entries and
/// silently falling back to our menu is what users see as "our menu shows up".
#[must_use]
fn app_row_menu(settings: &DockSettings, has_native_menu: bool) -> AppRowMenu {
    if tray_use_custom_menu(settings) {
        AppRowMenu::Custom
    } else if has_native_menu {
        AppRowMenu::Native
    } else {
        AppRowMenu::None
    }
}

/// Pure selection of Windows-promoted tray executables not already pinned.
#[must_use]
fn collect_promoted_pins(
    existing_pins: &[String],
    candidates: &[TrayIconInfo],
    mut is_live: impl FnMut(&str) -> bool,
) -> Vec<String> {
    let pinned_paths: Vec<&str> = existing_pins
        .iter()
        .filter_map(|pin| {
            candidates
                .iter()
                .find(|icon| tray_host::matches_pin(icon, pin))
                .map(|icon| icon.executable_path.as_str())
        })
        .collect();
    let mut added: Vec<String> = Vec::new();
    for icon in candidates {
        let trimmed = icon.executable_path.trim();
        if !icon.is_promoted || trimmed.is_empty() {
            continue;
        }
        let already_pinned = existing_pins
            .iter()
            .chain(added.iter())
            .any(|pin| tray_host::pin_key_matches_path(pin, trimmed))
            || pinned_paths
                .iter()
                .any(|path| path.eq_ignore_ascii_case(trimmed));
        if !already_pinned && is_live(trimmed) {
            added.push(trimmed.to_owned());
        }
    }
    added
}

/// Repeats the original promotion import once now that known folder paths resolve.
pub(crate) fn import_promoted_tray_icons(settings: &mut DockSettings) -> bool {
    let mut processes = None;
    apply_promoted_tray_import(settings, tray_host::enumerate_tray_icons, |path| {
        processes
            .get_or_insert_with(RunningProcessMap::capture)
            .resolve_live_pid(path)
            .0
            != 0
    })
}

fn apply_promoted_tray_import(
    settings: &mut DockSettings,
    registry_snapshot: impl FnOnce() -> Vec<TrayIconInfo>,
    is_live: impl FnMut(&str) -> bool,
) -> bool {
    let already_imported = settings
        .extra
        .get("TrayPromotedImportedV2")
        .and_then(|v| {
            v.as_bool()
                .or_else(|| v.as_str().map(|s| s.eq_ignore_ascii_case("true")))
        })
        .unwrap_or(false);
    if already_imported {
        return false;
    }
    let new_pins = collect_promoted_pins(
        &settings.user_pinned_background_apps,
        &registry_snapshot(),
        is_live,
    );
    settings.user_pinned_background_apps.extend(new_pins);
    for flag in ["TrayPromotedImported", "TrayPromotedImportedV2"] {
        settings
            .extra
            .insert(flag.to_owned(), serde_json::Value::Bool(true));
    }
    true
}

/// Pure merge of the registry tray-icon snapshot with live top-level windows.
///
/// The registry is the primary source: icons are listed even when their process
/// has no eligible window (so they remain pinnable). Live windows only supply a
/// valid `hwnd`/`pid` for Open / Close actions; a visible window no longer
/// suppresses the icon. Window-derived rows are a fallback for the rare
/// registry-unavailable case, and skip known helper executables.
pub(crate) fn merge_background_apps(
    registry: Vec<TrayIconInfo>,
    windows: Vec<RunningWindow>,
) -> Vec<BackgroundApp> {
    let mut by_path: HashMap<String, &RunningWindow> = HashMap::new();
    for win in &windows {
        let path = win.exe_path.trim();
        if path.is_empty() || tray_host::is_helper_executable(path) {
            continue;
        }
        by_path.entry(exe_lower(path)).or_insert(win);
    }

    let mut apps = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for icon in registry {
        let path = icon.executable_path.trim();
        if path.is_empty() {
            continue;
        }
        let lower = exe_lower(path);
        let win = by_path.get(&lower).copied();
        let (hwnd, pid) = win.map_or((0, 0), |win| (win.hwnd, win.pid));
        let row = BackgroundApp {
            name: if icon.name.trim().is_empty() {
                friendly_name(path)
            } else {
                icon.name
            },
            exe_path: path.to_owned(),
            hwnd,
            pid,
            key: Some(icon.key),
        };
        seen.insert(lower.clone(), apps.len());
        apps.push(row);
    }

    if apps.is_empty() {
        // Registry snapshot unavailable/blocked: derive from real (already
        // utility/cloak filtered) application windows only.
        for win in windows {
            let path = win.exe_path.trim();
            if path.is_empty() || tray_host::is_helper_executable(path) {
                continue;
            }
            let lower = exe_lower(path);
            if seen.contains_key(&lower) {
                continue;
            }
            seen.insert(lower, apps.len());
            apps.push(BackgroundApp {
                name: if win.title.trim().is_empty() {
                    friendly_name(path)
                } else {
                    win.title.clone()
                },
                exe_path: path.to_owned(),
                hwnd: win.hwnd,
                pid: win.pid,
                key: None,
            });
        }
    }
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps
}

/// Enumerates live background apps from the `NotifyIconSettings` snapshot,
/// merged with running windows and a single `CreateToolhelp32Snapshot` process map.
/// Historical non-running ghost entries (`pid == 0`) are filtered out and duplicate
/// entries (same executable or same process and display name) are collapsed.
pub fn enumerate_background_apps() -> Vec<BackgroundApp> {
    let windows: Vec<RunningWindow> = tracker::enumerate_windows();
    // Only eligible windows may become app rows, but the unfiltered snapshot is
    // kept for HWND fallback: a tray-only app's menu may live on a hidden HWND.
    let app_windows: Vec<RunningWindow> = windows
        .iter()
        .filter(|win| !is_utility_window(win.hwnd as HWND))
        .cloned()
        .collect();
    let mut processes = RunningProcessMap::capture();
    let mut apps = merge_background_apps(tray_host::enumerate_tray_icons(), app_windows);
    attach_hwnd_fallbacks_with_snapshot(&mut apps, &windows, &mut processes);
    filter_and_deduplicate_live_apps(apps, |path| Path::new(path).exists())
}

/// Title Qt (5 and 6) gives the hidden top-level window that receives its tray
/// icon callbacks (`qwindowssystemtrayicon.cpp`).
const QT_TRAY_WINDOW_TITLE: &str = "QTrayIconMessageWindow";
/// Qt's `MYWM_NOTIFYICON` tray callback message.
const QT_TRAY_CALLBACK_MESSAGE: u32 = WM_APP + 101;
/// `NIN_SELECT`: a primary click on a `NOTIFYICON_VERSION_4` tray icon.
const NIN_SELECT: u32 = WM_USER;

/// Restores a tray-only Qt app (OBS Studio, qBittorrent, ...) the way a click
/// on its real tray icon would. Qt does not notice a hidden main window being
/// shown with `ShowWindow` and leaves it unpainted (a blank white frame), so
/// the app has to un-hide itself through its own tray handler.
fn activate_qt_tray_icon(pid: u32) -> bool {
    let title: Vec<u16> = QT_TRAY_WINDOW_TITLE.encode_utf16().chain(Some(0)).collect();
    let mut after: HWND = std::ptr::null_mut();
    loop {
        // SAFETY: `title` is NUL-terminated; a null parent searches top-level windows.
        after = unsafe {
            FindWindowExW(
                std::ptr::null_mut(),
                after,
                std::ptr::null(),
                title.as_ptr(),
            )
        };
        if after.is_null() {
            return false;
        }
        let mut owner_pid = 0;
        // SAFETY: `after` was just returned by `FindWindowExW`.
        unsafe { GetWindowThreadProcessId(after, &mut owner_pid) };
        if owner_pid != pid {
            continue;
        }
        // SAFETY: plain message post to a window of the verified process; the
        // foreground grant lets the app raise the window it is about to show.
        // Icon id 0 (high word) is the id Qt registers its icons with.
        return unsafe {
            AllowSetForegroundWindow(pid);
            PostMessageW(after, QT_TRAY_CALLBACK_MESSAGE, 0, NIN_SELECT as isize) != 0
        };
    }
}

fn activate_or_relaunch(app: &BackgroundApp) {
    let same_process =
        process_image_path(app.pid).is_some_and(|path| path.eq_ignore_ascii_case(&app.exe_path));
    let mut identity_window = None;
    if same_process {
        let window = tracker::find_app_window(app.pid);
        // SAFETY: read-only visibility query on a window of the matched process.
        let has_visible_window = window.is_some_and(|w| unsafe { IsWindowVisible(w as HWND) } != 0);
        if !has_visible_window && activate_qt_tray_icon(app.pid) {
            return;
        }
        if let Some(window) = window {
            let hwnd = window as HWND;
            identity_window = Some(window);
            // SAFETY: The window was selected from the application's current top-level windows.
            let brought = unsafe {
                let show = if IsIconic(hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                ShowWindow(hwnd, show);
                SetForegroundWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0
            };
            if brought {
                return;
            }
        } else {
            let mut owner_pid = 0;
            // SAFETY: Windows validates the stored handle before returning its owning process.
            unsafe { GetWindowThreadProcessId(app.hwnd as HWND, &mut owner_pid) };
            if owner_pid == app.pid {
                identity_window = Some(app.hwnd);
            }
        }
    }
    pins::launch_app(app.exe_path.clone(), identity_window, false);
}

pub(super) fn open_pinned_app(owner_hwnd: usize, pin_key: &str) {
    let path = tray_host::resolve_pin_path(pin_key).unwrap_or_else(|| pin_key.trim().to_owned());
    if path.is_empty() {
        show_action_error(owner_hwnd, &loc::t("ErrorOpenBackgroundApp"));
        return;
    }
    if let Some(window) = tracker::enumerate_windows()
        .into_iter()
        .find(|window| window.exe_path.eq_ignore_ascii_case(&path))
    {
        activate_or_relaunch(&BackgroundApp {
            name: window.title,
            exe_path: window.exe_path,
            hwnd: window.hwnd,
            pid: window.pid,
            key: None,
        });
    } else if let Some(app) = enumerate_background_apps()
        .into_iter()
        .find(|app| tray_host::pin_key_matches_path(pin_key, &app.exe_path))
    {
        activate_or_relaunch(&app);
    } else {
        // Also covers AppsFolder / packaged targets, which are not files.
        pins::launch_app(path, None, false);
    }
}

/// Middle-click on a pinned tray icon closes that app (`PinnedTrayStrip` orientation/middle click).
pub(super) fn close_pinned_app(owner_hwnd: usize, pin_key: &str) {
    let path = tray_host::resolve_pin_path(pin_key).unwrap_or_else(|| pin_key.trim().to_owned());
    if let Some(app) = enumerate_background_apps()
        .into_iter()
        .find(|app| tray_host::pin_key_matches_path(pin_key, &app.exe_path))
    {
        close_background_app(owner_hwnd, &app);
    } else if let Some(window) = tracker::enumerate_windows()
        .into_iter()
        .find(|window| window.exe_path.eq_ignore_ascii_case(&path))
    {
        tracker::close_window(window.hwnd);
    }
}

pub(super) fn show_pinned_app_menu(
    owner_hwnd: usize,
    is_dark: bool,
    settings: &DockSettings,
    pin_key: &str,
    anchor: Option<menu::MenuAnchor>,
) -> bool {
    let path = tray_host::resolve_pin_path(pin_key).unwrap_or_else(|| pin_key.trim().to_owned());
    let use_custom = tray_use_custom_menu(settings);
    let live_hwnd = if use_custom {
        0
    } else {
        enumerate_background_apps()
            .into_iter()
            .find(|app| tray_host::pin_key_matches_path(pin_key, &app.exe_path))
            .map_or(0, |app| app.hwnd)
    };
    let (native_commands, native_items) = if !use_custom && live_hwnd != 0 {
        remap_native_menu_entries(menu::native_app_menu_entries(live_hwnd))
    } else {
        (Vec::new(), Vec::new())
    };
    let entries = if !use_custom && !native_items.is_empty() {
        let mut items = native_items;
        items.push(MenuEntry::Separator);
        items.push(MenuEntry::item(2, MenuIcon::Pin, loc::t("UnpinTrayIcon")));
        items
    } else {
        vec![
            MenuEntry::item(
                1,
                MenuIcon::Play,
                format!("{} · {}", loc::t("Open"), friendly_name(&path)),
            ),
            MenuEntry::item(2, MenuIcon::Pin, loc::t("UnpinTrayIcon")),
        ]
    };
    // The pinned icon lives on the dock pill: anchor the menu to the visible
    // pill so it opens beside the dock instead of at the raw cursor position.
    match menu::show_popup_menu_with_anchor(
        owner_hwnd,
        is_dark,
        &entries,
        BorderStyle::from_menu_settings(is_dark, settings),
        anchor,
    ) {
        Some(1) => open_pinned_app(owner_hwnd, &path),
        Some(2) => return true,
        Some(id) => {
            if let Some((_, command)) = native_commands.iter().find(|(item, _)| *item == id) {
                menu::invoke_native_app_command(live_hwnd, *command);
            }
        }
        None => {}
    }
    false
}

/// Shows the target application's own remapped menu and forwards the chosen
/// command to it.
fn show_row_native_menu(
    owner_hwnd: usize,
    is_dark: bool,
    settings: &DockSettings,
    click_point: POINT,
    app: &BackgroundApp,
    native_commands: &[(u32, u32)],
    native_items: Vec<MenuEntry>,
) {
    let chosen = menu::with_explicit_menu_origin(click_point, None, || {
        menu::show_popup_menu_with_anchor(
            owner_hwnd,
            is_dark,
            &native_items,
            BorderStyle::from_menu_settings(is_dark, settings),
            None,
        )
    })
    .unwrap_or(0);
    if let Some((_, command)) = native_commands.iter().find(|(item, _)| *item == chosen) {
        menu::invoke_native_app_command(app.hwnd, *command);
    }
}

fn close_background_app(owner_hwnd: usize, app: &BackgroundApp) {
    if app.hwnd == 0 || app.pid == 0 {
        show_action_error(owner_hwnd, &loc::t("ErrorAppGracefulClose"));
        return;
    }
    let hwnd = app.hwnd as HWND;
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    let same_process = pid == app.pid
        && process_image_path(pid).is_some_and(|path| path.eq_ignore_ascii_case(&app.exe_path));
    if !same_process || unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } == 0 {
        show_action_error(owner_hwnd, &loc::t("ErrorAppGracefulClose"));
    }
}

pub(super) fn show_action_error(owner_hwnd: usize, message: &str) {
    let message: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = "OpenTaskbar".encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            owner_hwnd as HWND,
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONWARNING,
        )
    };
}

/// Force-terminates `pid` after verifying it still matches `expected_exe`.
/// Returns `false` when there is no safe target or the terminate request failed,
/// so callers can surface a `show_action_error` message.
fn terminate_pid(pid: u32, expected_exe: &str) -> bool {
    if pid == 0
        || pid == std::process::id()
        || process_image_path(pid).is_none_or(|path| !path.eq_ignore_ascii_case(expected_exe))
    {
        return false;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if handle.is_null() {
            return false;
        }
        let terminated = TerminateProcess(handle, 1) != 0;
        CloseHandle(handle);
        terminated
    }
}

/// Shared handler for the row's explicit "stop" pill: terminate the app process
/// and report a failure through the same error path used by graceful close.
fn stop_background_app(owner_hwnd: usize, app: &BackgroundApp) {
    if !terminate_pid(app.pid, &app.exe_path) {
        show_action_error(owner_hwnd, &loc::t("ErrorAppTerminateFailed"));
    }
}

/// Opens our shared `DockFlyout` for Background Apps with icons, scroll overflow, and right-click menu.
pub(super) fn open_background_apps_flyout(
    owner_hwnd: usize,
    is_dark: bool,
    settings: &DockSettings,
    anchor_center_x_px: i32,
    anchor_bottom_y_px: i32,
    edge: flyout::FlyoutEdge,
    pinned_paths: &[String],
) -> Option<(String, bool)> {
    let apps = enumerate_background_apps();
    // (displayed launch path, live app data, registry key) — pinned rows that
    // are not in the registry snapshot are kept with their original pin key so
    // unpinning still works after canonicalization.
    let mut rows: Vec<(String, Option<BackgroundApp>, Option<String>)> = apps
        .iter()
        .map(|app| (app.exe_path.clone(), Some(app.clone()), app.key.clone()))
        .collect();
    for pin in pinned_paths {
        let already_listed = rows.iter().any(|(path, _, key)| {
            tray_host::pin_key_matches_path(pin, path)
                || key
                    .as_deref()
                    .is_some_and(|key| tray_host::pin_keys_equal(pin, key))
        });
        if !already_listed && !pin.trim().is_empty() {
            let path = tray_host::resolve_pin_path(pin).unwrap_or_else(|| pin.trim().to_owned());
            rows.push((path, None, Some(pin.clone())));
        }
    }
    if tray_pins_in_flyout_only(settings) {
        // Pinned rows lead the list (stable, so each group keeps its order).
        rows.sort_by_key(|(path, _, key)| {
            !pinned_paths.iter().any(|pin| {
                tray_host::pin_key_matches_path(pin, path)
                    || key
                        .as_deref()
                        .is_some_and(|key| tray_host::pin_keys_equal(pin, key))
            })
        });
    }
    let pinned_spec_for = |index: usize, path: &str| -> Option<&str> {
        let key = rows.get(index).and_then(|(_, _, key)| key.as_deref());
        pinned_paths
            .iter()
            .find(|pin| {
                tray_host::pin_key_matches_path(pin, path)
                    || key.is_some_and(|key| tray_host::pin_keys_equal(pin, key))
            })
            .map(String::as_str)
    };
    let paths: Vec<String> = rows.iter().map(|(path, _, _)| path.clone()).collect();
    let icon_map: HashMap<String, FlyoutIcon> = icon_cache::resolve_batch_raw(&paths)
        .into_iter()
        .filter_map(|(path, raw)| {
            raw.map(|r| {
                (
                    path,
                    FlyoutIcon {
                        width: r.width,
                        height: r.height,
                        bgra: r.pixels.to_vec(),
                    },
                )
            })
        })
        .collect();

    let mut blocks = Vec::new();
    if rows.is_empty() {
        blocks.push(FlyoutBlock::Note(loc::t("TrayEmpty")));
    } else {
        for (i, (path, app, _)) in rows.iter().enumerate() {
            let id = APP_ROW_ID_BASE + i as u32 * APP_ROW_ID_STRIDE;
            let (open_id, pin_id, stop_id, _) = app_row_ids(id);
            let has_process = app
                .as_ref()
                .is_some_and(|app| app.pid != 0 && app.pid != std::process::id());
            blocks.push(FlyoutBlock::AppRow {
                id: open_id,
                title: app
                    .as_ref()
                    .map_or_else(|| friendly_name(path), |app| app.name.clone()),
                icon: icon_map.get(path).cloned(),
                pin_id,
                pinned: pinned_spec_for(i, path).is_some(),
                // A background process need not own a window to be terminated.
                stop_id: has_process.then_some(stop_id),
                close_id: None,
            });
        }
    }
    blocks.push(FlyoutBlock::Separator);
    blocks.push(FlyoutBlock::ButtonBar(vec![
        (1, loc::t("TaskManager"), false),
        (2, loc::t("WindowsTray"), false),
    ]));

    let subtitle = if apps.len() == 1 {
        loc::t("TrayAppsRunningOne")
    } else {
        loc::t_fmt("TrayAppsRunningMany", &[&apps.len().to_string()])
    };
    let spec = FlyoutSpec {
        atmosphere: None,
        title: loc::t("TrayApps"),
        subtitle: Some(subtitle),
        width_dips: 336.0,
        blocks,
    };

    let mut open_from_menu: Option<BackgroundApp> = None;
    let mut handle_right_click = |id: u32| -> bool {
        let Some((index, _)) = decode_app_row_id(id) else {
            return false;
        };
        let Some((_, Some(app), _)) = rows.get(index) else {
            return false;
        };
        let (native_commands, native_items) =
            remap_native_menu_entries(menu::native_app_menu_entries(app.hwnd));

        // A row inside the flyout is not on the dock pill: `None` keeps this
        // menu cursor-anchored next to the row that was right-clicked. Capture
        // the click point synchronously (the cursor has not moved yet while
        // this WM_RBUTTONUP handler runs) so the menu cannot drift to a later
        // cursor position after the modal loop starts.
        let mut click_point = POINT { x: 0, y: 0 };
        // SAFETY: `click_point` is a valid out parameter for the system cursor API.
        unsafe { GetCursorPos(&mut click_point) };

        // Default: show the target app's own menu. Background apps that draw
        // their own tray popup (Electron, Qt, …) expose nothing through
        // `GetMenu`, so there the row opens no menu at all instead of ours.
        match app_row_menu(settings, !native_items.is_empty()) {
            AppRowMenu::Native => {
                show_row_native_menu(
                    owner_hwnd,
                    is_dark,
                    settings,
                    click_point,
                    app,
                    &native_commands,
                    native_items,
                );
                return false;
            }
            AppRowMenu::None => return false,
            AppRowMenu::Custom => {}
        }

        let mut entries = vec![
            MenuEntry::item(
                1,
                MenuIcon::Play,
                format!("{} · {}", loc::t("Open"), app.name),
            ),
            MenuEntry::Separator,
            MenuEntry::destructive(3, MenuIcon::Power, loc::t("Terminate")),
        ];
        // The target's own `GetMenu` / `GetSystemMenu` commands are shown inline
        // (not behind a "System menu" submenu) when the custom menu is in use.
        if !native_items.is_empty() {
            entries.push(MenuEntry::Separator);
            entries.extend(native_items);
        }
        let chosen = menu::with_explicit_menu_origin(click_point, None, || {
            menu::show_popup_menu_with_anchor(
                owner_hwnd,
                is_dark,
                &entries,
                BorderStyle::from_menu_settings(is_dark, settings),
                None,
            )
        })
        .unwrap_or(0);
        match chosen {
            1 => {
                open_from_menu = Some(app.clone());
                true
            }
            3 => {
                stop_background_app(owner_hwnd, app);
                false
            }
            id => {
                // Native commands must be sent to the *target* window, not to
                // our popup, and never keep a stale menu id after the click.
                if let Some((_, command)) = native_commands.iter().find(|(item, _)| *item == id) {
                    menu::invoke_native_app_command(app.hwnd, *command);
                }
                false
            }
        }
    };

    // `FlyoutOptions::tray()` arms the #32768 retention hook so the target
    // application's native context menu can stay open over this flyout.
    let action = flyout::show_flyout_interactive_with_options(
        "tray",
        owner_hwnd,
        is_dark,
        anchor_center_x_px,
        anchor_bottom_y_px,
        spec,
        Some(&mut handle_right_click),
        BorderStyle::from_menu_settings(is_dark, settings),
        FlyoutOptions::tray().with_edge(edge),
    );
    if let Some(app) = open_from_menu {
        activate_or_relaunch(&app);
        return None;
    }
    match action {
        Some(FlyoutAction::Primary(1)) => pins::launch("taskmgr.exe".to_owned()),
        Some(FlyoutAction::Primary(2)) => opentaskbar_shell::taskbar::open_tray_overflow(),
        Some(FlyoutAction::Primary(id)) if id >= APP_ROW_ID_BASE => {
            let (index, action) = decode_app_row_id(id)?;
            if let Some((path, app, _)) = rows.get(index) {
                match action {
                    APP_ROW_OPEN_OFFSET => {
                        if let Some(app) = app {
                            activate_or_relaunch(app);
                        } else {
                            open_pinned_app(owner_hwnd, path);
                        }
                    }
                    APP_ROW_PIN_OFFSET => {
                        let existing = pinned_spec_for(index, path);
                        let pin_spec = existing.map_or_else(|| path.clone(), str::to_owned);
                        return Some((pin_spec, existing.is_none()));
                    }
                    APP_ROW_STOP_OFFSET => {
                        // Force-terminate: the restored "stop" pill on each row
                        // with a live process. Reuse the same error path as close.
                        if let Some(app) = app {
                            stop_background_app(owner_hwnd, app);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    None
}

#[cfg(test)]
#[path = "../../tests/unit/dock/tray_tests.rs"]
mod tests;

#[cfg(test)]
mod tray_fix_tests {
    use super::{
        AppRowMenu, BackgroundApp, TrayIconInfo, app_row_menu, apply_promoted_tray_import,
        collect_promoted_pins, filter_and_deduplicate_live_apps, tray_use_custom_menu,
    };
    use opentaskbar_core::settings::DockSettings;

    /// The background-app row context menu: the target's own menu exclusively
    /// by default, and nothing at all when the app exposes no Win32 menu.
    #[test]
    fn background_rows_open_only_the_targets_own_menu() {
        let mut settings = DockSettings::default();
        // Electron / Qt background apps expose no `GetMenu` commands.
        assert_eq!(app_row_menu(&settings, false), AppRowMenu::None);
        // A classic Win32 app exposes its own menu even without any commands
        // marker, so it must be shown rather than replaced by our menu.
        assert_eq!(app_row_menu(&settings, true), AppRowMenu::Native);

        // The explicit opt-in keeps OpenTaskBar's custom menu available.
        settings
            .extra
            .insert("TrayUseCustomMenu".into(), serde_json::json!(true));
        assert_eq!(app_row_menu(&settings, false), AppRowMenu::Custom);
        assert_eq!(app_row_menu(&settings, true), AppRowMenu::Custom);
    }

    #[test]
    fn filter_and_deduplicate_drops_ghosts_and_prefers_valid_discord_entry() {
        let apps = vec![
            BackgroundApp {
                name: "GhostApp".into(),
                exe_path: r"C:\Apps\Ghost.exe".into(),
                hwnd: 0,
                pid: 0,
                key: Some("guid:1".into()),
            },
            BackgroundApp {
                name: "Discord".into(),
                exe_path: r"C:\Users\Me\Discord\app-1.0.9100\Discord.exe".into(),
                hwnd: 0,
                pid: 4242,
                key: Some("guid:2".into()),
            },
            BackgroundApp {
                name: "Discord".into(),
                exe_path: r"C:\Users\Me\Discord\app-1.0.9200\Discord.exe".into(),
                hwnd: 777,
                pid: 4242,
                key: Some("guid:3".into()),
            },
        ];
        let live = filter_and_deduplicate_live_apps(apps, |path| path.contains("app-1.0.9200"));
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].name, "Discord");
        assert!(live[0].exe_path.contains("app-1.0.9200"));
        assert_eq!(live[0].hwnd, 777);
    }

    #[test]
    fn tray_use_custom_menu_defaults_false_and_parses_bool_or_string() {
        let mut settings = DockSettings::default();
        assert!(!tray_use_custom_menu(&settings));
        settings
            .extra
            .insert("TrayUseCustomMenu".into(), serde_json::json!(true));
        assert!(tray_use_custom_menu(&settings));
        settings
            .extra
            .insert("TrayUseCustomMenu".into(), serde_json::json!("false"));
        assert!(!tray_use_custom_menu(&settings));
        settings
            .extra
            .insert("TrayUseCustomMenu".into(), serde_json::json!("true"));
        assert!(tray_use_custom_menu(&settings));
    }

    fn tray_icon(path: &str, key: &str, is_promoted: bool) -> TrayIconInfo {
        TrayIconInfo {
            key: key.to_owned(),
            name: String::new(),
            executable_path: path.to_owned(),
            guid: None,
            uid: None,
            is_promoted,
        }
    }

    #[test]
    fn collect_promoted_pins_adds_only_new_promoted_entries() {
        let guid_pin = "guid:6d809377-6af0-444b-8957-a3773f02200e";
        let existing = vec![r"C:\Apps\Steam.exe".to_owned(), guid_pin.to_owned()];
        let candidates = vec![
            tray_icon(r"C:\Apps\Steam.exe", "", true),
            tray_icon(r"C:\Apps\Discord.exe", "", true),
            tray_icon(r"C:\Apps\Hidden.exe", "", false),
            tray_icon(r"C:\Apps\discord.exe", "", true),
            tray_icon(r"C:\Apps\Pinned.exe", guid_pin, false),
            tray_icon(r"C:\Apps\Pinned.exe", "", true),
        ];
        let added = collect_promoted_pins(&existing, &candidates, |_| true);
        assert_eq!(added, vec![r"C:\Apps\Discord.exe"]);
    }

    #[test]
    fn promoted_import_retries_after_v1_then_respects_unpin() {
        const PATH: &str = r"C:\Program Files\TrayApp\TrayApp.exe";
        let mut settings = DockSettings::default();
        settings
            .extra
            .insert("TrayPromotedImported".into(), serde_json::json!(true));

        assert!(apply_promoted_tray_import(
            &mut settings,
            || vec![tray_icon(PATH, "", true)],
            |_| true
        ));
        assert_eq!(settings.user_pinned_background_apps, [PATH]);
        assert_eq!(settings.extra["TrayPromotedImported"], true);
        assert_eq!(settings.extra["TrayPromotedImportedV2"], true);

        settings.user_pinned_background_apps.clear();
        assert!(!apply_promoted_tray_import(
            &mut settings,
            || vec![tray_icon(PATH, "", true)],
            |_| true
        ));
        assert_eq!(
            settings.user_pinned_background_apps,
            [] as [std::string::String; 0]
        );
    }
}
