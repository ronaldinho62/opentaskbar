//! Store-safe forwarding of a user-initiated tray right-click to Explorer's
//! real notification area through Microsoft UI Automation.
//!
//! This path needs no `Shell_NotifyIcon` observer, so it is the tray menu route
//! for Microsoft Store builds (where `live_tray`'s `Shell_TrayWnd` spy is
//! compiled out) and a fallback in community builds when `live_tray` holds no
//! registration for an app. It never creates windows, intercepts messages,
//! reads another process's memory or changes UIPI message filters.
//!
//! 1. Explorer's tray hosts are located read-only: the primary `Shell_TrayWnd`
//!    (verified to belong to `explorer.exe` and to be visible), its classic
//!    `TrayNotifyWnd` child, and an *open* overflow flyout
//!    (`TopLevelWindowForOverflowXamlIsland` on Windows 11,
//!    `NotifyIconOverflowWindow` on Windows 10).
//! 2. One cached `FindAll` per host lists the tray buttons. Windows 11 XAML
//!    hosts contribute only `SystemTray.*` buttons (never taskbar app buttons);
//!    classic hosts contribute their toolbar buttons.
//! 3. A button is chosen only when it is the *unique* best match for the app's
//!    tooltip, display name or executable stem, so an ambiguous tray never
//!    receives a click meant for another icon.
//! 4. The click is forwarded only when the button is on screen:
//!    - XAML buttons get `IUIAutomationElement3::ShowContextMenu`, the same
//!      route as the keyboard context-menu key. Synthesized `WM_RBUTTON*`
//!      messages are not used there: XAML islands take pointer input through
//!      their `InputSite` window, and a posted click on `Shell_TrayWnd` itself
//!      could open the taskbar's own menu instead of the icon's.
//!    - Classic `ToolbarWindow32` buttons get a targeted
//!      `WM_RBUTTONDOWN`/`WM_RBUTTONUP` pair in the toolbar's client
//!      coordinates, which the Win32 toolbar hit-tests like a real click.
//!
//! A hidden taskbar, a closed overflow flyout, an off-screen or empty button
//! rectangle, or a missing match returns a non-forwarded outcome so the
//! caller's framework callbacks and Dock fallback menu can run. If UIA times
//! out before dispatch starts, the worker is cancelled before fallback; if
//! dispatch already started, the caller suppresses its fallback to avoid a
//! second menu. All UIA work happens on a short-lived MTA worker bounded by
//! [`FORWARD_TIMEOUT`], so a hung Explorer can never freeze the dock.
#![cfg(windows)]

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use windows::Win32::Foundation::HWND as WinHwnd;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationElement3,
    TreeScope_Descendants, UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId,
    UIA_ClassNamePropertyId, UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId,
    UIA_NamePropertyId,
};
use windows::core::Interface;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, MONITOR_DEFAULTTONULL, MonitorFromPoint};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumChildWindows, FindWindowExW, GetClassNameW, GetClientRect,
    GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use crate::com::ComApartment;
use crate::live_tray::process_image_path;
use crate::win32_helpers::{pt_in_rect, wide};

/// Upper bound the caller waits for the UIA worker before falling back.
pub const FORWARD_TIMEOUT: Duration = Duration::from_millis(2_500);
/// UIA connection/transaction timeout, kept below [`FORWARD_TIMEOUT`].
const UIA_TIMEOUT_MS: u32 = 1_500;
/// Labels shorter than this are too generic to identify a tray icon.
const MIN_KEY_CHARS: usize = 3;
/// `MK_RBUTTON` key-state flag for the synthesized `WM_RBUTTONDOWN`.
const MK_RBUTTON: usize = 0x0002;

const TASKBAR_CLASS: &str = "Shell_TrayWnd";
const TRAY_NOTIFY_CLASS: &str = "TrayNotifyWnd";
const XAML_OVERFLOW_CLASS: &str = "TopLevelWindowForOverflowXamlIsland";
const CLASSIC_OVERFLOW_CLASS: &str = "NotifyIconOverflowWindow";
const TOOLBAR_CLASS: &str = "ToolbarWindow32";
/// Class prefix of Windows 11 XAML notification-area buttons
/// (`SystemTray.NormalButton` and friends).
const XAML_TRAY_BUTTON_PREFIX: &str = "SystemTray.";

