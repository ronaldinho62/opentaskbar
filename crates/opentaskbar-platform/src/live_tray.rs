//! Event-driven live Windows system tray (`Shell_NotifyIcon`) observer and
//! native context-menu dispatcher.
//!
//! Creates a hidden forwarding `Shell_TrayWnd` spy window above Explorer's
//! `Shell_TrayWnd` in Z-order (same `ZBID_DESKTOP` band). Every incoming
//! `WM_COPYDATA` is parsed when `dwData == 1` (`SHELLTRAYDATA` / `NIM_*`) and
//! immediately forwarded to Explorer's real `Shell_TrayWnd` (discovered via
//! `opentaskbar_shell::native_tray::find()`, which skips our own PID), so
//! Explorer's native tray, `SHAppBarMessage`, and `Shell_NotifyIconGetRect`
//! continue working transparently.
//!
//! Because all updates arrive via `NIM_ADD` / `NIM_MODIFY` / `NIM_DELETE` /
//! `NIM_SETVERSION` and `TaskbarCreated`, there is zero background polling.
//!
//! `Shell_NotifyIconW` targets whichever `Shell_TrayWnd` `FindWindow` returns
//! first, i.e. the highest in Z-order. Explorer's taskbar is itself topmost and
//! re-raises itself (taskbar click, Start, foreground changes), which would
//! silently push the spy below it and route every later `NIM_ADD` straight to
//! Explorer. An out-of-context WinEvent hook scoped to Explorer's process
//! re-raises the spy only when Explorer reorders, shows its tray, or takes the
//! foreground, and only when the spy actually lost the top slot; no timer.
#![cfg(windows)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;

use opentaskbar_shell::native_tray;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HANDLE, HMODULE, HWND, LPARAM, LRESULT, POINT,
    RECT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW, GetPropW, GetWindowRect,
    GetWindowThreadProcessId, HWND_BROADCAST, HWND_TOPMOST, IsWindow, KillTimer, MSG, MSGFLT_ALLOW,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, RemovePropW,
    SMTO_ABORTIFHUNG, SMTO_NORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageTimeoutW,
    SendNotifyMessageW, SetPropW, SetTimer, SetWindowPos, TranslateMessage, UnregisterClassW,
    WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WM_USER,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::tray_host;
use crate::win32_helpers::wide;

/// Signature in `SHELLTRAYDATA.dwHz` sent by `shell32!Shell_NotifyIconW`.
const SHELL_TRAY_SIGNATURE: u32 = 0x3475_3423;
/// `COPYDATASTRUCT.dwData` value for `Shell_NotifyIconW` packets.
const COPYDATA_TRAY_NOTIFY: usize = 1;

/// `Shell_NotifyIcon` message codes.
pub const NIM_ADD: u32 = 0;
pub const NIM_MODIFY: u32 = 1;
pub const NIM_DELETE: u32 = 2;
pub const NIM_SETFOCUS: u32 = 3;
pub const NIM_SETVERSION: u32 = 4;

/// `NOTIFYICONDATA.uFlags` bits.
pub const NIF_MESSAGE: u32 = 0x0000_0001;
pub const NIF_ICON: u32 = 0x0000_0002;
pub const NIF_TIP: u32 = 0x0000_0004;
pub const NIF_STATE: u32 = 0x0000_0008;
pub const NIF_GUID: u32 = 0x0000_0020;

/// `NOTIFYICONDATA.dwState` bit indicating a hidden notification icon.
pub const NIS_HIDDEN: u32 = 0x0000_0001;

/// Vista+ notification icon callback version (`NOTIFYICON_VERSION_4`).
pub const NOTIFYICON_VERSION_4: u32 = 4;

/// Matches `opentaskbar_shell::taskbar::broadcast_wparam("self")`.
const SELF_BROADCAST_WPARAM: usize = 1;

/// One-shot timer that asks apps to re-register their icons a second time.
const TIMER_REBROADCAST: usize = 0x5A1;
/// Delay of that second request. Apps that answer the first `TaskbarCreated` at
/// once can register while Explorer's own taskbar (which reacts to the same
/// broadcast) is still above the spy, so their icon never reaches the spy and
/// they are missing from the background apps list until they restart.
const REBROADCAST_DELAY_MS: u32 = 3000;

/// Broadcasts our own `TaskbarCreated` so running apps re-register their icons.
fn broadcast_taskbar_created(message: u32) {
    if message != 0 {
        // SAFETY: asynchronous broadcast so a hung window cannot block the spy.
        unsafe {
            SendNotifyMessageW(HWND_BROADCAST, message, SELF_BROADCAST_WPARAM, 0);
        }
    }
}

/// Private message to cleanly shut down the spy thread.
const WM_STOP_SPY: u32 = WM_USER + 0x72;

/// WinEvent ids that mean Explorer may have re-raised its `Shell_TrayWnd`.
const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_REORDER: u32 = 0x8004;
const OBJID_WINDOW: i32 = 0;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

