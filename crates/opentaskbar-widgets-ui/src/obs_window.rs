//! Two saved places for OBS Studio's main window, one per button of the OBS
//! flyout ("main monitor" and "second monitor"). Saving records where the
//! window is now: its monitor, its position and size inside that monitor's
//! work area, and whether it is maximized. Placing puts it back there, starting
//! OBS first when it is not running and showing it when it sits in the tray.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use opentaskbar_core::log;

use super::local_store;

const FILE_NAME: &str = "obs_window.json";

/// Which of the two saved places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObsSlot {
    Main,
    Second,
}

impl ObsSlot {
    fn key(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Second => "second",
        }
    }
}

/// A saved place, relative to the work area of the monitor named `monitor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedPlacement {
    /// GDI device name, e.g. `\\.\DISPLAY2`.
    pub monitor: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

impl SavedPlacement {
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "monitor": self.monitor,
            "left": self.left,
            "top": self.top,
            "width": self.width,
            "height": self.height,
            "maximized": self.maximized,
        })
    }

    fn from_json(value: &serde_json::Value) -> Option<Self> {
        let int = |key: &str| value.get(key)?.as_i64().and_then(|v| i32::try_from(v).ok());
        let placement = Self {
            monitor: value.get("monitor")?.as_str()?.to_owned(),
            left: int("left")?,
            top: int("top")?,
            width: int("width")?,
            height: int("height")?,
            maximized: value
                .get("maximized")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        };
        (placement.width > 0 && placement.height > 0).then_some(placement)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Store {
    main: Option<SavedPlacement>,
    second: Option<SavedPlacement>,
    /// Last `obs64.exe` seen running, used to start OBS again.
    exe: Option<String>,
}

impl Store {
    fn slot(&self, slot: ObsSlot) -> Option<&SavedPlacement> {
        match slot {
            ObsSlot::Main => self.main.as_ref(),
            ObsSlot::Second => self.second.as_ref(),
        }
    }

    fn to_json(&self) -> String {
        let mut root = serde_json::Map::new();
        for slot in [ObsSlot::Main, ObsSlot::Second] {
            if let Some(p) = self.slot(slot) {
                root.insert(slot.key().into(), p.to_json());
            }
        }
        if let Some(exe) = &self.exe {
            root.insert("exe".into(), exe.clone().into());
        }
        serde_json::to_string_pretty(&serde_json::Value::Object(root)).unwrap_or_default()
    }

    fn from_json(text: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        let value = value.as_object()?;
        Some(Self {
            main: value.get("main").and_then(SavedPlacement::from_json),
            second: value.get("second").and_then(SavedPlacement::from_json),
            exe: value
                .get("exe")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        })
    }
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut guard = STORE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let store = guard.get_or_insert_with(|| {
        local_store::read(&local_store::data_path(FILE_NAME))
            .and_then(|text| Store::from_json(&text))
            .unwrap_or_default()
    });
    let result = f(store);
    drop(guard);
    result
}

fn save_store(store: &Store) {
    let path = local_store::data_path(FILE_NAME);
    if let Err(error) = local_store::write(&path, &store.to_json()) {
        log::warn(format!("Saving {} failed: {error}", path.display()));
    }
}

/// Whether the slot has a saved place.
pub fn has_saved(slot: ObsSlot) -> bool {
    with_store(|s| s.slot(slot).is_some())
}

/// When a slot was last saved, so its button can say so for a moment.
static LAST_SAVED: Mutex<Option<(ObsSlot, Instant)>> = Mutex::new(None);

/// Whether `slot` was saved within the last two seconds.
pub fn recently_saved(slot: ObsSlot) -> bool {
    LAST_SAVED
        .lock()
        .ok()
        .and_then(|g| *g)
        .is_some_and(|(s, at)| s == slot && at.elapsed() < Duration::from_secs(2))
}

/// Whether OBS's main window exists (shown or in the tray).
pub fn obs_window_exists() -> bool {
    platform::find_main_window().is_some()
}

/// Saves where OBS's main window is now as `slot`. `false` when OBS has no
/// main window to read.
pub fn save_current(slot: ObsSlot) -> bool {
    let Some(window) = platform::find_main_window() else {
        return false;
    };
    let Some(placement) = platform::read_placement(window.hwnd) else {
        return false;
    };
    with_store(|store| {
        match slot {
            ObsSlot::Main => store.main = Some(placement),
            ObsSlot::Second => store.second = Some(placement),
        }
        store.exe = Some(window.exe);
        save_store(store);
    });
    if let Ok(mut last) = LAST_SAVED.lock() {
        *last = Some((slot, Instant::now()));
    }
    true
}

static PLACING: AtomicBool = AtomicBool::new(false);

/// Brings OBS to `slot`'s saved place, starting it first when it is not
/// running. Runs on its own thread: starting OBS takes seconds.
pub fn place(slot: ObsSlot) {
    if PLACING.swap(true, Ordering::AcqRel) {
        return;
    }
    let (placement, exe) = with_store(|s| (s.slot(slot).cloned(), s.exe.clone()));
    let spawned = std::thread::Builder::new()
        .name("obs-window".into())
        .spawn(move || {
            platform::place_obs(slot, placement.as_ref(), exe.as_deref());
            PLACING.store(false, Ordering::Release);
        });
    if let Err(error) = spawned {
        log::warn(format!("Starting the OBS window thread failed: {error}"));
        PLACING.store(false, Ordering::Release);
    }
}

/// Screen rectangle for `placement` inside a work area, shrunk and moved so the
/// window stays wholly on that monitor.
fn fit_into(work: (i32, i32, i32, i32), placement: &SavedPlacement) -> (i32, i32, i32, i32) {
    let (wl, wt, wr, wb) = work;
    let work_w = (wr - wl).max(1);
    let work_h = (wb - wt).max(1);
    let width = placement.width.clamp(1, work_w);
    let height = placement.height.clamp(1, work_h);
    let x = (wl + placement.left).clamp(wl, wr - width);
    let y = (wt + placement.top).clamp(wt, wb - height);
    (x, y, width, height)
}

#[cfg(windows)]
mod platform {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MONITORINFOEXW, MonitorFromWindow,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, EnumWindows, FindWindowExW, GW_OWNER, GetWindow,
        GetWindowPlacement, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, PostMessageW,
        SW_MAXIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow,
        WINDOWPLACEMENT, WM_APP, WM_USER,
    };

    use super::{ObsSlot, SavedPlacement, fit_into};
    use opentaskbar_core::log;

    const MONITORINFOF_PRIMARY: u32 = 1;

    pub(super) struct ObsWindow {
        pub hwnd: HWND,
        pub pid: u32,
        pub visible: bool,
        pub exe: String,
    }

    fn process_path(pid: u32) -> Option<String> {
        let mut buffer = [0u16; 1024];
        // SAFETY: the handle is closed below; the buffer outlives the call.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut len = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &raw mut len) != 0;
            let _ = CloseHandle(process);
            ok.then(|| String::from_utf16_lossy(&buffer[..len as usize]))
        }
    }

    fn is_obs_exe(path: &str) -> bool {
        Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| {
                n.eq_ignore_ascii_case("obs64.exe") || n.eq_ignore_ascii_case("obs.exe")
            })
    }

    fn window_title(hwnd: HWND) -> String {
        // SAFETY: `hwnd` comes from `EnumWindows`; the buffer is sized from the length.
        unsafe {
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return String::new();
            }
            let mut buffer = vec![0u16; len as usize + 1];
            let copied = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
            String::from_utf16_lossy(&buffer[..copied.max(0) as usize])
        }
    }

    unsafe extern "system" fn collect_window(hwnd: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: `lparam` is the `Vec` passed by `find_main_window`.
        let out = unsafe { &mut *(lparam as *mut Vec<HWND>) };
        out.push(hwnd);
        1
    }

    /// OBS's main window: unowned, top-level, titled "OBS <version> - ...",
    /// owned by `obs64.exe`. A shown one wins over one hidden in the tray.
    pub(super) fn find_main_window() -> Option<ObsWindow> {
        let mut windows: Vec<HWND> = Vec::new();
        // SAFETY: the callback only pushes into `windows`, which outlives the call.
        unsafe { EnumWindows(Some(collect_window), &raw mut windows as LPARAM) };
        let mut hidden = None;
        for hwnd in windows {
            // SAFETY: plain queries on a handle `EnumWindows` just returned.
            let unowned = unsafe { GetWindow(hwnd, GW_OWNER) }.is_null();
            if !unowned || !window_title(hwnd).starts_with("OBS ") {
                continue;
            }
            let mut pid = 0u32;
            // SAFETY: as above.
            unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
            let Some(exe) = process_path(pid).filter(|p| is_obs_exe(p)) else {
                continue;
            };
            // SAFETY: as above.
            let visible = unsafe { IsWindowVisible(hwnd) } != 0;
            let window = ObsWindow {
                hwnd,
                pid,
                visible,
                exe,
            };
            if visible {
                return Some(window);
            }
            hidden.get_or_insert(window);
        }
        hidden
    }

    struct Monitor {
        device: String,
        primary: bool,
        work: (i32, i32, i32, i32),
        bounds: (i32, i32, i32, i32),
    }

    fn rect_tuple(r: RECT) -> (i32, i32, i32, i32) {
        (r.left, r.top, r.right, r.bottom)
    }

    fn monitor_info(monitor: HMONITOR) -> Option<Monitor> {
        // SAFETY: `MONITORINFOEXW` starts with `MONITORINFO`; `cbSize` says which it is.
        unsafe {
            let mut info: MONITORINFOEXW = std::mem::zeroed();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) == 0 {
                return None;
            }
            let end = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            Some(Monitor {
                device: String::from_utf16_lossy(&info.szDevice[..end]),
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                work: rect_tuple(info.monitorInfo.rcWork),
                bounds: rect_tuple(info.monitorInfo.rcMonitor),
            })
        }
    }

    unsafe extern "system" fn collect_monitor(
        monitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> i32 {
        // SAFETY: `lparam` is the `Vec` passed by `monitors`.
        let out = unsafe { &mut *(lparam as *mut Vec<Monitor>) };
        if let Some(info) = monitor_info(monitor) {
            out.push(info);
        }
        1
    }

    fn monitors() -> Vec<Monitor> {
        let mut out: Vec<Monitor> = Vec::new();
        // SAFETY: the callback only pushes into `out`, which outlives the call.
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(collect_monitor),
                &raw mut out as LPARAM,
            );
        }
        out
    }

    /// Where the window is now, relative to its monitor's work area.
    pub(super) fn read_placement(hwnd: HWND) -> Option<SavedPlacement> {
        // SAFETY: plain queries on a live window handle.
        unsafe {
            let monitor = monitor_info(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST))?;
            let maximized = IsZoomed(hwnd) != 0;
            let rect = if maximized || IsIconic(hwnd) != 0 {
                // The restored rectangle, in workspace coordinates.
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = size_of::<WINDOWPLACEMENT>() as u32;
                if GetWindowPlacement(hwnd, &raw mut wp) == 0 {
                    return None;
                }
                let dx = monitor.work.0 - monitor.bounds.0;
                let dy = monitor.work.1 - monitor.bounds.1;
                let r = wp.rcNormalPosition;
                (r.left + dx, r.top + dy, r.right + dx, r.bottom + dy)
            } else {
                let mut r: RECT = std::mem::zeroed();
                if GetWindowRect(hwnd, &raw mut r) == 0 {
                    return None;
                }
                rect_tuple(r)
            };
            let placement = SavedPlacement {
                monitor: monitor.device,
                left: rect.0 - monitor.work.0,
                top: rect.1 - monitor.work.1,
                width: rect.2 - rect.0,
                height: rect.3 - rect.1,
                maximized,
            };
            (placement.width > 0 && placement.height > 0).then_some(placement)
        }
    }

    /// The monitor a slot belongs on: the saved one when still connected,
    /// otherwise the primary monitor for "main" and the first other one for
    /// "second".
    fn target_monitor(slot: ObsSlot, saved: Option<&SavedPlacement>) -> Option<Monitor> {
        let mut all = monitors();
        if let Some(saved) = saved
            && let Some(i) = all.iter().position(|m| m.device == saved.monitor)
        {
            return Some(all.swap_remove(i));
        }
        let want_primary = slot == ObsSlot::Main;
        let i = all
            .iter()
            .position(|m| m.primary == want_primary)
            .or_else(|| all.iter().position(|m| m.primary))
            .or(if all.is_empty() { None } else { Some(0) })?;
        Some(all.swap_remove(i))
    }

    /// OBS's install from its installer's registry key, else the default folder.
    fn installed_exe() -> Option<String> {
        use windows_sys::Win32::System::Registry::{
            HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
        };
        let key: Vec<u16> = "SOFTWARE\\OBS Studio\0".encode_utf16().collect();
        let mut buffer = [0u16; 520];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: the key is NUL-terminated; `size` is the buffer's byte length.
        let found = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                std::ptr::null(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &raw mut size,
            )
        } == 0;
        let mut candidates = Vec::new();
        if found {
            let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            let dir = String::from_utf16_lossy(&buffer[..end]);
            candidates.push(Path::new(&dir).join("bin\\64bit\\obs64.exe"));
        }
        for var in ["ProgramFiles", "ProgramW6432"] {
            if let Ok(dir) = std::env::var(var) {
                candidates.push(Path::new(&dir).join("obs-studio\\bin\\64bit\\obs64.exe"));
            }
        }
        candidates
            .into_iter()
            .find(|p| p.is_file())
            .map(|p| p.to_string_lossy().into_owned())
    }

    /// Starts OBS from its own folder: it looks for its data next to the
    /// working directory and refuses to start from anywhere else.
    fn launch(exe: &str) -> bool {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let Some(dir) = Path::new(exe).parent() else {
            return false;
        };
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let verb = wide("open");
        let file = wide(exe);
        let dir = wide(&dir.to_string_lossy());
        // SAFETY: every string is NUL-terminated and outlives the call.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                dir.as_ptr(),
                SW_SHOWNORMAL,
            )
        };
        result as isize > 32
    }

    fn wait_for_shown_window(timeout: Duration) -> Option<super::platform::ObsWindow> {
        let start = Instant::now();
        loop {
            if let Some(w) = find_main_window().filter(|w| w.visible) {
                return Some(w);
            }
            if start.elapsed() >= timeout {
                return None;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Un-hides OBS the way a click on its tray icon would: posts Qt's own tray
    /// callback to the receiver window of the process `pid`.
    fn activate_qt_tray_icon(pid: u32) -> bool {
        /// Qt's `MYWM_NOTIFYICON` tray callback message.
        const QT_TRAY_CALLBACK_MESSAGE: u32 = WM_APP + 101;
        /// `NIN_SELECT`: a primary click on a `NOTIFYICON_VERSION_4` tray icon.
        const NIN_SELECT: isize = WM_USER as isize;
        let title: Vec<u16> = "QTrayIconMessageWindow\0".encode_utf16().collect();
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
            unsafe { GetWindowThreadProcessId(after, &raw mut owner_pid) };
            if owner_pid != pid {
                continue;
            }
            // SAFETY: plain message post to a window of the verified process; the
            // foreground grant lets the app raise the window it is about to show.
            return unsafe {
                AllowSetForegroundWindow(pid);
                PostMessageW(after, QT_TRAY_CALLBACK_MESSAGE, 0, NIN_SELECT) != 0
            };
        }
    }

    pub(super) fn place_obs(slot: ObsSlot, saved: Option<&SavedPlacement>, exe: Option<&str>) {
        let window = match find_main_window() {
            Some(w) if w.visible => w,
            Some(w) => {
                // In the tray: Qt only repaints a window it un-hides itself.
                activate_qt_tray_icon(w.pid);
                match wait_for_shown_window(Duration::from_secs(4)) {
                    Some(w) => w,
                    None => return,
                }
            }
            None => {
                let exe = exe
                    .filter(|p| Path::new(p).is_file())
                    .map(str::to_owned)
                    .or_else(installed_exe);
                let Some(exe) = exe else {
                    log::warn("OBS window: obs64.exe not found, cannot start OBS.");
                    return;
                };
                if !launch(&exe) {
                    log::warn(format!("OBS window: starting {exe} failed."));
                    return;
                }
                let Some(w) = wait_for_shown_window(Duration::from_secs(45)) else {
                    return;
                };
                // OBS restores its own last geometry right after showing.
                std::thread::sleep(Duration::from_millis(900));
                w
            }
        };
        move_window(window.hwnd, slot, saved);
        opentaskbar_shell::tracker::activate_window(window.hwnd as usize);
    }

    fn move_window(hwnd: HWND, slot: ObsSlot, saved: Option<&SavedPlacement>) {
        let Some(monitor) = target_monitor(slot, saved) else {
            return;
        };
        // SAFETY: plain window calls on a live handle of another process.
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            if IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            let placement = if let Some(p) = saved {
                p.clone()
            } else {
                // Nothing saved yet: keep the size, centre it on that monitor.
                let mut r: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &raw mut r);
                let (wl, wt, wr, wb) = monitor.work;
                let width = (r.right - r.left).max(1);
                let height = (r.bottom - r.top).max(1);
                SavedPlacement {
                    monitor: monitor.device.clone(),
                    left: ((wr - wl) - width) / 2,
                    top: ((wb - wt) - height) / 2,
                    width,
                    height,
                    maximized: false,
                }
            };
            let (x, y, w, h) = fit_into(monitor.work, &placement);
            // Twice: crossing to a monitor of another scale makes OBS resize
            // itself for the new DPI after the first move.
            for _ in 0..2 {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                std::thread::sleep(Duration::from_millis(60));
            }
            if placement.maximized {
                ShowWindow(hwnd, SW_MAXIMIZE);
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{ObsSlot, SavedPlacement};

    pub(super) struct ObsWindow {
        pub hwnd: usize,
        pub exe: String,
    }

    pub(super) fn find_main_window() -> Option<ObsWindow> {
        None
    }

    pub(super) fn read_placement(_hwnd: usize) -> Option<SavedPlacement> {
        None
    }

    pub(super) fn place_obs(_slot: ObsSlot, _saved: Option<&SavedPlacement>, _exe: Option<&str>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(left: i32, top: i32, width: i32, height: i32) -> SavedPlacement {
        SavedPlacement {
            monitor: r"\\.\DISPLAY2".into(),
            left,
            top,
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn store_round_trips_through_json() {
        let store = Store {
            main: Some(placement(10, 20, 800, 600)),
            second: Some(SavedPlacement {
                maximized: true,
                ..placement(-5, 0, 1920, 1040)
            }),
            exe: Some(r"C:\Program Files\obs-studio\bin\64bit\obs64.exe".into()),
        };
        assert_eq!(Store::from_json(&store.to_json()), Some(store));
    }

    #[test]
    fn broken_slot_is_dropped_not_the_file() {
        let text = r#"{"main":{"monitor":"x","left":0,"top":0,"width":0,"height":5},
            "second":{"monitor":"y","left":1,"top":2,"width":3,"height":4}}"#;
        let store = Store::from_json(text).unwrap();
        assert_eq!(store.main, None);
        assert_eq!(store.second.unwrap().monitor, "y");
    }

    #[test]
    fn fit_keeps_the_window_on_its_monitor() {
        let work = (1920, 0, 3840, 1040);
        assert_eq!(
            fit_into(work, &placement(100, 50, 800, 600)),
            (2020, 50, 800, 600)
        );
        // Too big and partly off-screen: shrunk to the work area and pulled in.
        assert_eq!(
            fit_into(work, &placement(-300, 900, 2500, 600)),
            (1920, 440, 1920, 600)
        );
    }
}