/// Identity hints of the tray icon whose Explorer button should be right-clicked.
#[derive(Clone, Copy, Debug)]
pub struct ExplorerTrayTarget<'a> {
    /// Current or registered tooltip text.
    pub tooltip: Option<&'a str>,
    /// Stable display name (PE description or file stem).
    pub name: &'a str,
    /// Executable path; its file stem is a secondary match key.
    pub exe_path: &'a str,
    /// Owning process, granted foreground rights for its popup menu (`0` if unknown).
    pub pid: u32,
}

/// Outcome of [`forward_explorer_tray_context_menu`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplorerTrayForward {
    /// Explorer received a UIA `ShowContextMenu` request for the matched XAML button.
    MenuRequested,
    /// A classic tray toolbar received a targeted right-click on the matched button.
    ClickPosted,
    /// The matched target began handling the request before the wait expired.
    /// The caller must keep the flyout and must not open a competing fallback.
    DispatchPending,
    /// No unique, on-screen Explorer tray button matched the target.
    NotFound,
    /// Explorer's tray or UI Automation was unavailable, or the request timed out.
    Unavailable,
}

impl ExplorerTrayForward {
    /// Whether Explorer took over the right-click (callers must not open a second menu).
    #[must_use]
    pub fn is_forwarded(self) -> bool {
        matches!(
            self,
            Self::MenuRequested | Self::ClickPosted | Self::DispatchPending
        )
    }
}

const FORWARD_PENDING: u8 = 0;
const FORWARD_CANCELLED: u8 = 1;
const FORWARD_DISPATCHING: u8 = 2;

fn begin_forward_dispatch(state: &AtomicU8) -> bool {
    state
        .compare_exchange(
            FORWARD_PENDING,
            FORWARD_DISPATCHING,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_ok()
}

fn cancel_forward_or_detect_dispatch(state: &AtomicU8) -> bool {
    match state.compare_exchange(
        FORWARD_PENDING,
        FORWARD_CANCELLED,
        Ordering::AcqRel,
        Ordering::Acquire,
    ) {
        Ok(_) => false,
        Err(FORWARD_DISPATCHING) => true,
        Err(_) => false,
    }
}

/// UI framework of an Explorer tray host window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrayHostKind {
    /// Windows 11 22H2+ XAML island taskbar or overflow flyout.
    Xaml,
    /// Win32 `ToolbarWindow32` notification area (Windows 10 / 11 21H2).
    Classic,
}

impl TrayHostKind {
    /// Whether a UIA button with `class_name` under this host is a notification icon.
    fn accepts_button(self, class_name: &str) -> bool {
        let xaml_tray_button = class_name.starts_with(XAML_TRAY_BUTTON_PREFIX);
        match self {
            Self::Xaml => xaml_tray_button,
            Self::Classic => !xaml_tray_button,
        }
    }
}

/// Strength of a label match; higher variants win.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum MatchRank {
    /// The button's first line starts with a name key at a word boundary
    /// (`"Steam - Online"` for `steam`).
    Prefix,
    /// The button's first line (or full label) equals a name key.
    Name,
    /// The full button label equals the app's tooltip.
    Tooltip,
}

/// Normalized match keys derived from an [`ExplorerTrayTarget`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct MatchKeys {
    tooltip: Option<String>,
    names: Vec<String>,
}

impl MatchKeys {
    fn new(target: &ExplorerTrayTarget<'_>) -> Self {
        let tooltip = target
            .tooltip
            .map(normalize_label)
            .filter(|key| is_specific(key));
        let stem = Path::new(target.exe_path)
            .file_stem()
            .and_then(OsStr::to_str)
            .unwrap_or_default();
        let mut names = Vec::new();
        for raw in [target.name, stem] {
            let key = normalize_label(raw);
            if is_specific(&key) && !names.contains(&key) {
                names.push(key);
            }
        }
        Self { tooltip, names }
    }

    fn is_empty(&self) -> bool {
        self.tooltip.is_none() && self.names.is_empty()
    }

    fn rank(&self, button_label: &str) -> Option<MatchRank> {
        let full = normalize_label(button_label);
        if full.is_empty() {
            return None;
        }
        if self.tooltip.as_deref() == Some(full.as_str()) {
            return Some(MatchRank::Tooltip);
        }
        let head = normalize_label(first_line(button_label));
        if self.names.iter().any(|key| *key == head || *key == full) {
            return Some(MatchRank::Name);
        }
        self.names
            .iter()
            .any(|key| starts_with_word(&head, key))
            .then_some(MatchRank::Prefix)
    }
}