/// Ping-pong guard: at most this many spy re-raises per window before the
/// hook backs off until the window elapses (another topmost `Shell_TrayWnd`
/// fighting for the top slot must never turn into a busy loop).
const REASSERT_BURST_MAX: u32 = 8;
const REASSERT_BURST_WINDOW: Duration = Duration::from_secs(1);

type WinEventProc = unsafe extern "system" fn(HANDLE, u32, HWND, i32, i32, u32, u32);

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWinEventHook(
        event_min: u32,
        event_max: u32,
        hmod: HMODULE,
        callback: Option<WinEventProc>,
        id_process: u32,
        id_thread: u32,
        flags: u32,
    ) -> HANDLE;
    fn UnhookWinEvent(hook: HANDLE) -> i32;
}

/// Whether an Explorer WinEvent can mean its `Shell_TrayWnd` moved above the
/// spy. Foreground and reorder events are taken as-is (both are rare and the
/// follow-up check is a single `FindWindowW`); `SHOW` only for the tray itself,
/// so File Explorer menus and tooltips in the same process are ignored.
#[must_use]
pub fn is_reassert_trigger(event: u32, id_object: i32, hwnd: usize, explorer_tray: usize) -> bool {
    match event {
        EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_REORDER => true,
        EVENT_OBJECT_SHOW => id_object == OBJID_WINDOW && hwnd != 0 && hwnd == explorer_tray,
        _ => false,
    }
}

/// Whether the spy lost the top `Shell_TrayWnd` slot that `Shell_NotifyIconW`
/// delivers to. `top` is `FindWindowW("Shell_TrayWnd")`; 0 means none found.
#[must_use]
pub fn spy_needs_raise(top: usize, spy: usize) -> bool {
    spy != 0 && top != 0 && top != spy
}

/// Rate limit for spy re-raises (see [`REASSERT_BURST_MAX`]).
#[derive(Debug, Default)]
pub struct ReassertBudget {
    window_start: Option<Instant>,
    used: u32,
}

impl ReassertBudget {
    /// Spends one re-raise at `now`; false once the burst is exhausted until
    /// [`REASSERT_BURST_WINDOW`] has passed since the window opened.
    pub fn allow(&mut self, now: Instant) -> bool {
        match self.window_start {
            Some(start) if now.saturating_duration_since(start) < REASSERT_BURST_WINDOW => {
                if self.used >= REASSERT_BURST_MAX {
                    return false;
                }
                self.used += 1;
            }
            _ => {
                self.window_start = Some(now);
                self.used = 1;
            }
        }
        true
    }
}

/// Minimum wire size for `SHELLTRAYDATA` header (8 bytes) + `NOTIFYICONDATA32W`
/// fixed prefix (`cbSize`, `hWnd`, `uID`, `uFlags`, `uCallbackMessage`, `hIcon` = 24 bytes).
const SHELL_TRAY_MIN_BYTES: usize = 8 + 24;

/// Offsets inside `NOTIFYICONDATA32W` (after the 8-byte `SHELLTRAYDATA` header).
const NID_OFFSET_CBSIZE: usize = 8;
const NID_OFFSET_HWND: usize = 12;
const NID_OFFSET_UID: usize = 16;
const NID_OFFSET_FLAGS: usize = 20;
const NID_OFFSET_CALLBACK: usize = 24;
const NID_OFFSET_TIP: usize = 32;
const NID_TIP_CHARS: usize = 128;
const NID_OFFSET_STATE: usize = 288;
const NID_OFFSET_STATE_MASK: usize = 292;
const NID_OFFSET_VERSION: usize = 808;
const NID_OFFSET_GUID: usize = 944;

#[repr(C)]
struct CopyDataStruct {
    tag: usize,
    size: u32,
    payload: *const c_void,
}

/// Canonical key for a live system tray icon.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LiveTrayKey {
    /// Vista+ `NIF_GUID` icon identity (lowercase `D`-format UUID).
    Guid(String),
    /// Classic `(hWnd, uID)` icon identity.
    HwndUid(usize, u32),
}

/// A live tray icon captured from `Shell_NotifyIconW`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveTrayIcon {
    /// Owning window handle that receives tray callback messages.
    pub hwnd: usize,
    /// Application-assigned icon identifier (`NOTIFYICONDATA.uID`).
    pub uid: u32,
    /// Optional canonical `D`-format GUID (`NIF_GUID`).
    pub guid: Option<String>,
    /// Application callback message (`NOTIFYICONDATA.uCallbackMessage`).
    pub callback_message: u32,
    /// Current protocol version (`0`, `3`, or `NOTIFYICON_VERSION_4 = 4`).
    pub version: u32,
    /// Current live tooltip text (may be transient status text).
    pub tooltip: String,
    /// Whether `NIS_HIDDEN` is set on the icon.
    pub hidden: bool,
    /// Owning process ID of `hwnd`.
    pub pid: u32,
    /// Full executable image path of `pid`.
    pub exe_path: String,
}