fn is_specific(key: &str) -> bool {
    key.chars().count() >= MIN_KEY_CHARS
}

/// Case-folded label with all whitespace runs (including newlines) collapsed.
fn normalize_label(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

fn starts_with_word(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix)
        .and_then(|rest| rest.chars().next())
        .is_some_and(|next| !next.is_alphanumeric())
}

/// Index of the single best-ranked candidate; `None` when nothing matched or
/// the best rank is shared (ambiguous tray, never guess).
fn select_unique_match(ranks: &[Option<MatchRank>]) -> Option<usize> {
    let best = ranks.iter().flatten().max()?;
    let mut hits = ranks
        .iter()
        .enumerate()
        .filter(|(_, rank)| rank.as_ref() == Some(best));
    let (index, _) = hits.next()?;
    hits.next().is_none().then_some(index)
}

/// Pure snapshot of one Explorer tray button read through UIA.
struct TrayButton {
    label: String,
    rect: RECT,
    offscreen: bool,
    kind: TrayHostKind,
}

impl TrayButton {
    /// Screen centre of a visible, non-empty button; `None` for hidden buttons
    /// (collapsed overflow, auto-hidden or `SW_HIDE` taskbar).
    fn visible_center(&self) -> Option<POINT> {
        if self.offscreen {
            return None;
        }
        rect_center(self.rect)
    }
}

fn rect_center(rect: RECT) -> Option<POINT> {
    let width = rect.right.checked_sub(rect.left)?;
    let height = rect.bottom.checked_sub(rect.top)?;
    (width > 0 && height > 0).then_some(POINT {
        x: rect.left + width / 2,
        y: rect.top + height / 2,
    })
}

/// Converts a screen point to client coordinates of a host whose client area
/// covers `client_on_screen`; `None` when the point lies outside that host.
fn screen_to_client(point: POINT, client_on_screen: RECT) -> Option<POINT> {
    pt_in_rect(&client_on_screen, point.x, point.y).then_some(POINT {
        x: point.x - client_on_screen.left,
        y: point.y - client_on_screen.top,
    })
}

/// `MAKELPARAM(x, y)` for client-coordinate mouse messages.
fn pack_client_lparam(point: POINT) -> LPARAM {
    let x = usize::from(point.x as i16 as u16);
    let y = usize::from(point.y as i16 as u16);
    ((y << 16) | x) as LPARAM
}

/// An Explorer window that hosts notification-area buttons.
#[derive(Clone, Copy, Debug)]
struct TrayHost {
    hwnd: usize,
    kind: TrayHostKind,
}

/// Read-only discovery result for Explorer's notification area.
#[derive(Default)]
struct ExplorerTray {
    pid: u32,
    hosts: Vec<TrayHost>,
    /// Classic `ToolbarWindow32` hosts eligible for a targeted right-click.
    toolbars: Vec<usize>,
}

fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: bounded UTF-16 buffer with its explicit length.
    let length = unsafe { GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    usize::try_from(length).map_or_else(
        |_| String::new(),
        |length| String::from_utf16_lossy(&buffer[..length]),
    )
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: Win32 validates the handle; `pid` is a valid out parameter.
    unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    pid
}

fn is_visible(hwnd: HWND) -> bool {
    // SAFETY: read-only visibility query; Win32 validates the handle.
    unsafe { IsWindowVisible(hwnd) != 0 }
}

fn is_explorer_process(pid: u32) -> bool {
    Path::new(&process_image_path(pid))
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
}

/// First window of `class` under `parent` (top-level when null) that
/// belongs to `pid`, optionally requiring visibility.
fn find_owned_window(parent: HWND, class: &str, pid: u32, require_visible: bool) -> Option<HWND> {
    let class = wide(class);
    let mut candidate: HWND = std::ptr::null_mut();
    loop {
        // SAFETY: NUL-terminated class name; `candidate` continues the search.
        candidate = unsafe { FindWindowExW(parent, candidate, class.as_ptr(), std::ptr::null()) };
        if candidate.is_null() {
            return None;
        }
        if window_pid(candidate) == pid && (!require_visible || is_visible(candidate)) {
            return Some(candidate);
        }
    }
}

fn collect_toolbars(parent: HWND, out: &mut Vec<usize>) {
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: `lparam` points at the caller's Vec for this synchronous enumeration.
        let out = unsafe { &mut *(lparam as *mut Vec<usize>) };
        if class_name(hwnd) == TOOLBAR_CLASS {
            out.push(hwnd as usize);
        }
        1
    }
    // SAFETY: synchronous enumeration; `out` outlives the callback.
    unsafe { EnumChildWindows(parent, Some(visit), std::ptr::from_mut(out) as LPARAM) };
}

/// Explorer's primary taskbar as `(hwnd, pid)`. Other processes (such as a
/// community build's `live_tray` observer) may own a window of the same class,
/// so every candidate must belong to `explorer.exe`.
fn find_explorer_taskbar() -> Option<(HWND, u32)> {
    let class = wide(TASKBAR_CLASS);
    let own_pid = std::process::id();
    let mut candidate: HWND = std::ptr::null_mut();
    loop {
        // SAFETY: NUL-terminated class name; `candidate` continues the search.
        candidate = unsafe {
            FindWindowExW(
                std::ptr::null_mut(),
                candidate,
                class.as_ptr(),
                std::ptr::null(),
            )
        };
        if candidate.is_null() {
            return None;
        }
        let pid = window_pid(candidate);
        if pid != 0 && pid != own_pid && is_explorer_process(pid) {
            return Some((candidate, pid));
        }
    }
}

fn discover_explorer_tray() -> Option<ExplorerTray> {
    let (taskbar_hwnd, pid) = find_explorer_taskbar()?;
    let mut tray = ExplorerTray {
        pid,
        ..ExplorerTray::default()
    };
    // Include Explorer's primary taskbar even when taskbar replacement hides it
    // via `SW_HIDE`: UIA still exposes the tray buttons and invokes their native
    // context menus.
    tray.hosts.push(TrayHost {
        hwnd: taskbar_hwnd as usize,
        kind: TrayHostKind::Xaml,
    });
    if let Some(notify) = find_owned_window(taskbar_hwnd, TRAY_NOTIFY_CLASS, pid, false) {
        tray.hosts.push(TrayHost {
            hwnd: notify as usize,
            kind: TrayHostKind::Classic,
        });
        collect_toolbars(notify, &mut tray.toolbars);
    }
    for (class, kind, require_visible) in [
        (XAML_OVERFLOW_CLASS, TrayHostKind::Xaml, false),
        (CLASSIC_OVERFLOW_CLASS, TrayHostKind::Classic, true),
    ] {
        if let Some(hwnd) = find_owned_window(std::ptr::null_mut(), class, pid, require_visible) {
            tray.hosts.push(TrayHost {
                hwnd: hwnd as usize,
                kind,
            });
            if kind == TrayHostKind::Classic {
                collect_toolbars(hwnd, &mut tray.toolbars);
            }
        }
    }
    (!tray.hosts.is_empty()).then_some(tray)
}

/// Lists the notification-area buttons of every host with one cached UIA
/// `FindAll` per host (a single cross-process round trip each).
fn collect_buttons(
    automation: &IUIAutomation,
    hosts: &[TrayHost],
) -> Option<Vec<(IUIAutomationElement, TrayButton)>> {
    // SAFETY: every call below is a UIA COM call on this thread's apartment;
    // all returned interfaces are owned locally and released on drop.
    unsafe {
        let cache = automation.CreateCacheRequest().ok()?;
        for property in [
            UIA_NamePropertyId,
            UIA_ClassNamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsOffscreenPropertyId,
        ] {
            cache.AddProperty(property).ok()?;
        }
        let condition = automation.CreateTrueCondition().ok()?;
        let mut buttons = Vec::new();
        for host in hosts {
            let Ok(root) = automation.ElementFromHandle(WinHwnd(host.hwnd as *mut _)) else {
                continue;
            };
            let Ok(found) = root.FindAllBuildCache(TreeScope_Descendants, &condition, &cache)
            else {
                continue;
            };
            for index in 0..found.Length().unwrap_or(0) {
                let Ok(element) = found.GetElement(index) else {
                    continue;
                };
                if element.CachedControlType().ok() != Some(UIA_ButtonControlTypeId) {
                    continue;
                }
                let class = element
                    .CachedClassName()
                    .map(|name| name.to_string())
                    .unwrap_or_default();
                if !host.kind.accepts_button(&class) {
                    continue;
                }
                let Ok(rect) = element.CachedBoundingRectangle() else {
                    continue;
                };
                let button = TrayButton {
                    label: element
                        .CachedName()
                        .map(|name| name.to_string())
                        .unwrap_or_default(),
                    rect: RECT {
                        left: rect.left,
                        top: rect.top,
                        right: rect.right,
                        bottom: rect.bottom,
                    },
                    offscreen: element
                        .CachedIsOffscreen()
                        .map_or(true, windows::core::BOOL::as_bool),
                    kind: host.kind,
                };
                buttons.push((element, button));
            }
        }
        Some(buttons)
    }
}