impl LiveTrayIcon {
    /// Canonical identity key for deduplication and updates.
    #[must_use]
    pub fn identity_key(&self) -> LiveTrayKey {
        if let Some(guid) = self.guid.as_ref() {
            LiveTrayKey::Guid(guid.clone())
        } else {
            LiveTrayKey::HwndUid(self.hwnd, self.uid)
        }
    }

    /// Stable pin key compatible with `tray_host::pin_key`.
    #[must_use]
    pub fn pin_key(&self) -> String {
        tray_host::pin_key(
            self.guid.as_deref(),
            (!self.exe_path.is_empty()).then_some(self.exe_path.as_str()),
            Some(self.uid),
        )
    }
}

/// Parsed `SHELLTRAYDATA` packet from `WM_COPYDATA`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedTrayEvent {
    pub message: u32,
    pub hwnd: usize,
    pub uid: u32,
    pub flags: u32,
    pub callback_message: Option<u32>,
    pub tooltip: Option<String>,
    pub hidden: Option<bool>,
    pub version: Option<u32>,
    pub guid: Option<String>,
}

/// Outcome of sending a native tray context menu trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayContextMenuResult {
    /// Callback message(s) were delivered to the verified tray owner HWND
    /// (async apps such as Steam/CEF or Electron may display their popup menu
    /// after IPC/JS dispatch, so callers must not open a second fallback menu).
    Posted,
    /// Blocked by UIPI (`ERROR_ACCESS_DENIED`, e.g. elevated target process).
    AccessDenied,
    /// Owner HWND is invalid, recycled, or registered without `NIF_MESSAGE`.
    Unavailable,
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_utf16_z(bytes: &[u8], offset: usize, max_units: usize) -> Option<String> {
    let available_bytes = bytes.len().checked_sub(offset)?;
    let units_count = (available_bytes / 2).min(max_units);
    if units_count == 0 {
        return None;
    }
    let mut units = Vec::with_capacity(units_count);
    for i in 0..units_count {
        let u = read_u16_le(bytes, offset + i * 2)?;
        if u == 0 {
            break;
        }
        units.push(u);
    }
    Some(String::from_utf16_lossy(&units))
}

fn format_guid_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 16 {
        return None;
    }
    if bytes[..16].iter().all(|&b| b == 0) {
        return None;
    }
    let d1 = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let d2 = u16::from_le_bytes([bytes[4], bytes[5]]);
    let d3 = u16::from_le_bytes([bytes[6], bytes[7]]);
    Some(format!(
        "{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    ))
}

/// Pure parser for the 32-bit-handle wire format of `SHELLTRAYDATA` sent by
/// `shell32!Shell_NotifyIconW`. Bounds-checks every field against both the
/// incoming `cbData` slice and `nid.cbSize`.
#[must_use]
pub fn parse_shell_tray_data(bytes: &[u8]) -> Option<ParsedTrayEvent> {
    if bytes.len() < SHELL_TRAY_MIN_BYTES {
        return None;
    }
    let signature = read_u32_le(bytes, 0)?;
    if signature != SHELL_TRAY_SIGNATURE {
        return None;
    }
    let message = read_u32_le(bytes, 4)?;
    let nid_cb_size = read_u32_le(bytes, NID_OFFSET_CBSIZE)? as usize;
    let payload_end = bytes.len().min(8usize.saturating_add(nid_cb_size));
    if payload_end < SHELL_TRAY_MIN_BYTES {
        return None;
    }
    let bounded = &bytes[..payload_end];

    // Win32 handles are sign-extended 32-bit values in WOW64/wire structures.
    let hwnd_raw = read_u32_le(bounded, NID_OFFSET_HWND)? as i32 as isize as usize;
    let uid = read_u32_le(bounded, NID_OFFSET_UID)?;
    let flags = read_u32_le(bounded, NID_OFFSET_FLAGS)?;

    let callback_message = if flags & NIF_MESSAGE != 0 {
        read_u32_le(bounded, NID_OFFSET_CALLBACK).filter(|&m| m != 0)
    } else {
        None
    };

    let tooltip = if flags & NIF_TIP != 0 && bounded.len() > NID_OFFSET_TIP {
        read_utf16_z(bounded, NID_OFFSET_TIP, NID_TIP_CHARS).map(|t| t.trim().to_owned())
    } else {
        None
    };

    let hidden = if flags & NIF_STATE != 0 && bounded.len() >= NID_OFFSET_STATE_MASK + 4 {
        let state = read_u32_le(bounded, NID_OFFSET_STATE)?;
        let mask = read_u32_le(bounded, NID_OFFSET_STATE_MASK)?;
        (mask & NIS_HIDDEN != 0).then_some(state & NIS_HIDDEN != 0)
    } else {
        None
    };

    let version = if message == NIM_SETVERSION && bounded.len() >= NID_OFFSET_VERSION + 4 {
        read_u32_le(bounded, NID_OFFSET_VERSION)
    } else {
        None
    };

    let guid = if flags & NIF_GUID != 0 && bounded.len() >= NID_OFFSET_GUID + 16 {
        format_guid_bytes(&bounded[NID_OFFSET_GUID..NID_OFFSET_GUID + 16])
    } else {
        None
    };

    Some(ParsedTrayEvent {
        message,
        hwnd: hwnd_raw,
        uid,
        flags,
        callback_message,
        tooltip,
        hidden,
        version,
        guid,
    })
}

/// Pure in-memory table of live notification icons.
#[derive(Default, Debug)]
pub struct LiveTrayStore {
    icons: HashMap<LiveTrayKey, LiveTrayIcon>,
}

impl LiveTrayStore {
    /// Applies a `Shell_NotifyIcon` event to the store.
    ///
    /// - `NIM_ADD` / `NIM_MODIFY`: upserts the icon in-place without duplicating
    ///   entries when tooltip, icon, or state changes.
    /// - `NIM_DELETE`: removes any matching entry by GUID or `(hwnd, uid)`.
    /// - `NIM_SETVERSION`: updates the protocol version of an existing icon.
    pub fn apply(&mut self, event: ParsedTrayEvent, pid: u32, exe_path: String) {
        let key = if let Some(ref guid) = event.guid {
            LiveTrayKey::Guid(guid.clone())
        } else {
            LiveTrayKey::HwndUid(event.hwnd, event.uid)
        };

        match event.message {
            NIM_DELETE if self.icons.remove(&key).is_none() => {
                // Fallback: an icon may be deleted by GUID after being added
                // with (hwnd, uid) or vice versa.
                self.icons.retain(|_, icon| {
                    let same_guid = event
                        .guid
                        .as_ref()
                        .is_some_and(|g| icon.guid.as_ref() == Some(g));
                    let same_hwnd_uid =
                        event.hwnd != 0 && icon.hwnd == event.hwnd && icon.uid == event.uid;
                    !(same_guid || same_hwnd_uid)
                });
            }
            NIM_DELETE => {}
            NIM_SETVERSION => {
                if let Some(version) = event.version {
                    if let Some(icon) = self.icons.get_mut(&key) {
                        icon.version = version;
                    } else if event.hwnd != 0 {
                        for icon in self.icons.values_mut() {
                            if icon.hwnd == event.hwnd && icon.uid == event.uid {
                                icon.version = version;
                                break;
                            }
                        }
                    }
                }
            }
            NIM_ADD | NIM_MODIFY => {
                if event.hwnd == 0 && event.guid.is_none() {
                    return;
                }
                // If an icon was previously tracked under `(hwnd, uid)` and now
                // carries a GUID, migrate it cleanly rather than duplicating it.
                if let Some(ref guid) = event.guid
                    && !self.icons.contains_key(&key)
                    && event.hwnd != 0
                    && let Some(mut old) = self
                        .icons
                        .remove(&LiveTrayKey::HwndUid(event.hwnd, event.uid))
                {
                    old.guid = Some(guid.clone());
                    self.icons.insert(key.clone(), old);
                }

                let entry = self.icons.entry(key).or_insert_with(|| LiveTrayIcon {
                    hwnd: event.hwnd,
                    uid: event.uid,
                    guid: event.guid.clone(),
                    callback_message: 0,
                    version: 0,
                    tooltip: String::new(),
                    hidden: false,
                    pid,
                    exe_path: exe_path.clone(),
                });

                if event.hwnd != 0 {
                    entry.hwnd = event.hwnd;
                }
                if event.uid != 0 || entry.uid == 0 {
                    entry.uid = event.uid;
                }
                if let Some(guid) = event.guid {
                    entry.guid = Some(guid);
                }
                if let Some(cb) = event.callback_message {
                    entry.callback_message = cb;
                }
                if let Some(tip) = event.tooltip {
                    entry.tooltip = tip;
                }
                if let Some(hidden) = event.hidden {
                    entry.hidden = hidden;
                }
                if pid != 0 {
                    entry.pid = pid;
                }
                if !exe_path.is_empty() {
                    entry.exe_path = exe_path;
                }
            }
            _ => {}
        }
    }

    /// Removes entries that fail liveness/ownership validation.
    pub fn prune_invalid(&mut self, mut is_valid: impl FnMut(&LiveTrayIcon) -> bool) {
        self.icons.retain(|_, icon| is_valid(icon));
    }

    /// Clears all entries (used when Explorer restarts and re-emits `TaskbarCreated`).
    pub fn clear(&mut self) {
        self.icons.clear();
    }

    /// Returns all currently visible (non-`NIS_HIDDEN`) live tray icons.
    #[must_use]
    pub fn visible_icons(&self) -> Vec<LiveTrayIcon> {
        self.icons
            .values()
            .filter(|icon| !icon.hidden && icon.hwnd != 0)
            .cloned()
            .collect()
    }
}

/// Packs physical screen coordinates into a `NOTIFYICON_VERSION_4` `wParam`
/// (`MAKEWPARAM(x, y)`), preserving signed coordinates for multi-monitor setups.
#[must_use]
pub fn pack_point_wparam(point: POINT) -> usize {
    let x = usize::from(point.x as i16 as u16);
    let y = usize::from(point.y as i16 as u16);
    (y << 16) | x
}

/// Packs `(event, uid)` into a `NOTIFYICON_VERSION_4` `lParam`
/// (`MAKELPARAM(event, uid)`).
#[must_use]
pub fn pack_v4_lparam(event: u32, uid: u32) -> isize {
    let low = usize::from((event & 0xFFFF) as u16);
    let high = usize::from((uid & 0xFFFF) as u16);
    ((high << 16) | low) as isize
}

/// Builds the exact `(wParam, lParam)` sequence Explorer delivers for a
/// right-click on a notification icon according to its protocol version.
///
/// - Legacy (`version < 4`): `wParam = uID`, `lParam = WM_RBUTTONDOWN` then
///   `WM_RBUTTONUP`.
/// - Modern (`NOTIFYICON_VERSION_4`, `version >= 4`): `wParam = MAKEWPARAM(x, y)`,
///   `lParam = MAKELPARAM(event, uID)` for `WM_RBUTTONDOWN`, `WM_RBUTTONUP`,
///   and `WM_CONTEXTMENU`.
#[must_use]
pub fn context_menu_messages(uid: u32, version: u32, click_point: POINT) -> Vec<(usize, isize)> {
    if version >= NOTIFYICON_VERSION_4 {
        let wp = pack_point_wparam(click_point);
        vec![
            (wp, pack_v4_lparam(WM_RBUTTONDOWN, uid)),
            (wp, pack_v4_lparam(WM_RBUTTONUP, uid)),
            (wp, pack_v4_lparam(WM_CONTEXTMENU, uid)),
        ]
    } else {
        vec![
            (uid as usize, WM_RBUTTONDOWN as isize),
            (uid as usize, WM_RBUTTONUP as isize),
        ]
    }
}

fn process_image_path(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    // SAFETY: `OpenProcess` with `PROCESS_QUERY_LIMITED_INFORMATION` is read-only
    // and the handle is closed immediately on every path.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &raw mut len);
        CloseHandle(handle);
        if ok != 0 && len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

fn is_live_icon_valid(icon: &LiveTrayIcon) -> bool {
    if icon.hwnd == 0 {
        return false;
    }
    let hwnd = icon.hwnd as HWND;
    // SAFETY: `IsWindow` and `GetWindowThreadProcessId` validate the handle safely.
    let alive = unsafe { IsWindow(hwnd) != 0 };
    if !alive {
        return false;
    }
    let mut current_pid = 0u32;
    // SAFETY: `hwnd` was just validated with `IsWindow`.
    unsafe { GetWindowThreadProcessId(hwnd, &raw mut current_pid) };
    if current_pid == 0 || current_pid == std::process::id() {
        return false;
    }
    if icon.pid != 0 && current_pid != icon.pid {
        return false;
    }
    if !icon.exe_path.is_empty() {
        let current_path = process_image_path(current_pid);
        if !current_path.is_empty() && !current_path.eq_ignore_ascii_case(&icon.exe_path) {
            return false;
        }
    }
    true
}

/// Delivers a native Windows notification-icon right-click to `icon`'s owner
/// `HWND` using its exact `uID`, `uCallbackMessage`, and protocol `version`.
pub fn post_tray_context_menu(icon: &LiveTrayIcon, click_point: POINT) -> TrayContextMenuResult {
    if icon.callback_message == 0 || !is_live_icon_valid(icon) {
        return TrayContextMenuResult::Unavailable;
    }
    let hwnd = icon.hwnd as HWND;
    let mut pid = 0u32;
    // SAFETY: `hwnd` was just validated by `is_live_icon_valid`.
    let target_thread = unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    if pid == 0 || target_thread == 0 {
        return TrayContextMenuResult::Unavailable;
    }

    // Grant foreground rights before posting so the app's `SetForegroundWindow`
    // + `TrackPopupMenu` (or async custom popup) succeeds cleanly.
    // SAFETY: granting foreground permission to the verified owning process.
    unsafe {
        AllowSetForegroundWindow(pid);
    }

    let messages = context_menu_messages(icon.uid, icon.version, click_point);
    let mut any_posted = false;
    for (wparam, lparam) in messages {
        // SAFETY: posting the app's own registered callback message to its
        // verified tray owner HWND.
        let ok = unsafe { PostMessageW(hwnd, icon.callback_message, wparam, lparam) };
        if ok != 0 {
            any_posted = true;
        } else {
            // SAFETY: `GetLastError` reads the calling thread's last error code.
            let err = unsafe { GetLastError() };
            if err == ERROR_ACCESS_DENIED {
                return TrayContextMenuResult::AccessDenied;
            }
        }
    }
    if any_posted {
        TrayContextMenuResult::Posted
    } else {
        TrayContextMenuResult::Unavailable
    }
}

// ---------------------------------------------------------------------------
// Background `Shell_TrayWnd` forwarding spy thread
// ---------------------------------------------------------------------------

static STORE: OnceLock<Mutex<LiveTrayStore>> = OnceLock::new();
static SPY_RUNNING: AtomicBool = AtomicBool::new(false);
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static SPY_HWND: AtomicUsize = AtomicUsize::new(0);
static TASKBAR_CREATED_MSG: AtomicUsize = AtomicUsize::new(0);
static SPY_THREAD: OnceLock<Mutex<Option<JoinHandle<()>>>> = OnceLock::new();

fn store() -> &'static Mutex<LiveTrayStore> {
    STORE.get_or_init(|| Mutex::new(LiveTrayStore::default()))
}

thread_local! {
    /// Explorer-scoped WinEvent hooks owned by the spy thread (callbacks are
    /// delivered to this thread's message loop).
    static EXPLORER_HOOKS: RefCell<Vec<HANDLE>> = const { RefCell::new(Vec::new()) };
    static EXPLORER_HOOK_PID: Cell<u32> = const { Cell::new(0) };
    static EXPLORER_TRAY_HWND: Cell<usize> = const { Cell::new(0) };
    static REASSERT_BUDGET: RefCell<ReassertBudget> = RefCell::new(ReassertBudget::default());
}

fn uninstall_explorer_hooks() {
    EXPLORER_HOOKS.with_borrow_mut(|hooks| {
        for hook in hooks.drain(..) {
            // SAFETY: each handle came from a successful `SetWinEventHook` on
            // this thread and is released exactly once.
            unsafe { UnhookWinEvent(hook) };
        }
    });
    EXPLORER_HOOK_PID.set(0);
    EXPLORER_TRAY_HWND.set(0);
}

/// (Re)installs the Explorer-scoped Z-order hooks; a no-op while the hooked
/// Explorer process is unchanged. Must run on the spy thread.
fn install_explorer_hooks() {
    let Some(explorer) = native_tray::find() else {
        uninstall_explorer_hooks();
        return;
    };
    EXPLORER_TRAY_HWND.set(explorer.hwnd);
    if explorer.pid == 0 || EXPLORER_HOOK_PID.get() == explorer.pid {
        return;
    }
    uninstall_explorer_hooks();
    EXPLORER_TRAY_HWND.set(explorer.hwnd);
    let mut installed = Vec::with_capacity(2);
    for (min, max) in [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER),
    ] {
        // SAFETY: out-of-context hook limited to Explorer's process; the
        // callback never panics and runs on this thread's message loop.
        let hook = unsafe {
            SetWinEventHook(
                min,
                max,
                std::ptr::null_mut(),
                Some(explorer_zorder_event),
                explorer.pid,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if !hook.is_null() {
            installed.push(hook);
        }
    }
    if !installed.is_empty() {
        EXPLORER_HOOK_PID.set(explorer.pid);
    }
    EXPLORER_HOOKS.with_borrow_mut(|hooks| hooks.extend(installed));
}

/// Re-raises the spy above Explorer's `Shell_TrayWnd` when it lost the top slot.
fn reassert_spy_zorder() {
    let spy = SPY_HWND.load(Ordering::Acquire);
    if spy == 0 {
        return;
    }
    let class_name = wide("Shell_TrayWnd");
    // SAFETY: plain top-level window lookup by class name.
    let top = unsafe { FindWindowW(class_name.as_ptr(), std::ptr::null()) } as usize;
    if !spy_needs_raise(top, spy) {
        return;
    }
    if REASSERT_BUDGET.with_borrow_mut(|budget| budget.allow(Instant::now())) {
        mirror_explorer_rect(spy as HWND);
    }
}

unsafe extern "system" fn explorer_zorder_event(
    _hook: HANDLE,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if is_reassert_trigger(event, id_object, hwnd as usize, EXPLORER_TRAY_HWND.get()) {
        reassert_spy_zorder();
    }
}

/// Window property naming the taskband; `ITaskbarList::HrInit` reads it from
/// the first `Shell_TrayWnd` it finds, which is the spy while it sits on top.
const TASKBAND_PROP: &str = "TaskbandHWND";

/// Copies Explorer's taskband property onto the spy so `ITaskbarList` (taskbar
/// buttons, progress, and apps that set up media controls with it) keeps
/// working while the spy is the `Shell_TrayWnd` apps find first.
fn mirror_taskband_prop(spy_hwnd: HWND, explorer_hwnd: HWND) {
    let name = wide(TASKBAND_PROP);
    // SAFETY: both handles are live `Shell_TrayWnd` windows and `name` is a
    // NUL-terminated wide string that outlives the calls.
    unsafe {
        let band = GetPropW(explorer_hwnd, name.as_ptr());
        if band.is_null() {
            RemovePropW(spy_hwnd, name.as_ptr());
        } else if GetPropW(spy_hwnd, name.as_ptr()) != band {
            SetPropW(spy_hwnd, name.as_ptr(), band);
        }
    }
}

fn mirror_explorer_rect(spy_hwnd: HWND) {
    let Some(explorer) = native_tray::find() else {
        return;
    };
    mirror_taskband_prop(spy_hwnd, explorer.hwnd as HWND);
    let mut rc = RECT::default();
    // SAFETY: `explorer.hwnd` is a validated Explorer `Shell_TrayWnd` handle.
    if unsafe { GetWindowRect(explorer.hwnd as HWND, &raw mut rc) } != 0 {
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        // SAFETY: repositions our own hidden spy window above Explorer in Z-order
        // without activating or showing it.
        unsafe {
            SetWindowPos(
                spy_hwnd,
                HWND_TOPMOST,
                rc.left,
                rc.top,
                w,
                h,
                SWP_NOACTIVATE,
            );
        }
    } else {
        // SAFETY: ensures our hidden spy window stays topmost without showing it.
        unsafe {
            SetWindowPos(
                spy_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

unsafe extern "system" fn spy_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = TASKBAR_CREATED_MSG.load(Ordering::Relaxed) as u32;

    if msg == WM_COPYDATA {
        if lparam != 0 {
            // SAFETY: `lparam` is a valid `COPYDATASTRUCT` pointer for the
            // duration of `WM_COPYDATA`.
            let cds = unsafe { &*(lparam as *const CopyDataStruct) };
            if cds.tag == COPYDATA_TRAY_NOTIFY
                && !cds.payload.is_null()
                && cds.size >= SHELL_TRAY_MIN_BYTES as u32
            {
                // SAFETY: `payload` holds `size` readable bytes for `WM_COPYDATA`.
                let bytes = unsafe {
                    std::slice::from_raw_parts(cds.payload.cast::<u8>(), cds.size as usize)
                };
                if let Some(event) = parse_shell_tray_data(bytes) {
                    let mut pid = 0u32;
                    if event.hwnd != 0 {
                        // SAFETY: Win32 validates the candidate HWND.
                        unsafe { GetWindowThreadProcessId(event.hwnd as HWND, &raw mut pid) };
                    }
                    // Skip our own hosted pinned-tray mirror icons so we never
                    // list OpenTaskbar's own duplicate icons.
                    if pid != std::process::id() {
                        let exe_path = process_image_path(pid);
                        store()
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .apply(event, pid, exe_path);
                    }
                }
            }
        }
        // Always forward every `WM_COPYDATA` (AppBar, NotifyIcon, GetRect, etc.)
        // to Explorer's real `Shell_TrayWnd` with a bounded timeout so a hung
        // Explorer can never deadlock the spy thread or calling apps.
        if let Some(explorer) = native_tray::find()
            && explorer.hwnd != hwnd as usize
        {
            let mut result = 0usize;
            // SAFETY: forwarding the live `WM_COPYDATA` to Explorer's validated
            // `Shell_TrayWnd` with `SMTO_ABORTIFHUNG` and a 2 s cap.
            let ok = unsafe {
                SendMessageTimeoutW(
                    explorer.hwnd as HWND,
                    WM_COPYDATA,
                    wparam,
                    lparam,
                    SMTO_ABORTIFHUNG | SMTO_NORMAL,
                    2_000,
                    &raw mut result,
                )
            };
            if ok != 0 {
                return result as LRESULT;
            }
        }
        return 0;
    }

    if taskbar_created != 0 && msg == taskbar_created {
        // Explorer restarted when `wParam == 0` (not our own startup broadcast).
        if wparam == 0 {
            store()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            mirror_explorer_rect(hwnd);
            // A restarted Explorer has a new PID; follow it.
            install_explorer_hooks();
            // SAFETY: arming a one-shot timer of our own window.
            unsafe { SetTimer(hwnd, TIMER_REBROADCAST, REBROADCAST_DELAY_MS, None) };
        }
        return 0;
    }

    match msg {
        WM_TIMER if wparam == TIMER_REBROADCAST => {
            // SAFETY: stopping our own one-shot timer.
            unsafe { KillTimer(hwnd, TIMER_REBROADCAST) };
            mirror_explorer_rect(hwnd);
            broadcast_taskbar_created(taskbar_created);
            0
        }
        WM_STOP_SPY => {
            // SAFETY: destroying our own spy window on its owning thread.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            SPY_HWND.store(0, Ordering::Release);
            let name = wide(TASKBAND_PROP);
            // SAFETY: a window's properties must be removed before it is destroyed.
            unsafe { RemovePropW(hwnd, name.as_ptr()) };
            // SAFETY: exits the spy thread's `GetMessageW` loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => {
            // SAFETY: default Win32 message processing for our hidden window.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Starts the event-driven `Shell_TrayWnd` forwarding spy thread if not already
/// running, and broadcasts `TaskbarCreated` once so already-running apps
/// re-register their live tray icons.
pub fn start() -> bool {
    if SPY_RUNNING.swap(true, Ordering::AcqRel) {
        return true;
    }
    STOP_REQUESTED.store(false, Ordering::Release);
    let handle = std::thread::Builder::new()
        .name("opentaskbar-live-tray".to_owned())
        .spawn(run_spy_thread);
    if let Ok(thread) = handle {
        *SPY_THREAD
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(thread);
        true
    } else {
        SPY_RUNNING.store(false, Ordering::Release);
        false
    }
}

fn run_spy_thread() {
    let class_name = wide("Shell_TrayWnd");
    // SAFETY: `GetModuleHandleW(null)` returns the current executable's HINSTANCE.
    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(spy_wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name.as_ptr(),
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: registering a process-local `Shell_TrayWnd` class for our spy.
    let atom = unsafe { RegisterClassExW(&raw const wc) };

    let tc_name = wide("TaskbarCreated");
    // SAFETY: registers the standard shell restart broadcast message.
    let tc_msg = unsafe { RegisterWindowMessageW(tc_name.as_ptr()) };
    TASKBAR_CREATED_MSG.store(tc_msg as usize, Ordering::Relaxed);

    // SAFETY: creates a hidden, non-activating topmost window on this thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        if atom != 0 {
            // SAFETY: unregister class if window creation failed.
            unsafe { UnregisterClassW(class_name.as_ptr(), hinstance) };
        }
        SPY_RUNNING.store(false, Ordering::Release);
        return;
    }

    SPY_HWND.store(hwnd as usize, Ordering::Release);
    if STOP_REQUESTED.load(Ordering::Acquire) {
        // `stop()` raced ahead of `CreateWindowExW`; tear down immediately
        // instead of entering `GetMessageW` and deadlocking `thread.join()`.
        // SAFETY: destroying our own window on its owning thread.
        unsafe { DestroyWindow(hwnd) };
        SPY_HWND.store(0, Ordering::Release);
        if atom != 0 {
            // SAFETY: unregister our class after our window has been destroyed.
            unsafe { UnregisterClassW(class_name.as_ptr(), hinstance) };
        }
        SPY_RUNNING.store(false, Ordering::Release);
        return;
    }
    // Allow `WM_COPYDATA` across integrity levels (UIPI).
    // SAFETY: `hwnd` is our own live window.
    unsafe {
        ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, std::ptr::null_mut());
    }
    mirror_explorer_rect(hwnd);
    install_explorer_hooks();

    // Ask already-running apps to re-register their tray icons through our spy
    // (which forwards every packet to Explorer so Explorer stays in sync).
    broadcast_taskbar_created(tc_msg);
    // Ask once more when the spy has surely settled above Explorer.
    // SAFETY: arming a one-shot timer of our own window.
    unsafe { SetTimer(hwnd, TIMER_REBROADCAST, REBROADCAST_DELAY_MS, None) };

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: standard Win32 message loop for this thread's window.
    unsafe {
        while GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }

    uninstall_explorer_hooks();
    SPY_HWND.store(0, Ordering::Release);
    if atom != 0 {
        // SAFETY: unregister our class after our window has been destroyed.
        unsafe { UnregisterClassW(class_name.as_ptr(), hinstance) };
    }
    SPY_RUNNING.store(false, Ordering::Release);
}

/// Stops the forwarding spy window and waits for its thread to exit cleanly.
pub fn stop() {
    STOP_REQUESTED.store(true, Ordering::Release);
    let hwnd = SPY_HWND.load(Ordering::Acquire);
    if hwnd != 0 {
        // SAFETY: posting our private stop message to our own spy window.
        unsafe {
            PostMessageW(hwnd as HWND, WM_STOP_SPY, 0, 0);
        }
    }
    if let Some(lock) = SPY_THREAD.get()
        && let Some(thread) = lock.lock().unwrap_or_else(PoisonError::into_inner).take()
    {
        let _ = thread.join();
    }
    store()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    SPY_RUNNING.store(false, Ordering::Release);
}

/// Returns whether the live tray spy is currently active.
#[must_use]
pub fn is_running() -> bool {
    SPY_RUNNING.load(Ordering::Acquire) && SPY_HWND.load(Ordering::Acquire) != 0
}

/// Returns a validated snapshot of all currently active, visible live tray
/// icons, pruning any dead/recycled HWNDs or exited processes on demand.
#[must_use]
pub fn snapshot() -> Vec<LiveTrayIcon> {
    let mut guard = store().lock().unwrap_or_else(PoisonError::into_inner);
    guard.prune_invalid(is_live_icon_valid);
    guard.visible_icons()
}

#[cfg(test)]
#[path = "../tests/unit/live_tray_tests.rs"]
mod tests;