fn is_on_a_monitor(point: POINT) -> bool {
    // SAFETY: pure monitor lookup by value.
    !unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) }.is_null()
}

fn request_context_menu(element: &IUIAutomationElement) -> ExplorerTrayForward {
    let Ok(element) = element.cast::<IUIAutomationElement3>() else {
        return ExplorerTrayForward::Unavailable;
    };
    // SAFETY: UIA call on a live element owned by this apartment.
    if unsafe { element.ShowContextMenu() }.is_ok() {
        ExplorerTrayForward::MenuRequested
    } else {
        ExplorerTrayForward::Unavailable
    }
}

fn client_rect_on_screen(hwnd: HWND) -> Option<RECT> {
    let mut client = RECT::default();
    let mut origin = POINT { x: 0, y: 0 };
    // SAFETY: valid out parameters; Win32 validates the handle.
    let ok = unsafe {
        GetClientRect(hwnd, &raw mut client) != 0 && ClientToScreen(hwnd, &raw mut origin) != 0
    };
    ok.then_some(RECT {
        left: origin.x,
        top: origin.y,
        right: origin.x + client.right,
        bottom: origin.y + client.bottom,
    })
}

fn post_toolbar_right_click(toolbars: &[usize], center: POINT) -> ExplorerTrayForward {
    for &toolbar in toolbars {
        let toolbar = toolbar as HWND;
        let Some(local) =
            client_rect_on_screen(toolbar).and_then(|rect| screen_to_client(center, rect))
        else {
            continue;
        };
        let lparam = pack_client_lparam(local);
        // SAFETY: plain same-integrity message posts to Explorer's verified
        // tray toolbar; no pointers cross the process boundary.
        let posted = unsafe {
            PostMessageW(toolbar, WM_RBUTTONDOWN, MK_RBUTTON, lparam) != 0
                && PostMessageW(toolbar, WM_RBUTTONUP, 0, lparam) != 0
        };
        return if posted {
            ExplorerTrayForward::ClickPosted
        } else {
            ExplorerTrayForward::Unavailable
        };
    }
    ExplorerTrayForward::Unavailable
}

/// Picks a unique best-ranked button, preferring Windows 11 XAML buttons over
/// legacy Classic toolbar buttons so a duplicate hidden `ToolbarWindow32` entry
/// cannot tie with and suppress the live XAML button.
fn select_preferred_button<'a>(
    buttons: impl IntoIterator<Item = &'a TrayButton>,
    keys: &MatchKeys,
) -> Option<usize> {
    let items: Vec<&TrayButton> = buttons.into_iter().collect();
    let xaml_ranks: Vec<_> = items
        .iter()
        .map(|button| {
            (button.kind == TrayHostKind::Xaml)
                .then(|| keys.rank(&button.label))
                .flatten()
        })
        .collect();
    if let Some(index) = select_unique_match(&xaml_ranks) {
        return Some(index);
    }
    let classic_ranks: Vec<_> = items
        .iter()
        .map(|button| {
            (button.kind == TrayHostKind::Classic)
                .then(|| keys.rank(&button.label))
                .flatten()
        })
        .collect();
    select_unique_match(&classic_ranks)
}

fn find_and_forward(
    tray: &ExplorerTray,
    keys: &MatchKeys,
    target_pid: u32,
    dispatch_state: &AtomicU8,
) -> ExplorerTrayForward {
    let Some(_apartment) = ComApartment::mta() else {
        return ExplorerTrayForward::Unavailable;
    };
    // SAFETY: COM is initialized on this worker thread by `_apartment`.
    let automation: windows::core::Result<IUIAutomation> =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) };
    let Ok(automation) = automation else {
        return ExplorerTrayForward::Unavailable;
    };
    if let Ok(bounded) = automation.cast::<IUIAutomation2>() {
        // SAFETY: plain UIA client configuration calls. Failure keeps the
        // default timeouts, which the caller's own deadline still bounds.
        unsafe {
            let _: windows::core::Result<()> = bounded.SetConnectionTimeout(UIA_TIMEOUT_MS);
            let _: windows::core::Result<()> = bounded.SetTransactionTimeout(UIA_TIMEOUT_MS);
        }
    }
    let Some(buttons) = collect_buttons(&automation, &tray.hosts) else {
        return ExplorerTrayForward::Unavailable;
    };
    let Some((element, button)) =
        select_preferred_button(buttons.iter().map(|(_, button)| button), keys)
            .and_then(|index| buttons.get(index))
    else {
        return ExplorerTrayForward::NotFound;
    };
    // XAML buttons invoke `IUIAutomationElement3::ShowContextMenu` directly and
    // do not need an on-screen click point (important when `Shell_TrayWnd` is
    // hidden via `SW_HIDE` and UIA marks its buttons as offscreen). Only
    // Classic `ToolbarWindow32` hosts require screen-to-client coordinates.
    let classic_center = match button.kind {
        TrayHostKind::Xaml => None,
        TrayHostKind::Classic => {
            let Some(center) = button
                .visible_center()
                .filter(|point| is_on_a_monitor(*point))
            else {
                return ExplorerTrayForward::NotFound;
            };
            Some(center)
        }
    };
    if dispatch_state.load(Ordering::Acquire) != FORWARD_PENDING {
        return ExplorerTrayForward::Unavailable;
    }
    // Explorer forwards the click to the app, which then opens its popup menu;
    // both need the foreground right the user's click gave this process.
    // SAFETY: grants foreground permission to the verified Explorer process
    // and the target app only.
    if !begin_forward_dispatch(dispatch_state) {
        return ExplorerTrayForward::Unavailable;
    }
    unsafe {
        AllowSetForegroundWindow(tray.pid);
        if target_pid != 0 {
            AllowSetForegroundWindow(target_pid);
        }
    }
    match button.kind {
        TrayHostKind::Xaml => request_context_menu(element),
        TrayHostKind::Classic => {
            let Some(center) = classic_center else {
                return ExplorerTrayForward::NotFound;
            };
            post_toolbar_right_click(&tray.toolbars, center)
        }
    }
}

/// Forwards a user-initiated right-click on a Dock tray row to the matching
/// button in Explorer's real notification area, so the app opens its own tray
/// menu exactly as for a click on the Windows taskbar.
///
/// Blocks for at most [`FORWARD_TIMEOUT`]. Anything but a forwarded outcome
/// means the caller should continue with its own fallbacks.
pub fn forward_explorer_tray_context_menu(target: &ExplorerTrayTarget<'_>) -> ExplorerTrayForward {
    let keys = MatchKeys::new(target);
    if keys.is_empty() {
        return ExplorerTrayForward::NotFound;
    }
    let Some(tray) = discover_explorer_tray() else {
        return ExplorerTrayForward::Unavailable;
    };
    let dispatch_state = Arc::new(AtomicU8::new(FORWARD_PENDING));
    let worker_dispatch_state = Arc::clone(&dispatch_state);
    let target_pid = target.pid;
    let (sender, receiver) = mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("opentaskbar-explorer-tray".to_owned())
        .spawn(move || {
            let outcome = find_and_forward(&tray, &keys, target_pid, &worker_dispatch_state);
            // The caller may have stopped waiting; a closed channel is expected then.
            let _: Result<(), _> = sender.send(outcome);
        });
    if spawned.is_err() {
        return ExplorerTrayForward::Unavailable;
    }
    match receiver.recv_timeout(FORWARD_TIMEOUT) {
        Ok(outcome) => outcome,
        Err(_) if cancel_forward_or_detect_dispatch(&dispatch_state) => {
            ExplorerTrayForward::DispatchPending
        }
        Err(_) => ExplorerTrayForward::Unavailable,
    }
}

#[cfg(test)]
#[path = "../tests/unit/explorer_tray_tests.rs"]
mod tests;
