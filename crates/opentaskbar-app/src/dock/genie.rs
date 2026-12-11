//! Draws a disposable snapshot around the existing Win32 window action.

mod gpu;

use super::{DockEdge, DockState, effective_edge, layout};
use gpu::{Capture, Gpu, Overlay, Snapshot};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, TryRecvError, channel},
};
use std::time::{Duration, Instant};
use windows::Graphics::Capture::GraphicsCaptureSession;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
    DXGI_ERROR_DRIVER_INTERNAL_ERROR,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::{
    Foundation::RECT as RawRect,
    Graphics::Dwm::{
        DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED, DwmGetWindowAttribute,
        DwmSetWindowAttribute,
    },
    UI::WindowsAndMessaging::{
        GA_ROOTOWNER, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowDisplayAffinity,
        GetWindowPlacement, GetWindowThreadProcessId, IsIconic, SW_MINIMIZE, SW_SHOWMAXIMIZED,
        ShowWindow, WDA_NONE, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
    },
};

/// Budget for cold/warm snapshot capture before falling back to a plain minimize.
/// Warm captures finish in 15–40 ms; 450 ms accommodates cold WinRT WGC startup
/// and automatic fallback from window capture to monitor crop.
const PREPARE_LIMIT: Duration = Duration::from_millis(450);
/// If `CreateForWindow` succeeds but yields no frame within this budget, fall
/// back to monitor-crop capture for the remainder of `PREPARE_LIMIT`.
const WINDOW_CAPTURE_FALLBACK: Duration = Duration::from_millis(140);
/// Grace window for cross-process `ShowWindow(SW_MINIMIZE)` to flip `IsIconic`.
const MINIMIZE_SETTLE: Duration = Duration::from_millis(180);
/// Grace window for a `WM_CLOSE`d window to actually destroy itself before a
/// close genie is treated as refused (save prompts and slow shutdowns land
/// here; the overlay only animates once the window is really gone).
const CLOSE_SETTLE_LIMIT: Duration = Duration::from_millis(700);
/// Safety upper bound for the post-restore VSync handoff so a window that
/// refuses to un-minimize can never strand the overlay or DWM suppression.
const RESTORE_HANDOFF_LIMIT: Duration = Duration::from_millis(120);
/// Number of VSync ticks to wait after `!IsIconic` so DWM composites the
/// restored window underneath the unwarped overlay before teardown.
const RESTORE_HANDOFF_VSYNC_FRAMES: u8 = 1;
const TRAVEL: Duration = Duration::from_millis(360);
/// How long a minimized window's snapshot can be reused for the restore genie.
const SNAPSHOT_LIFETIME: Duration = Duration::from_mins(5);
/// Keep snapshots for several windows so minimizing/restoring multiple apps in
/// a row does not evict the one the user restores next.
const SNAPSHOT_CACHE_MAX: usize = 8;
/// Cap concurrent capture threads so a cancelled worker finishing `pool.Close()`
/// never blocks the next click, while still bounding worker count under rapid clicks.
const CAPTURE_WORKERS_MAX: usize = 2;
/// Reclaim a capture slot if a WinRT WGC call wedges longer than this so stuck
/// workers can never disable Genie until restart.
const CAPTURE_STALE_LIMIT: Duration = Duration::from_secs(3);
/// Backoff before retrying a failed GPU renderer init.
const RENDERER_RETRY_BACKOFF: Duration = Duration::from_secs(3);
/// Longer budget before treating an in-progress cold GPU/shader init as stuck,
/// so a busy boot never clobbers a still-compiling `genie-renderer` thread.
const RENDERER_PREPARING_TIMEOUT: Duration = Duration::from_secs(12);
static CAPTURE_SLOTS: Mutex<CaptureSlots> = Mutex::new(CaptureSlots::new());
static RENDERER: Mutex<Renderer> = Mutex::new(Renderer::Disabled);
/// Last renderer preparation attempt, used to retry a failed or stuck init.
static RENDERER_LAST_ATTEMPT: Mutex<Option<Instant>> = Mutex::new(None);

fn foreground_hwnd() -> usize {
    // SAFETY: GetForegroundWindow takes no input pointers.
    unsafe { GetForegroundWindow() as usize }
}

fn is_own_process_window(hwnd: usize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let mut pid = 0u32;
    // SAFETY: Win32 validates the handle and writes into a local PID.
    let thread = unsafe { GetWindowThreadProcessId(hwnd as _, &raw mut pid) };
    thread != 0 && pid == std::process::id()
}

fn root_owner_hwnd(hwnd: usize) -> usize {
    if hwnd == 0 {
        return 0;
    }
    // SAFETY: Win32 validates the handle and returns a window handle or null.
    unsafe { GetAncestor(hwnd as _, GA_ROOTOWNER) as usize }
}

enum Renderer {
    Disabled,
    Preparing(Receiver<windows::core::Result<Arc<Gpu>>>),
    Ready(Arc<Gpu>),
    Unavailable,
}

/// Whether the settings ask for the Genie effect at all.
pub(super) fn genie_wanted(settings: &opentaskbar_core::settings::DockSettings) -> bool {
    settings.genie_effect && settings.animations_enabled && !settings.focus_mode
}

/// Drops every entry whose expiry passed, and returns the spare capacity once the
/// cache is empty.
pub(super) fn evict_expired<T>(cache: &mut Vec<T>, now: Instant, expires: impl Fn(&T) -> Instant) {
    cache.retain(|entry| expires(entry) > now);
    if cache.is_empty() {
        cache.shrink_to_fit();
    }
}

pub(super) fn update_renderer(settings: &opentaskbar_core::settings::DockSettings) {
    let mut renderer = RENDERER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !genie_wanted(settings) {
        *renderer = Renderer::Disabled;
        return;
    }
    let now = Instant::now();
    // Poll a prepared result first: a completed init must not be mistaken for a
    // stalled one and restarted. Only an empty channel older than the backoff is
    // treated as stuck.
    if let Renderer::Preparing(receive) = &*renderer {
        match receive.try_recv() {
            Ok(Ok(gpu)) => *renderer = Renderer::Ready(gpu),
            Ok(Err(error)) => {
                log_error("preparing GPU", &error);
                *renderer = Renderer::Unavailable;
            }
            Err(TryRecvError::Disconnected) => *renderer = Renderer::Unavailable,
            Err(TryRecvError::Empty) => {}
        }
    }
    let elapsed = {
        let guard = RENDERER_LAST_ATTEMPT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (*guard).map(|attempt| now.duration_since(attempt))
    };
    match &*renderer {
        Renderer::Ready(_) => return,
        Renderer::Preparing(_)
            if elapsed.is_some_and(|duration| duration < RENDERER_PREPARING_TIMEOUT) =>
        {
            return;
        }
        Renderer::Unavailable
            if elapsed.is_some_and(|duration| duration < RENDERER_RETRY_BACKOFF) =>
        {
            return;
        }
        // Disabled, a stuck preparation, or a failed init past the backoff:
        // (re)start below.
        _ => {}
    }
    let (send, receive) = channel();
    *renderer = match std::thread::Builder::new()
        .name("genie-renderer".into())
        .spawn(move || {
            // SAFETY: this worker thread owns its COM apartment and balances init.
            let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() };
            let initialized = com.is_ok();
            // Pre-warm WinRT WGC activation factories alongside D3D11/shader
            // compilation so the very first click never stalls on cold DLL load.
            Gpu::warm_capture();
            let result = Gpu::new().map(Arc::new);
            drop(send.send(result));
            if initialized {
                // SAFETY: balances CoInitializeEx on this same worker thread.
                unsafe { CoUninitialize() };
            }
        }) {
        Ok(_) => Renderer::Preparing(receive),
        Err(error) => {
            opentaskbar_core::log::warn(format!("Genie: starting renderer preparation: {error}"));
            Renderer::Unavailable
        }
    };
    if let Ok(mut slot) = RENDERER_LAST_ATTEMPT.lock() {
        *slot = Some(now);
    }
}

/// Rebuilds the device after a display loss. A suspended session can invalidate
/// the D3D device before any draw reports it, so a half-dead renderer would
/// otherwise keep failing and disable Genie permanently.
pub(super) fn reset_renderer(settings: &opentaskbar_core::settings::DockSettings) {
    *RENDERER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Renderer::Disabled;
    if let Ok(mut slot) = RENDERER_LAST_ATTEMPT.lock() {
        *slot = None;
    }
    update_renderer(settings);
}

enum RendererState {
    Ready(Arc<Gpu>),
    Preparing,
    Unavailable,
}

fn renderer_state() -> RendererState {
    let mut renderer = RENDERER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Renderer::Preparing(receive) = &*renderer {
        *renderer = match receive.try_recv() {
            Ok(Ok(gpu)) => Renderer::Ready(gpu),
            Ok(Err(error)) => {
                log_error("preparing GPU", &error);
                Renderer::Unavailable
            }
            Err(TryRecvError::Empty) => return RendererState::Preparing,
            Err(TryRecvError::Disconnected) => Renderer::Unavailable,
        };
    }
    match &*renderer {
        Renderer::Ready(gpu) => RendererState::Ready(Arc::clone(gpu)),
        Renderer::Preparing(_) => RendererState::Preparing,
        Renderer::Disabled | Renderer::Unavailable => RendererState::Unavailable,
    }
}

fn renderer() -> Option<Arc<Gpu>> {
    match renderer_state() {
        RendererState::Ready(gpu) => Some(gpu),
        RendererState::Preparing | RendererState::Unavailable => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Window {
    hwnd: usize,
    pid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct WindowPlacementSnapshot {
    normal_position: RECT,
    maximized: bool,
}

/// Suppresses Windows' native DWM minimize/restore transition animation on a
/// target HWND while Genie drives the visual transition.
///
/// `DWMWA_TRANSITIONS_FORCEDISABLED` is write-only in DWM (`DwmGetWindowAttribute`
/// returns `E_INVALIDARG`), so we set `1` via `DwmSetWindowAttribute` and restore
/// `0` on drop when the target window is still live.
struct TransitionSuppression {
    window: Window,
    /// Whether OpenTaskbar disabled native transitions on `window` and must restore `0`.
    restore: bool,
    /// Whether native transitions were successfully suppressed for this animation.
    safe: bool,
}

impl TransitionSuppression {
    fn disable(window: Window) -> Self {
        let disabled: i32 = 1;
        // SAFETY: `DWMWA_TRANSITIONS_FORCEDISABLED` takes a 4-byte `BOOL`.
        let hr = unsafe {
            DwmSetWindowAttribute(
                window.hwnd().0,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                (&raw const disabled).cast(),
                std::mem::size_of::<i32>() as u32,
            )
        };
        let ok = hr >= 0;
        Self {
            window,
            restore: ok,
            safe: ok,
        }
    }

    fn safe(&self) -> bool {
        self.safe
    }
}

impl Drop for TransitionSuppression {
    fn drop(&mut self) {
        if !self.restore {
            return;
        }
        // Revalidate the HWND/PID pair before writing: the window may have been
        // destroyed or its handle reused while the animation owned the guard.
        if !self.window.live() {
            return;
        }
        let enabled: i32 = 0;
        // SAFETY: `DWMWA_TRANSITIONS_FORCEDISABLED` takes a 4-byte `BOOL`.
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.window.hwnd().0,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                (&raw const enabled).cast(),
                std::mem::size_of::<i32>() as u32,
            );
        }
    }
}

impl Window {
    fn hwnd(self) -> HWND {
        HWND(self.hwnd as _)
    }

    fn live(self) -> bool {
        let mut pid = 0;
        // SAFETY: the OS validates the handle and writes into a local PID.
        let thread = unsafe { GetWindowThreadProcessId(self.hwnd().0, &raw mut pid) };
        thread != 0 && self.pid == pid
    }

    fn minimized(self) -> bool {
        // SAFETY: Win32 accepts invalid handles and reports a false result.
        unsafe { IsIconic(self.hwnd().0) != 0 }
    }

    fn foreground_for_toggle(self, dock_hwnd: usize, last_foreground: usize) -> bool {
        let live_fg = foreground_hwnd();
        let live_fg_is_own = live_fg != 0 && is_own_process_window(live_fg);
        let effective = if live_fg == 0 || live_fg == dock_hwnd || live_fg_is_own {
            last_foreground
        } else {
            live_fg
        };
        let effective_root_owner = root_owner_hwnd(effective);
        is_foreground_for_toggle(
            live_fg,
            live_fg_is_own,
            dock_hwnd,
            last_foreground,
            self.hwnd,
            effective_root_owner,
        )
    }

    fn capture_excluded(self) -> bool {
        let mut affinity = WDA_NONE;
        // SAFETY: Win32 validates the HWND and writes into a local value.
        let read = unsafe { GetWindowDisplayAffinity(self.hwnd().0, &raw mut affinity) };
        read != 0 && affinity != WDA_NONE
    }

    fn placement(self) -> Option<WindowPlacementSnapshot> {
        let mut placement = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        // SAFETY: the structure is initialized to its documented size before Win32 fills it.
        let success = unsafe { GetWindowPlacement(self.hwnd().0, &raw mut placement) };
        let rect = placement.rcNormalPosition;
        let maximized = placement.showCmd == SW_SHOWMAXIMIZED as u32
            || (placement.flags & WPF_RESTORETOMAXIMIZED) != 0;
        (success != 0).then_some(WindowPlacementSnapshot {
            normal_position: RECT {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            },
            maximized,
        })
    }

    fn minimize(self, dock_hwnd: usize, last_foreground: usize) {
        if self.live()
            && !self.minimized()
            && self.foreground_for_toggle(dock_hwnd, last_foreground)
        {
            // SAFETY: the HWND's process and current window state were just checked.
            unsafe {
                ShowWindow(self.hwnd().0, SW_MINIMIZE);
            }
        }
    }

    fn class_name(self) -> String {
        let mut buf = [0u16; 128];
        // SAFETY: Win32 writes at most `buf.len()` UTF-16 units into the buffer.
        let len = unsafe { GetClassNameW(self.hwnd().0, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..len.max(0) as usize])
    }

    fn bounds(self) -> Option<RECT> {
        let mut bounds = RawRect::default();
        // SAFETY: the documented attribute writes a RECT into a local output buffer.
        let status = unsafe {
            DwmGetWindowAttribute(
                self.hwnd().0,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&raw mut bounds).cast(),
                std::mem::size_of::<RawRect>() as u32,
            )
        };
        (status >= 0 && bounds.left < bounds.right && bounds.top < bounds.bottom).then_some(RECT {
            left: bounds.left,
            top: bounds.top,
            right: bounds.right,
            bottom: bounds.bottom,
        })
    }
}

#[derive(Clone, Copy)]
struct Geometry {
    rect: RECT,
    point: (i32, i32),
    edge: DockEdge,
}

impl Geometry {
    fn surface(self) -> RECT {
        // Leave room around an icon outside the source bounds for the shader's neck.
        const MOUTH_MARGIN: i32 = 20;
        let (x_margin, y_margin) = match self.edge {
            DockEdge::Bottom | DockEdge::Unknown => (MOUTH_MARGIN, 0),
            DockEdge::Left | DockEdge::Right => (0, MOUTH_MARGIN),
        };
        RECT {
            left: self.rect.left.min(self.point.0 - x_margin),
            top: self.rect.top.min(self.point.1 - y_margin),
            right: self.rect.right.max(self.point.0 + x_margin + 1),
            bottom: self.rect.bottom.max(self.point.1 + y_margin + 1),
        }
    }
}

#[derive(Clone)]
struct Image {
    gpu: Arc<Gpu>,
    snapshot: Snapshot,
    rect: RECT,
    placement: WindowPlacementSnapshot,
}

/// Sets the capture worker's cancel flag as soon as `Stage::Capturing` is dropped
/// (timeout, cancellation, or app switch) so the worker exits promptly.
struct CancelGuard(Arc<AtomicBool>);

impl Drop for CancelGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

enum Stage {
    Capturing {
        result: Receiver<windows::core::Result<Option<Image>>>,
        _cancel: CancelGuard,
        geometry: Geometry,
        deadline: Instant,
        dock_hwnd: usize,
        last_foreground: usize,
        /// The click asked to *close* the window, not minimize it: after a
        /// successful capture the window is closed and the snapshot animates
        /// into the icon once the window is confirmed destroyed.
        close_after: bool,
    },
    /// Close posted, waiting for the window to actually destroy itself before
    /// the snapshot overlay is shown shrinking into the icon. A window that
    /// refuses to die (save prompt) aborts here and stays fully visible.
    AwaitingClose {
        image: Image,
        overlay: Overlay,
        _suppression: TransitionSuppression,
        geometry: Geometry,
        started: Instant,
        deadline: Instant,
    },
    /// The window is gone; the snapshot is traveling into the dock icon.
    Closing {
        image: Image,
        overlay: Overlay,
        _suppression: TransitionSuppression,
        geometry: Geometry,
        start: Instant,
    },
    Minimizing {
        image: Image,
        overlay: Overlay,
        /// Keeps native DWM minimize animation disabled while Genie animates.
        /// Declared after `overlay` so the overlay tears down before DWM
        /// transitions are re-enabled.
        _suppression: TransitionSuppression,
        geometry: Geometry,
        start: Instant,
        minimized_confirmed: bool,
    },
    Restoring {
        image: Image,
        overlay: Overlay,
        /// Keeps native DWM transitions disabled for the whole restore so the
        /// final un-minimize cannot play a second animation. Declared after
        /// `overlay` so the overlay tears down first.
        _suppression: TransitionSuppression,
        geometry: Geometry,
        start: Instant,
        foreground: usize,
        dock_hwnd: usize,
    },
    /// Holds the unwarped final (`progress = 0.0`) overlay frame and DWM
    /// transition suppression across the VSync composition frame where the real
    /// window un-minimizes, preventing Windows' native restore animation and
    /// ensuring a 1:1 geometric handoff.
    CompletingRestore {
        /// Declared before `_suppression` so the overlay is removed while DWM
        /// transitions remain suppressed, then `_suppression` restores DWM.
        overlay: Overlay,
        _suppression: TransitionSuppression,
        started: Instant,
        unminimized_seen: bool,
        post_unminimize_frames: u8,
    },
}

/// One structured record per Genie abort/fallback. Until now every silent
/// return in the minimize/restore paths fell back to native behavior with
/// no trace at all, which made "genie sometimes needs a second click"
/// indistinguishable from capture, placement, suppression and foreground
/// races in the logs.
/// Native fallback after a capture that will not animate: close when the
/// click asked for close, minimize when it asked for minimize. Both are
/// identity-verified posts, never force-kills.
fn capture_fallback(window: Window, close_after: bool, dock_hwnd: usize, last_foreground: usize) {
    if close_after {
        super::tracker::close_window_verified(window.hwnd, window.pid);
    } else {
        window.minimize(dock_hwnd, last_foreground);
    }
}

fn genie_abort_log(stage: &str, reason: &str, window: Window) {
    opentaskbar_core::log::event(
        "GenieAbort",
        &[
            ("stage", stage.to_owned()),
            ("reason", reason.to_owned()),
            ("hwnd", format!("{:#x}", window.hwnd)),
            ("pid", window.pid.to_string()),
        ],
    );
}

enum StepOutcome {
    Continue(Stage),
    MinimizeComplete {
        image: Image,
        expires: Instant,
    },
    /// The transition will not animate, but a completed capture is worth
    /// keeping so the next restore can still use it (previously the
    /// snapshot was dropped with the abort and the restore silently fell
    /// back to native as well).
    CacheOnly {
        image: Image,
        expires: Instant,
    },
    /// The window was confirmed restored and foreground handoff succeeded.
    RestoreComplete,
    /// The animated handoff could not confirm a restored window (timeout,
    /// re-minimize, render failure). Any native fallback has already run, but
    /// this must not be recorded as a successful foreground change.
    RestoreAbandoned,
    /// A close genie finished shrinking into the icon; nothing to cache
    /// for a destroyed window.
    CloseComplete,
    RefusedMinimize,
    Abort,
}

pub(super) struct Transition {
    window: Window,
    monitor: RECT,
    stage: Stage,
    /// When this transition started, used to abandon a stalled one instead of
    /// swallowing clicks forever.
    started: Instant,
}

/// A transition that has not finished in this time is treated as stalled (VSync
/// stopped, capture hung, window wedged) and a new click may replace it.
const TRANSITION_TIMEOUT: Duration = Duration::from_millis(1500);

/// Snapshot kept after a minimize so restoring the same window can animate.
pub(super) struct CachedImage {
    window: Window,
    monitor: RECT,
    image: Image,
    expires: Instant,
}

/// Pure foreground check matching `tracker::toggle_foreground`: treats a brief
/// NULL foreground (right after restore), the dock HWND, or any other OpenTaskbar
/// window as falling back to the last known external foreground app, and matches
/// owned dialogs/popups via their `GA_ROOTOWNER`.
#[must_use]
fn is_foreground_for_toggle(
    live_fg: usize,
    live_fg_is_own: bool,
    dock_hwnd: usize,
    last_foreground: usize,
    window_hwnd: usize,
    effective_root_owner: usize,
) -> bool {
    let effective = if live_fg == 0 || live_fg == dock_hwnd || live_fg_is_own {
        last_foreground
    } else {
        live_fg
    };
    effective != 0 && (effective == window_hwnd || effective_root_owner == window_hwnd)
}

/// Clamps a window rect onto `monitor`, accepting maximized/snapped/fractional-DPI
/// windows whose DWM extended bounds overhang the monitor by a few pixels (or
/// windows whose center or majority area lies on `monitor`). Returns
/// `Some((clamped_rect, was_clamped))`.
#[must_use]
fn clamp_window_rect_to_monitor(rect: RECT, monitor: RECT) -> Option<(RECT, bool)> {
    let w = i64::from(rect.right) - i64::from(rect.left);
    let h = i64::from(rect.bottom) - i64::from(rect.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    let clamped = RECT {
        left: rect.left.max(monitor.left),
        top: rect.top.max(monitor.top),
        right: rect.right.min(monitor.right),
        bottom: rect.bottom.min(monitor.bottom),
    };
    let cw = i64::from(clamped.right) - i64::from(clamped.left);
    let ch = i64::from(clamped.bottom) - i64::from(clamped.top);
    if cw <= 0 || ch <= 0 {
        return None;
    }
    let cx = rect.left + ((w / 2) as i32);
    let cy = rect.top + ((h / 2) as i32);
    let center_inside =
        cx >= monitor.left && cx < monitor.right && cy >= monitor.top && cy < monitor.bottom;
    let majority_inside = cw * ch * 2 >= w * h;
    if !center_inside && !majority_inside {
        return None;
    }
    let was_clamped = clamped.left != rect.left
        || clamped.top != rect.top
        || clamped.right != rect.right
        || clamped.bottom != rect.bottom;
    Some((clamped, was_clamped))
}

/// Pure foreground-interrupt decision during `Stage::Restoring`:
/// - `0`, `dock_hwnd`, or `target_hwnd` never abort a restore.
/// - If `tracked` started at `0` or `dock_hwnd` (right after a previous minimize
///   while Windows had not yet settled focus onto the window behind it), adopt the
///   first real background window instead of aborting the animation.
/// - Switching to a different real app afterwards interrupts the restore.
#[must_use]
fn restore_interrupted_by_foreground(
    tracked: &mut usize,
    current: usize,
    dock_hwnd: usize,
    target_hwnd: usize,
) -> bool {
    if current == 0 || current == dock_hwnd || current == target_hwnd {
        return false;
    }
    if *tracked == 0 || *tracked == dock_hwnd {
        *tracked = current;
        return false;
    }
    current != *tracked
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MinimizeSettle {
    Continue { confirmed: bool },
    RestoredExternally,
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloseSettle {
    Destroyed,
    Refused,
    Wait,
}

/// Pure settle policy for a genie close: the window must actually be gone
/// before the snapshot starts shrinking (a save prompt keeps it alive and
/// must abort the animation, never hide the prompt behind the overlay).
#[must_use]
fn close_settle_decision(destroyed: bool, elapsed: Duration) -> CloseSettle {
    if destroyed {
        CloseSettle::Destroyed
    } else if elapsed >= CLOSE_SETTLE_LIMIT {
        CloseSettle::Refused
    } else {
        CloseSettle::Wait
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestoreHandoff {
    Continue {
        unminimized_seen: bool,
        post_unminimize_frames: u8,
    },
    /// The window is confirmed un-minimized after a full composition frame.
    Complete,
    /// The window is still iconic at the safety cap.
    TimedOut,
    /// The window un-minimized and then became iconic again: a newer user
    /// action superseded this handoff, so it must not restore or record anything.
    Cancelled,
}

/// Pure handoff policy after `activate_window` is invoked at the end of a Genie
/// restore: hold the unwarped `progress = 0.0` overlay and DWM transition
/// suppression until the window is non-iconic AND at least
/// `RESTORE_HANDOFF_VSYNC_FRAMES` VSync tick has elapsed so DWM has composited
/// the real window underneath, bounded by `RESTORE_HANDOFF_LIMIT`.
#[must_use]
fn restore_handoff_decision(
    unminimized_seen: bool,
    is_minimized_now: bool,
    post_unminimize_frames: u8,
    elapsed: Duration,
) -> RestoreHandoff {
    if !is_minimized_now {
        if unminimized_seen {
            let next_frames = post_unminimize_frames.saturating_add(1);
            if next_frames >= RESTORE_HANDOFF_VSYNC_FRAMES {
                RestoreHandoff::Complete
            } else {
                RestoreHandoff::Continue {
                    unminimized_seen: true,
                    post_unminimize_frames: next_frames,
                }
            }
        } else {
            RestoreHandoff::Continue {
                unminimized_seen: true,
                post_unminimize_frames: 0,
            }
        }
    } else if unminimized_seen {
        // It was restored under us and then minimized again; the current state
        // belongs to a newer user action, not to this restore.
        RestoreHandoff::Cancelled
    } else if elapsed >= RESTORE_HANDOFF_LIMIT {
        RestoreHandoff::TimedOut
    } else {
        RestoreHandoff::Continue {
            unminimized_seen: false,
            post_unminimize_frames,
        }
    }
}

/// Pure settle policy for cross-process `ShowWindow(SW_MINIMIZE)`: tolerate brief
/// async latency before `IsIconic` flips, abort if the window is restored after
/// becoming iconic, or abort as refused if it never becomes iconic in time.
#[must_use]
fn minimize_settle_decision(
    was_confirmed: bool,
    is_minimized_now: bool,
    elapsed: Duration,
) -> MinimizeSettle {
    if is_minimized_now {
        MinimizeSettle::Continue { confirmed: true }
    } else if was_confirmed {
        MinimizeSettle::RestoredExternally
    } else if elapsed >= MINIMIZE_SETTLE {
        MinimizeSettle::Refused
    } else {
        MinimizeSettle::Continue { confirmed: false }
    }
}

struct CaptureSlots {
    slots: [Option<(u64, Instant)>; CAPTURE_WORKERS_MAX],
    next_generation: u64,
}

impl CaptureSlots {
    const fn new() -> Self {
        Self {
            slots: [None; CAPTURE_WORKERS_MAX],
            next_generation: 1,
        }
    }

    fn try_acquire(&mut self, now: Instant) -> Option<(usize, u64, bool)> {
        let (index, reclaimed) = if let Some(idx) = self.slots.iter().position(Option::is_none) {
            (idx, false)
        } else {
            // Reclaim the oldest slot once a wedged WinRT capture call outlives
            // `CAPTURE_STALE_LIMIT`, so stuck workers cannot disable Genie forever.
            let stale = self
                .slots
                .iter()
                .enumerate()
                .filter_map(|(idx, entry)| {
                    let (_, started) = (*entry)?;
                    (now.duration_since(started) >= CAPTURE_STALE_LIMIT).then_some((idx, started))
                })
                .min_by_key(|(_, started)| *started);
            (stale?.0, true)
        };
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        self.slots[index] = Some((generation, now));
        Some((index, generation, reclaimed))
    }

    fn release(&mut self, index: usize, generation: u64) {
        if let Some(slot) = self.slots.get_mut(index)
            && slot.is_some_and(|(slot_gen, _)| slot_gen == generation)
        {
            *slot = None;
        }
    }
}

fn try_acquire_capture_slot() -> Option<CapturePermit> {
    let mut slots = CAPTURE_SLOTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (index, generation, reclaimed) = slots.try_acquire(Instant::now())?;
    drop(slots);
    if reclaimed {
        opentaskbar_core::log::warn("Genie: reclaiming stalled capture worker slot");
    }
    Some(CapturePermit { index, generation })
}

struct CapturePermit {
    index: usize,
    generation: u64,
}

impl Drop for CapturePermit {
    fn drop(&mut self) {
        CAPTURE_SLOTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .release(self.index, self.generation);
    }
}

fn start_capture(
    window: Window,
    rect: RECT,
    prefer_monitor: bool,
    dock_hwnd: usize,
    last_foreground: usize,
    deadline: Instant,
) -> Option<(Receiver<windows::core::Result<Option<Image>>>, CancelGuard)> {
    let initial_gpu = match renderer_state() {
        RendererState::Ready(gpu) => Some(gpu),
        // Still compiling shaders on startup: let the capture worker wait briefly
        // within `deadline` instead of failing the very first click immediately.
        RendererState::Preparing => None,
        RendererState::Unavailable => {
            opentaskbar_core::log::info("Genie: renderer unavailable");
            return None;
        }
    };
    let Some(permit) = try_acquire_capture_slot() else {
        opentaskbar_core::log::info("Genie: capture worker limit reached");
        return None;
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let (send, receive) = channel();
    let worker = std::thread::Builder::new()
        .name("genie-capture".into())
        .spawn(move || {
            let _permit = permit;
            // SAFETY: this thread owns the COM apartment and balances successful initialization.
            let apartment = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() };
            let initialized = apartment.is_ok();
            let gpu = initial_gpu.or_else(|| wait_for_renderer(&worker_cancel, deadline));
            let Some(gpu) = gpu else {
                drop(send.send(Ok(None)));
                if initialized {
                    // SAFETY: balances CoInitializeEx on the same thread.
                    unsafe { CoUninitialize() };
                }
                return;
            };
            let result = apartment.and_then(|()| {
                capture_image(
                    gpu,
                    window,
                    rect,
                    prefer_monitor,
                    dock_hwnd,
                    last_foreground,
                    &worker_cancel,
                    deadline,
                    &send,
                )
            });
            // If `capture_image` returned an error or `None`, deliver it now.
            // (On success `capture_image` already sent the snapshot before closing WGC.)
            if let Err(error) = result {
                drop(send.send(Err(error)));
            } else if result.as_ref().is_ok_and(|sent| !*sent) {
                drop(send.send(Ok(None)));
            }
            if initialized {
                // SAFETY: balances CoInitializeEx on the same thread after the capture closed.
                unsafe { CoUninitialize() };
            }
        });
    match worker {
        Ok(_) => Some((receive, CancelGuard(cancel))),
        Err(error) => {
            opentaskbar_core::log::warn(format!("Genie: could not start capture worker: {error}"));
            None
        }
    }
}

fn wait_for_renderer(cancel: &AtomicBool, deadline: Instant) -> Option<Arc<Gpu>> {
    while Instant::now() < deadline && !cancel.load(Ordering::Acquire) {
        match renderer_state() {
            RendererState::Ready(gpu) => return Some(gpu),
            RendererState::Unavailable => return None,
            RendererState::Preparing => std::thread::sleep(Duration::from_millis(4)),
        }
    }
    renderer()
}

/// Captures a frame and sends `Ok(Some(image))` over `send` BEFORE tearing down
/// the WGC `Capture` session so `session.Close()`/`pool.Close()` latency never
/// delays the UI thread. Returns `Ok(true)` when an image was sent.
#[allow(clippy::too_many_arguments)]
fn capture_image(
    gpu: Arc<Gpu>,
    window: Window,
    rect: RECT,
    prefer_monitor: bool,
    dock_hwnd: usize,
    last_foreground: usize,
    cancel: &AtomicBool,
    deadline: Instant,
    send: &std::sync::mpsc::Sender<windows::core::Result<Option<Image>>>,
) -> windows::core::Result<bool> {
    if !GraphicsCaptureSession::IsSupported()? {
        return Ok(false);
    }
    if cancel.load(Ordering::Acquire)
        || Instant::now() >= deadline
        || !window.live()
        || !window.foreground_for_toggle(dock_hwnd, last_foreground)
        || window.minimized()
        || window.capture_excluded()
    {
        return Ok(false);
    }
    let Some(placement) = window.placement() else {
        return Ok(false);
    };
    let use_monitor = prefer_monitor
        || window
            .class_name()
            .eq_ignore_ascii_case("ApplicationFrameWindow");
    let poll_capture =
        |capture: &Capture, until: Instant| -> windows::core::Result<Option<Image>> {
            while Instant::now() < until && !cancel.load(Ordering::Acquire) {
                if let Some(snapshot) = capture.snapshot(&gpu)? {
                    return Ok(Some(Image {
                        gpu: Arc::clone(&gpu),
                        snapshot,
                        rect,
                        placement,
                    }));
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(None)
        };
    if !use_monitor {
        match Capture::start(&gpu, window.hwnd()) {
            Ok(capture) => {
                let window_deadline = (Instant::now() + WINDOW_CAPTURE_FALLBACK).min(deadline);
                if let Some(image) = poll_capture(&capture, window_deadline)? {
                    drop(send.send(Ok(Some(image))));
                    drop(capture);
                    return Ok(true);
                }
                drop(capture);
                if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
                    return Ok(false);
                }
                opentaskbar_core::log::info(
                    "Genie: window capture produced no frame; falling back to monitor crop",
                );
            }
            Err(error) => {
                log_error("window capture; trying monitor capture", &error);
            }
        }
    }
    if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
        return Ok(false);
    }
    let capture = Capture::start_monitor(&gpu, window.hwnd(), rect)?;
    if let Some(image) = poll_capture(&capture, deadline)? {
        drop(send.send(Ok(Some(image))));
        drop(capture);
        return Ok(true);
    }
    Ok(false)
}

/// Smoothstep time curve: soft acceleration out of the dock and a soft landing
/// back into it. Monotonic, so restore (1 -> 0) reverses cleanly.
fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl DockState {
    fn genie_enabled(&self) -> bool {
        self.settings.genie_effect
            && self.animations_effective()
            && super::win32::client_area_animations_enabled()
            && !self.is_suspended()
    }

    fn genie_monitor(&self) -> RECT {
        RECT {
            left: self.monitor.left,
            top: self.monitor.top,
            right: self.monitor.right,
            bottom: self.monitor.bottom,
        }
    }

    fn genie_target(&self, index: usize) -> Option<((i32, i32), DockEdge)> {
        let slot = self.slots.get(index)?;
        let (pill_left, pill_top, pill_width, pill_height) = self.live_pill_geometry();
        let pill = (
            pill_left,
            pill_top,
            pill_left + pill_width,
            pill_top + pill_height,
        );
        let edge = effective_edge(&self.settings);
        let axis = layout::axis_for_edge(edge);
        let scroll = self.live_scroll_metrics();
        let center = self.slot_centers(&scroll, false)[index] + slot.slide_x;
        if slot.is_exiting() || center < scroll.vp_left || center > scroll.vp_right {
            return None;
        }
        let icon_size = self.size_profile().icon;
        let (cross_start, cross_end) = axis.cross_span(pill);
        let cross_center = if axis == layout::DockAxis::Vertical {
            (cross_start + cross_end) * 0.5 + layout::bounce_direction(edge) * self.slot_lift(slot)
        } else {
            let (_, icon_bottom, _) =
                super::app_icon_vertical_metrics(pill_top, pill_height, icon_size);
            icon_bottom - self.slot_lift(slot) - icon_size * slot.scale * 0.5
        };
        let (left, top, right, bottom) = self.dock_screen_rect();
        let (local_x, local_y) = axis.point(center, cross_center);
        let x =
            left + ((local_x * self.dpi).round() + self.dcomp.root_x.get().unwrap_or(0.0)) as i32;
        let y =
            top + ((local_y * self.dpi).round() + self.dcomp.root_y.get().unwrap_or(0.0)) as i32;

        // The native window clips the DirectComposition tree, including on side docks.
        // A slot outside that clip cannot serve as the visible end of the animation.
        let monitor = self.genie_monitor();
        (left.max(monitor.left) <= x
            && x < right.min(monitor.right)
            && top.max(monitor.top) <= y
            && y < bottom.min(monitor.bottom))
        .then_some(((x, y), edge))
    }

    fn record_restored_foreground(&mut self, hwnd: usize) {
        if hwnd == 0 || hwnd == self.hwnd {
            return;
        }
        self.keyboard_target_hwnd = hwnd;
        if !super::dynamic_island::is_modal_flyout_active() {
            self.widget_runtime.set_keyboard_target_hwnd(hwnd);
        }
    }

    pub(super) fn cancel_genie(&mut self, finish_pending: bool) {
        if let Some(transition) = self.genie.take()
            && finish_pending
        {
            match transition.stage {
                Stage::Capturing {
                    dock_hwnd,
                    last_foreground,
                    close_after,
                    ..
                } => {
                    if close_after {
                        super::tracker::close_window_verified(
                            transition.window.hwnd,
                            transition.window.pid,
                        );
                    } else {
                        transition.window.minimize(dock_hwnd, last_foreground);
                    }
                }
                Stage::AwaitingClose { .. } | Stage::Closing { .. } => {
                    // The close was already posted; finishing only drops the
                    // overlay/suppression with the transition.
                }
                Stage::Restoring {
                    mut foreground,
                    dock_hwnd,
                    ..
                } => {
                    if transition.window.live()
                        && transition.window.minimized()
                        && !restore_interrupted_by_foreground(
                            &mut foreground,
                            foreground_hwnd(),
                            dock_hwnd,
                            transition.window.hwnd,
                        )
                    {
                        super::tracker::activate_window(transition.window.hwnd);
                        self.record_restored_foreground(transition.window.hwnd);
                    }
                }
                Stage::Minimizing { .. } => {}
                Stage::CompletingRestore { .. } => {
                    // `activate_window` was already called when entering this stage;
                    // never invoke it a second time. If the window is still iconic
                    // this handoff never succeeded, so only a finishing cancellation
                    // may fall back to a native restore and no foreground success is
                    // recorded.
                    if finish_pending && transition.window.live() && transition.window.minimized() {
                        super::tracker::activate_window(transition.window.hwnd);
                    } else if !transition.window.minimized() {
                        self.record_restored_foreground(transition.window.hwnd);
                    }
                }
            }
        }
    }

    /// Frees minimize snapshots whose TTL passed. Each one holds a full-window
    /// D3D11 texture (tens of MB at 4K), which otherwise stayed allocated until a
    /// later capture happened to evict it.
    pub(crate) fn evict_expired_genie_snapshots(&mut self, now: Instant) {
        evict_expired(&mut self.genie_cache, now, |cached| cached.expires);
    }

    /// Releases every cached snapshot right away once Genie is turned off.
    pub(crate) fn release_genie_snapshots_if_disabled(&mut self) {
        if !genie_wanted(&self.settings) {
            self.genie_cache.clear();
            self.genie_cache.shrink_to_fit();
        }
    }

    pub(super) fn forget_genie_window(&mut self, hwnd: usize) {
        if self
            .genie
            .as_ref()
            .is_some_and(|transition| transition.window.hwnd == hwnd)
        {
            self.cancel_genie(false);
        }
        self.genie_cache.retain(|cached| cached.window.hwnd != hwnd);
    }

    /// Clones a live cached snapshot (refreshing its LRU recency and TTL) rather
    /// than deleting it, so an interrupted restore or rapid back-to-back click
    /// never loses the window's snapshot.
    fn cached_image(&mut self, window: Window, monitor: RECT, now: Instant) -> Option<Image> {
        let index = self.genie_cache.iter().position(|cached| {
            cached.window == window && cached.monitor == monitor && cached.expires > now
        })?;
        let mut entry = self.genie_cache.remove(index);
        entry.expires = now + SNAPSHOT_LIFETIME;
        let image = entry.image.clone();
        self.genie_cache.push(entry);
        Some(image)
    }

    fn cache_image(&mut self, window: Window, monitor: RECT, image: Image, expires: Instant) {
        self.genie_cache.retain(|cached| cached.window != window);
        if self.genie_cache.len() >= SNAPSHOT_CACHE_MAX {
            self.genie_cache.remove(0);
        }
        self.genie_cache.push(CachedImage {
            window,
            monitor,
            image,
            expires,
        });
    }

    pub(super) fn activate_dock_windows(&mut self, index: usize, windows: &[(usize, u32)]) -> bool {
        if let [(hwnd, pid)] = windows
            && self.genie_enabled()
            && let Some((point, edge)) = self.genie_target(index)
        {
            let window = Window {
                hwnd: *hwnd,
                pid: *pid,
            };
            if window.live() && self.try_genie(window, point, edge) {
                return true;
            }
        }
        self.cancel_genie(false);
        let handled =
            super::tracker::activate_or_toggle_verified(windows, self.keyboard_target_hwnd);
        // Remember the app this click activated: the next click must see it as
        // active even while `GetForegroundWindow` briefly reports no window.
        self.note_external_foreground();
        handled
    }

    /// Genie close for a single dock window (middle-click close and the
    /// context-menu Close action). Returns false when no usable snapshot
    /// path exists, in which case the caller closes natively. A window that
    /// refuses to die (save prompt) aborts the animation in AwaitingClose
    /// and stays fully visible — the overlay only shrinks once the window
    /// is confirmed destroyed.
    pub(super) fn close_dock_window(&mut self, index: usize, hwnd: usize, pid: u32) -> bool {
        if !self.genie_enabled() {
            return false;
        }
        let Some((point, edge)) = self.genie_target(index) else {
            return false;
        };
        let window = Window { hwnd, pid };
        if !window.live() {
            return false;
        }
        let monitor = self.genie_monitor();
        let now = Instant::now();
        if let Some(transition) = &self.genie
            && transition.window == window
            && now.duration_since(transition.started) < TRANSITION_TIMEOUT
        {
            return true;
        }
        if let Some(transition) = &self.genie {
            let different_window = transition.window != window;
            self.cancel_genie(different_window);
        }
        let dock_hwnd = self.hwnd;
        let stage = if window.minimized() {
            let Some(image) = self.cached_image(window, monitor, now) else {
                genie_abort_log("close", "no-snapshot", window);
                return false;
            };
            if window.capture_excluded() {
                genie_abort_log("close", "capture-excluded", window);
                return false;
            }
            let geometry = Geometry {
                rect: image.rect,
                point,
                edge,
            };
            let suppression = TransitionSuppression::disable(window);
            if !suppression.safe() {
                genie_abort_log("close", "suppression-unsafe", window);
                return false;
            }
            let overlay = match Overlay::new(&image.gpu, geometry.surface()).and_then(|overlay| {
                overlay
                    .draw_first(
                        &image.gpu,
                        &image.snapshot,
                        geometry.rect,
                        geometry.point,
                        geometry.edge,
                        0.0,
                    )
                    .map(|presented| presented.then_some(overlay))
            }) {
                Ok(Some(overlay)) => overlay,
                Ok(None) => {
                    genie_abort_log("close", "first-frame-not-presented", window);
                    return false;
                }
                Err(error) => {
                    log_error("preparing close", &error);
                    return false;
                }
            };
            super::tracker::close_window_verified(window.hwnd, window.pid);
            Stage::AwaitingClose {
                image,
                overlay,
                _suppression: suppression,
                geometry,
                started: now,
                deadline: now + CLOSE_SETTLE_LIMIT,
            }
        } else {
            // Visible-window capture only makes sense for the foreground
            // window (occluded captures would animate a stale frame).
            if !window.foreground_for_toggle(dock_hwnd, self.keyboard_target_hwnd) {
                opentaskbar_core::log::debug(format!(
                    "Genie: close skipped for background window {hwnd:#x}"
                ));
                return false;
            }
            let Some((rect, was_clamped)) = window
                .bounds()
                .and_then(|bounds| clamp_window_rect_to_monitor(bounds, monitor))
            else {
                genie_abort_log("close", "bounds-unavailable", window);
                return false;
            };
            let geometry = Geometry { rect, point, edge };
            let deadline = now + PREPARE_LIMIT;
            let Some((result, cancel)) =
                start_capture(window, rect, was_clamped, dock_hwnd, window.hwnd, deadline)
            else {
                genie_abort_log("close", "capture-start-failed", window);
                return false;
            };
            Stage::Capturing {
                result,
                _cancel: cancel,
                geometry,
                deadline,
                dock_hwnd,
                last_foreground: window.hwnd,
                close_after: true,
            }
        };
        self.genie = Some(Transition {
            window,
            monitor,
            stage,
            started: now,
        });
        opentaskbar_core::log::event(
            "GenieStart",
            &[
                ("direction", "close".to_owned()),
                ("hwnd", format!("{:#x}", window.hwnd)),
                ("pid", window.pid.to_string()),
            ],
        );
        self.last_frame.get_or_insert(now);
        self.set_animating(true);
        true
    }

    fn try_genie(&mut self, window: Window, point: (i32, i32), edge: DockEdge) -> bool {
        // Retry a failed or stuck GPU init on each attempt (throttled inside),
        // so a transient device loss cannot disable Genie until restart.
        update_renderer(&self.settings);
        let monitor = self.genie_monitor();
        let now = Instant::now();
        // While this window already has a healthy transition in flight, swallow
        // further clicks instead of tearing the overlay down and starting a new
        // capture. A stalled transition (VSync stopped, capture hung) must not
        // swallow clicks forever: past the timeout it is abandoned below. A
        // completing restore is not swallowed, because a fresh click there is a
        // new user action that must take priority over the old handoff.
        if let Some(transition) = &self.genie
            && transition.window == window
            && !matches!(transition.stage, Stage::CompletingRestore { .. })
            && now.duration_since(transition.started) < TRANSITION_TIMEOUT
        {
            return true;
        }
        let dock_hwnd = self.hwnd;
        let last_foreground = self.keyboard_target_hwnd;
        let is_minimized = window.minimized();
        if !is_minimized && !window.foreground_for_toggle(dock_hwnd, last_foreground) {
            // Background window: a plain app switch. Genie has no transition
            // for this by design (it animates minimize/restore only); keep the
            // skip visible under OT_VERBOSE_LOG so it is not mistaken for a
            // failed minimize.
            opentaskbar_core::log::debug(format!(
                "Genie: skipped background switch for hwnd {:#x}",
                window.hwnd
            ));
            return false;
        }
        // Finish a different window's pending minimize/restore cleanly before
        // starting a new Genie transition so rapid switching never strands it.
        // A stalled transition for this same window (past `TRANSITION_TIMEOUT`)
        // is simply abandoned so the fresh click proceeds cleanly.
        if let Some(transition) = &self.genie {
            let different_window = transition.window != window;
            self.cancel_genie(different_window);
        }
        let stage = if is_minimized {
            let Some(image) = self.cached_image(window, monitor, now) else {
                opentaskbar_core::log::info("Genie: no cached snapshot for restore");
                genie_abort_log("restore", "no-snapshot", window);
                return false;
            };
            if window.capture_excluded() {
                genie_abort_log("restore", "capture-excluded", window);
                return false;
            }
            // Compare only the normal-position rect: the maximized flag is
            // rewritten by DWM across minimize/restore settle cycles, so
            // full-struct equality rejected restores whose geometry was
            // actually unchanged.
            if window.placement().is_none_or(|placement| {
                placement.normal_position != image.placement.normal_position
            }) {
                genie_abort_log("restore", "placement-changed", window);
                return false;
            }
            let geometry = Geometry {
                rect: image.rect,
                point,
                edge,
            };
            // Suppress the native restore animation for the whole flight. If the
            // target's DWM policy cannot be read or disabled, skip the custom
            // animation and let the caller perform a native restore instead of
            // risking a second animation on top of it.
            let suppression = TransitionSuppression::disable(window);
            if !suppression.safe() {
                genie_abort_log("restore", "suppression-unsafe", window);
                return false;
            }
            let overlay = match Overlay::new(&image.gpu, geometry.surface()).and_then(|overlay| {
                overlay
                    .draw_first(
                        &image.gpu,
                        &image.snapshot,
                        geometry.rect,
                        geometry.point,
                        geometry.edge,
                        1.0,
                    )
                    .map(|presented| presented.then_some(overlay))
            }) {
                Ok(Some(overlay)) => overlay,
                Ok(None) => {
                    genie_abort_log("restore", "first-frame-not-presented", window);
                    return false;
                }
                Err(error) => {
                    log_error("preparing restore", &error);
                    return false;
                }
            };
            overlay.show();
            let foreground = foreground_hwnd();
            Stage::Restoring {
                image,
                overlay,
                _suppression: suppression,
                geometry,
                start: Instant::now(),
                foreground,
                dock_hwnd,
            }
        } else {
            let Some((rect, was_clamped)) = window
                .bounds()
                .and_then(|bounds| clamp_window_rect_to_monitor(bounds, monitor))
            else {
                genie_abort_log("minimize", "bounds-unavailable", window);
                return false;
            };
            let geometry = Geometry { rect, point, edge };
            let deadline = now + PREPARE_LIMIT;
            // The window being captured *is* the confirmed foreground window
            // (checked above), so it is the correct last_foreground fallback
            // for capture/step checks. Passing the dock's remembered
            // keyboard target instead made the capture-stage foreground
            // check abort silently whenever that memory was stale (e.g.
            // after an Alt+Tab switch), and the click appeared to do
            // nothing until a second click refreshed the state.
            let Some((result, cancel)) =
                start_capture(window, rect, was_clamped, dock_hwnd, window.hwnd, deadline)
            else {
                genie_abort_log("minimize", "capture-start-failed", window);
                return false;
            };
            Stage::Capturing {
                result,
                _cancel: cancel,
                geometry,
                deadline,
                dock_hwnd,
                last_foreground: window.hwnd,
                close_after: false,
            }
        };
        self.genie = Some(Transition {
            window,
            monitor,
            stage,
            started: now,
        });
        opentaskbar_core::log::event(
            "GenieStart",
            &[
                (
                    "direction",
                    if is_minimized {
                        "restore".to_owned()
                    } else {
                        "minimize".to_owned()
                    },
                ),
                ("hwnd", format!("{:#x}", window.hwnd)),
                ("pid", window.pid.to_string()),
            ],
        );
        // Drive frames from the dock's VSync producer (DwmFlush / monitor refresh
        // rate) instead of a fixed 10 ms timer.
        self.last_frame.get_or_insert(now);
        self.set_animating(true);
        true
    }

    pub(super) fn tick_genie(&mut self) {
        let Some(Transition {
            window,
            monitor,
            stage,
            started,
        }) = self.genie.take()
        else {
            return;
        };
        // Close stages are the exception: their window is *supposed* to be
        // destroyed while they run, so the liveness guard must not drop them.
        let awaiting_close = matches!(stage, Stage::AwaitingClose { .. } | Stage::Closing { .. });
        if (!awaiting_close && !window.live()) || self.genie_monitor() != monitor {
            return;
        }
        if !self.genie_enabled() {
            self.genie = Some(Transition {
                window,
                monitor,
                stage,
                started,
            });
            self.cancel_genie(!self.session_locked && !self.display_off);
            return;
        }
        let now = Instant::now();
        let was_capturing = matches!(stage, Stage::Capturing { .. });
        match step(window, monitor, stage, now) {
            Ok(StepOutcome::MinimizeComplete { image, expires }) => {
                // Park the snapshot per window; the next restore of this window
                // can animate from it even if other apps were minimized since.
                self.cache_image(window, monitor, image, expires);
            }
            Ok(StepOutcome::CacheOnly { image, expires }) => {
                self.cache_image(window, monitor, image, expires);
            }
            Ok(StepOutcome::CloseComplete) => {}
            Ok(StepOutcome::RestoreComplete) => {
                // Keep our remembered foreground synchronized so an immediate
                // follow-up click sees this window as active even while
                // `GetForegroundWindow` has not finished switching yet.
                self.record_restored_foreground(window.hwnd);
            }
            Ok(StepOutcome::RestoreAbandoned) => {
                // The handoff never confirmed a restored window; only native
                // resources were cleaned up, so do not report a foreground change.
            }
            Ok(StepOutcome::RefusedMinimize) => {
                self.genie_cache.retain(|cached| cached.window != window);
            }
            Ok(StepOutcome::Continue(stage)) => {
                if was_capturing && let Stage::Minimizing { image, .. } = &stage {
                    // Cache when the minimize starts, so restoring during or right
                    // after the animation always finds a snapshot.
                    self.cache_image(window, monitor, image.clone(), now + SNAPSHOT_LIFETIME);
                }
                self.genie = Some(Transition {
                    window,
                    monitor,
                    stage,
                    started,
                });
            }
            Ok(StepOutcome::Abort) => {}
            Err(error) => {
                log_error("rendering transition", &error);
                if matches!(
                    error.code(),
                    DXGI_ERROR_DEVICE_REMOVED
                        | DXGI_ERROR_DEVICE_RESET
                        | DXGI_ERROR_DEVICE_HUNG
                        | DXGI_ERROR_DRIVER_INTERNAL_ERROR
                ) {
                    // Cached snapshots belong to the lost device; drop them so a
                    // later restore does not keep failing on stale textures.
                    self.genie_cache.clear();
                    *RENDERER
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = Renderer::Disabled;
                    if let Ok(mut slot) = RENDERER_LAST_ATTEMPT.lock() {
                        *slot = None;
                    }
                    update_renderer(&self.settings);
                }
            }
        }
    }
}

fn step(
    window: Window,
    monitor: RECT,
    stage: Stage,
    now: Instant,
) -> windows::core::Result<StepOutcome> {
    match stage {
        Stage::Capturing {
            result,
            _cancel,
            mut geometry,
            deadline,
            dock_hwnd,
            last_foreground,
            close_after,
        } => {
            // A close click keeps its intent even if focus moved during the
            // capture; a minimize click whose foreground was lost is aborted
            // (the user has moved on to another app).
            if !close_after
                && (!window.foreground_for_toggle(dock_hwnd, last_foreground) || window.minimized())
            {
                genie_abort_log("capturing", "foreground-lost", window);
                return Ok(StepOutcome::Abort);
            }
            if window.capture_excluded() {
                genie_abort_log("capturing", "capture-excluded", window);
                capture_fallback(window, close_after, dock_hwnd, last_foreground);
                return Ok(StepOutcome::Abort);
            }
            match result.try_recv() {
                Ok(Ok(Some(mut image))) => {
                    // Refresh geometry from the window's *current* bounds
                    // instead of aborting over minor DWM settle jitter right
                    // after a restore (placement rects move for a few frames
                    // after activation). A size change invalidates the
                    // captured pixels, so that still falls back to native —
                    // but the snapshot is kept for the next restore.
                    let Some((bounds_rect, _)) = window
                        .bounds()
                        .and_then(|bounds| clamp_window_rect_to_monitor(bounds, monitor))
                    else {
                        genie_abort_log("capturing", "bounds-unavailable", window);
                        capture_fallback(window, close_after, dock_hwnd, last_foreground);
                        return Ok(StepOutcome::CacheOnly {
                            image,
                            expires: now + SNAPSHOT_LIFETIME,
                        });
                    };
                    let captured_size = (
                        geometry.rect.right - geometry.rect.left,
                        geometry.rect.bottom - geometry.rect.top,
                    );
                    let current_size = (
                        bounds_rect.right - bounds_rect.left,
                        bounds_rect.bottom - bounds_rect.top,
                    );
                    if captured_size != current_size {
                        genie_abort_log("capturing", "size-changed", window);
                        capture_fallback(window, close_after, dock_hwnd, last_foreground);
                        return Ok(StepOutcome::CacheOnly {
                            image,
                            expires: now + SNAPSHOT_LIFETIME,
                        });
                    }
                    geometry.rect = bounds_rect;
                    if let Some(placement) = window.placement() {
                        image.placement = placement;
                    }
                    let first_frame =
                        Overlay::new(&image.gpu, geometry.surface()).and_then(|overlay| {
                            overlay
                                .draw_first(
                                    &image.gpu,
                                    &image.snapshot,
                                    geometry.rect,
                                    geometry.point,
                                    geometry.edge,
                                    0.0,
                                )
                                .map(|presented| presented.then_some(overlay))
                        });
                    let overlay = match first_frame {
                        Ok(Some(overlay)) => overlay,
                        Ok(None) => {
                            genie_abort_log("capturing", "first-frame-not-presented", window);
                            capture_fallback(window, close_after, dock_hwnd, last_foreground);
                            return Ok(StepOutcome::CacheOnly {
                                image,
                                expires: now + SNAPSHOT_LIFETIME,
                            });
                        }
                        Err(error) => {
                            capture_fallback(window, close_after, dock_hwnd, last_foreground);
                            return Err(error);
                        }
                    };
                    overlay.show();
                    // Suppress Windows' native DWM minimize animation before
                    // `ShowWindow(SW_MINIMIZE)` so it cannot fight Genie or race
                    // with an immediate follow-up restore. If the target's DWM
                    // policy cannot be read or disabled, drop the overlay and let
                    // the platform play its own single native animation.
                    let suppression = TransitionSuppression::disable(window);
                    if !suppression.safe() {
                        genie_abort_log("capturing", "suppression-unsafe", window);
                        capture_fallback(window, close_after, dock_hwnd, last_foreground);
                        return Ok(StepOutcome::CacheOnly {
                            image,
                            expires: now + SNAPSHOT_LIFETIME,
                        });
                    }
                    if close_after {
                        // Post the close and wait for the window to actually
                        // destroy itself before animating: a save prompt keeps
                        // it alive, and shrinking a snapshot over a live
                        // prompt would hide the very dialog the user must see.
                        super::tracker::close_window_verified(window.hwnd, window.pid);
                        let close_start = Instant::now();
                        return Ok(StepOutcome::Continue(Stage::AwaitingClose {
                            image,
                            overlay,
                            _suppression: suppression,
                            geometry,
                            started: close_start,
                            deadline: close_start + CLOSE_SETTLE_LIMIT,
                        }));
                    }
                    window.minimize(dock_hwnd, last_foreground);
                    // Cross-process `ShowWindow(SW_MINIMIZE)` can update `IsIconic`
                    // asynchronously a few milliseconds later; let `Stage::Minimizing`
                    // observe the transition within `MINIMIZE_SETTLE` instead of
                    // aborting immediately here.
                    Ok(StepOutcome::Continue(Stage::Minimizing {
                        image,
                        overlay,
                        _suppression: suppression,
                        geometry,
                        start: Instant::now(),
                        minimized_confirmed: window.minimized(),
                    }))
                }
                Err(TryRecvError::Empty) => {
                    if now >= deadline {
                        opentaskbar_core::log::info("Genie: capture aborted (deadline)");
                        genie_abort_log("capturing", "capture-deadline", window);
                        capture_fallback(window, close_after, dock_hwnd, last_foreground);
                        return Ok(StepOutcome::Abort);
                    }
                    Ok(StepOutcome::Continue(Stage::Capturing {
                        result,
                        _cancel,
                        geometry,
                        deadline,
                        dock_hwnd,
                        last_foreground,
                        close_after,
                    }))
                }
                Ok(Err(error)) => {
                    capture_fallback(window, close_after, dock_hwnd, last_foreground);
                    Err(error)
                }
                Ok(Ok(None)) | Err(TryRecvError::Disconnected) => {
                    genie_abort_log("capturing", "capture-produced-no-frame", window);
                    capture_fallback(window, close_after, dock_hwnd, last_foreground);
                    Ok(StepOutcome::Abort)
                }
            }
        }
        Stage::Minimizing {
            image,
            overlay,
            _suppression,
            geometry,
            start,
            minimized_confirmed,
        } => {
            let elapsed = now.duration_since(start);
            let confirmed =
                match minimize_settle_decision(minimized_confirmed, window.minimized(), elapsed) {
                    MinimizeSettle::Continue { confirmed } => confirmed,
                    MinimizeSettle::RestoredExternally => return Ok(StepOutcome::Abort),
                    MinimizeSettle::Refused => return Ok(StepOutcome::RefusedMinimize),
                };
            if elapsed >= TRAVEL {
                return Ok(StepOutcome::MinimizeComplete {
                    image,
                    expires: now + SNAPSHOT_LIFETIME,
                });
            }
            let progress = ease_in_out(elapsed.as_secs_f32() / TRAVEL.as_secs_f32());
            overlay.draw(
                &image.gpu,
                &image.snapshot,
                geometry.rect,
                geometry.point,
                geometry.edge,
                progress,
            )?;
            Ok(StepOutcome::Continue(Stage::Minimizing {
                image,
                overlay,
                _suppression,
                geometry,
                start,
                minimized_confirmed: confirmed,
            }))
        }
        Stage::AwaitingClose {
            image,
            overlay,
            _suppression,
            geometry,
            started,
            deadline,
        } => {
            let elapsed = now.duration_since(started);
            match close_settle_decision(!window.live(), elapsed) {
                CloseSettle::Destroyed => {
                    overlay.show();
                    Ok(StepOutcome::Continue(Stage::Closing {
                        image,
                        overlay,
                        _suppression,
                        geometry,
                        start: now,
                    }))
                }
                CloseSettle::Refused => {
                    genie_abort_log("closing", "close-refused", window);
                    Ok(StepOutcome::CacheOnly {
                        image,
                        expires: now + SNAPSHOT_LIFETIME,
                    })
                }
                CloseSettle::Wait => Ok(StepOutcome::Continue(Stage::AwaitingClose {
                    image,
                    overlay,
                    _suppression,
                    geometry,
                    started,
                    deadline,
                })),
            }
        }
        Stage::Closing {
            image,
            overlay,
            _suppression,
            geometry,
            start,
        } => {
            let elapsed = now.duration_since(start);
            if elapsed >= TRAVEL {
                return Ok(StepOutcome::CloseComplete);
            }
            let progress = ease_in_out(elapsed.as_secs_f32() / TRAVEL.as_secs_f32());
            overlay.draw(
                &image.gpu,
                &image.snapshot,
                geometry.rect,
                geometry.point,
                geometry.edge,
                progress,
            )?;
            Ok(StepOutcome::Continue(Stage::Closing {
                image,
                overlay,
                _suppression,
                geometry,
                start,
            }))
        }
        Stage::Restoring {
            image,
            overlay,
            _suppression,
            geometry,
            start,
            mut foreground,
            dock_hwnd,
        } => {
            if !window.minimized()
                || restore_interrupted_by_foreground(
                    &mut foreground,
                    foreground_hwnd(),
                    dock_hwnd,
                    window.hwnd,
                )
            {
                return Ok(StepOutcome::Abort);
            }
            let elapsed = now.duration_since(start);
            if elapsed >= TRAVEL {
                // Present the exact unwarped final frame (`progress = 0.0`) so
                // the overlay matches the target window's screen rect 1:1 before
                // restoring the real HWND underneath it.
                let final_frame = overlay.draw_first(
                    &image.gpu,
                    &image.snapshot,
                    geometry.rect,
                    geometry.point,
                    geometry.edge,
                    0.0,
                );
                match final_frame {
                    Ok(true) => {
                        // `activate_window` is called exactly once here; the
                        // CompletingRestore stage never restores it again.
                        super::tracker::activate_window(window.hwnd);
                        return Ok(StepOutcome::Continue(Stage::CompletingRestore {
                            overlay,
                            _suppression,
                            started: now,
                            unminimized_seen: !window.minimized(),
                            post_unminimize_frames: 0,
                        }));
                    }
                    Ok(false) => {
                        opentaskbar_core::log::warn(
                            "Genie: final restore frame was not presented; using native restore",
                        );
                    }
                    Err(error) => {
                        log_error("presenting final restore frame", &error);
                    }
                }
                // The final frame is unusable: tear the overlay down (which also
                // restores the window's DWM transitions) before the native
                // restore so nothing transparent can be left covering the app.
                drop(overlay);
                drop(_suppression);
                if window.live() && window.minimized() {
                    super::tracker::activate_window(window.hwnd);
                }
                return Ok(StepOutcome::RestoreComplete);
            }
            let progress = 1.0 - ease_in_out(elapsed.as_secs_f32() / TRAVEL.as_secs_f32());
            if let Err(error) = overlay.draw(
                &image.gpu,
                &image.snapshot,
                geometry.rect,
                geometry.point,
                geometry.edge,
                progress,
            ) {
                super::tracker::activate_window(window.hwnd);
                return Err(error);
            }
            Ok(StepOutcome::Continue(Stage::Restoring {
                image,
                overlay,
                _suppression,
                geometry,
                start,
                foreground,
                dock_hwnd,
            }))
        }
        Stage::CompletingRestore {
            overlay,
            _suppression,
            started,
            unminimized_seen,
            post_unminimize_frames,
        } => {
            let elapsed = now.duration_since(started);
            match restore_handoff_decision(
                unminimized_seen,
                window.minimized(),
                post_unminimize_frames,
                elapsed,
            ) {
                RestoreHandoff::Complete => Ok(StepOutcome::RestoreComplete),
                RestoreHandoff::Continue {
                    unminimized_seen,
                    post_unminimize_frames,
                } => Ok(StepOutcome::Continue(Stage::CompletingRestore {
                    overlay,
                    _suppression,
                    started,
                    unminimized_seen,
                    post_unminimize_frames,
                })),
                RestoreHandoff::TimedOut => {
                    // The window refused to un-minimize within the cap. Release
                    // the overlay/suppression and perform one native restore so
                    // the app can never stay invisible or inert.
                    drop(overlay);
                    drop(_suppression);
                    if window.live() && window.minimized() {
                        super::tracker::activate_window(window.hwnd);
                    }
                    Ok(StepOutcome::RestoreAbandoned)
                }
                RestoreHandoff::Cancelled => Ok(StepOutcome::Abort),
            }
        }
    }
}

fn log_error(operation: &str, error: &windows::core::Error) {
    opentaskbar_core::log::warn(format!("Genie: {operation} ({:#010x})", error.code().0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genie_surface_includes_the_neck_outside_the_source_bounds() {
        let rect = RECT {
            left: -400,
            top: 30,
            right: -200,
            bottom: 180,
        };
        let bottom = Geometry {
            rect,
            point: (-450, 220),
            edge: DockEdge::Bottom,
        }
        .surface();
        assert!(bottom.left < -450 && bottom.bottom > 220);
        let side = Geometry {
            rect,
            point: (-470, 195),
            edge: DockEdge::Left,
        }
        .surface();
        assert!(side.left <= -470 && side.bottom > 195 + 19);
    }

    #[test]
    fn clamp_window_rect_accepts_maximized_overhang_and_rejects_other_monitors() {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        // Fully contained window: untouched.
        let inner = RECT {
            left: 100,
            top: 100,
            right: 900,
            bottom: 700,
        };
        assert_eq!(
            clamp_window_rect_to_monitor(inner, monitor),
            Some((inner, false))
        );
        // Maximized / fractional-DPI window overhanging monitor edges by 8 px: clamped.
        let maximized = RECT {
            left: -8,
            top: -8,
            right: 1928,
            bottom: 1088,
        };
        assert_eq!(
            clamp_window_rect_to_monitor(maximized, monitor),
            Some((monitor, true))
        );
        // Window on a secondary monitor: rejected.
        let other = RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
        };
        assert_eq!(clamp_window_rect_to_monitor(other, monitor), None);
    }

    #[test]
    fn foreground_toggle_falls_back_on_null_or_dock_foreground() {
        const DOCK: usize = 0x10;
        const OWN_FLYOUT: usize = 0x11;
        const APP: usize = 0x20;
        const APP_DIALOG: usize = 0x21;
        const OTHER: usize = 0x30;
        assert!(is_foreground_for_toggle(APP, false, DOCK, OTHER, APP, APP));
        assert!(is_foreground_for_toggle(0, false, DOCK, APP, APP, APP));
        assert!(is_foreground_for_toggle(DOCK, true, DOCK, APP, APP, APP));
        assert!(is_foreground_for_toggle(
            OWN_FLYOUT, true, DOCK, APP, APP, APP
        ));
        assert!(is_foreground_for_toggle(
            APP_DIALOG, false, DOCK, OTHER, APP, APP
        ));
        assert!(!is_foreground_for_toggle(
            OTHER, false, DOCK, APP, APP, OTHER
        ));
        assert!(!is_foreground_for_toggle(0, false, DOCK, 0, APP, 0));
    }

    #[test]
    fn restore_foreground_adopts_settled_window_and_interrupts_only_on_user_switch() {
        const DOCK: usize = 0x10;
        const TARGET: usize = 0x20;
        const BG: usize = 0x30;
        const SWITCHED: usize = 0x40;

        // Started while foreground was transiently 0; Windows settles onto BG -> adopt, do not abort.
        let mut tracked = 0;
        assert!(!restore_interrupted_by_foreground(
            &mut tracked,
            0,
            DOCK,
            TARGET
        ));
        assert!(!restore_interrupted_by_foreground(
            &mut tracked,
            DOCK,
            DOCK,
            TARGET
        ));
        assert!(!restore_interrupted_by_foreground(
            &mut tracked,
            BG,
            DOCK,
            TARGET
        ));
        assert_eq!(tracked, BG);
        // Same settled background window or target itself -> continue.
        assert!(!restore_interrupted_by_foreground(
            &mut tracked,
            BG,
            DOCK,
            TARGET
        ));
        assert!(!restore_interrupted_by_foreground(
            &mut tracked,
            TARGET,
            DOCK,
            TARGET
        ));
        // User actively switches to a third app -> interrupt.
        assert!(restore_interrupted_by_foreground(
            &mut tracked,
            SWITCHED,
            DOCK,
            TARGET
        ));
    }

    #[test]
    fn minimize_settle_tolerates_async_minimize_and_detects_refusal_or_restore() {
        assert_eq!(
            minimize_settle_decision(false, false, Duration::from_millis(20)),
            MinimizeSettle::Continue { confirmed: false }
        );
        assert_eq!(
            minimize_settle_decision(false, true, Duration::from_millis(35)),
            MinimizeSettle::Continue { confirmed: true }
        );
        assert_eq!(
            minimize_settle_decision(true, false, Duration::from_millis(120)),
            MinimizeSettle::RestoredExternally
        );
        assert_eq!(
            minimize_settle_decision(false, false, MINIMIZE_SETTLE),
            MinimizeSettle::Refused
        );
    }

    #[test]
    fn close_settle_waits_for_destruction_then_refuses() {
        // Still alive inside the grace window: keep waiting (slow shutdown).
        assert_eq!(
            close_settle_decision(false, Duration::from_millis(20)),
            CloseSettle::Wait
        );
        // Destroyed at any point: the snapshot may shrink into the icon.
        assert_eq!(
            close_settle_decision(true, Duration::from_millis(20)),
            CloseSettle::Destroyed
        );
        assert_eq!(
            close_settle_decision(true, CLOSE_SETTLE_LIMIT),
            CloseSettle::Destroyed
        );
        // Still alive at the limit: the close was refused (e.g. save
        // prompt) — the animation must abort, never hide the window.
        assert_eq!(
            close_settle_decision(false, CLOSE_SETTLE_LIMIT),
            CloseSettle::Refused
        );
    }

    #[test]
    fn capture_slots_reclaim_stalled_workers_and_ignore_stale_releases() {
        let mut slots = CaptureSlots::new();
        let t0 = Instant::now();
        let (idx0, gen0, reclaimed0) = slots.try_acquire(t0).expect("slot 0");
        let (idx1, gen1, reclaimed1) = slots
            .try_acquire(t0 + Duration::from_millis(50))
            .expect("slot 1");
        assert!(!reclaimed0 && !reclaimed1 && idx0 != idx1);
        // Full while both slots are fresh.
        assert!(slots.try_acquire(t0 + Duration::from_secs(1)).is_none());
        // Once the oldest slot exceeds `CAPTURE_STALE_LIMIT`, it is reclaimed cleanly.
        let (reclaimed_idx, new_gen, reclaimed) = slots
            .try_acquire(t0 + CAPTURE_STALE_LIMIT)
            .expect("reclaim stale slot");
        assert!(reclaimed);
        assert_eq!(reclaimed_idx, idx0);
        assert_ne!(new_gen, gen0);
        // A late drop of the hung worker's old generation must not free the reclaimed slot.
        slots.release(idx0, gen0);
        assert!(
            slots
                .try_acquire(t0 + CAPTURE_STALE_LIMIT + Duration::from_millis(10))
                .is_none()
        );
        // Releasing with the current generation frees the slot again.
        slots.release(reclaimed_idx, new_gen);
        slots.release(idx1, gen1);
        assert!(
            slots
                .try_acquire(t0 + CAPTURE_STALE_LIMIT + Duration::from_millis(20))
                .is_some()
        );
    }

    #[test]
    fn restore_handoff_waits_for_unminimize_and_one_vsync_frame_with_safety_cap() {
        // Case 1: synchronous un-minimize already observed when entering CompletingRestore.
        // Next VSync tick (after 1 composition frame) completes immediately.
        assert_eq!(
            restore_handoff_decision(true, false, 0, Duration::from_millis(16)),
            RestoreHandoff::Complete
        );

        // Case 2: cross-process ShowWindow(SW_RESTORE) hasn't flipped IsIconic yet.
        assert_eq!(
            restore_handoff_decision(false, true, 0, Duration::from_millis(8)),
            RestoreHandoff::Continue {
                unminimized_seen: false,
                post_unminimize_frames: 0,
            }
        );
        // Once IsIconic flips to false, hold for 1 full VSync composition frame.
        assert_eq!(
            restore_handoff_decision(false, false, 0, Duration::from_millis(16)),
            RestoreHandoff::Continue {
                unminimized_seen: true,
                post_unminimize_frames: 0,
            }
        );
        // Following VSync tick completes the handoff cleanly.
        assert_eq!(
            restore_handoff_decision(true, false, 0, Duration::from_millis(32)),
            RestoreHandoff::Complete
        );

        // Case 3: wedged window refuses to un-minimize -> timeout is distinct
        // from a successful restore.
        assert_eq!(
            restore_handoff_decision(false, true, 0, RESTORE_HANDOFF_LIMIT),
            RestoreHandoff::TimedOut
        );
    }

    #[test]
    fn restore_handoff_cancels_when_a_newer_minimize_supersedes_it() {
        // The window un-minimized, then became iconic again before the handoff
        // completed: a newer user action owns the window now.
        assert_eq!(
            restore_handoff_decision(true, true, 0, Duration::from_millis(16)),
            RestoreHandoff::Cancelled
        );
        assert_eq!(
            restore_handoff_decision(true, true, 0, RESTORE_HANDOFF_LIMIT),
            RestoreHandoff::Cancelled
        );
    }

    #[test]
    fn restore_handoff_delays_timeout_on_the_first_frames() {
        assert_eq!(
            restore_handoff_decision(false, true, 0, Duration::from_millis(100)),
            RestoreHandoff::Continue {
                unminimized_seen: false,
                post_unminimize_frames: 0,
            }
        );
    }

    #[test]
    fn placement_snapshot_distinguishes_normal_and_maximized_restore_targets() {
        let normal_rect = RECT {
            left: 100,
            top: 100,
            right: 900,
            bottom: 700,
        };
        let normal = WindowPlacementSnapshot {
            normal_position: normal_rect,
            maximized: false,
        };
        let maximized = WindowPlacementSnapshot {
            normal_position: normal_rect,
            maximized: true,
        };
        assert_ne!(normal, maximized);
        assert_eq!(
            maximized,
            WindowPlacementSnapshot {
                normal_position: normal_rect,
                maximized: true,
            }
        );
    }

    #[test]
    fn expired_genie_snapshots_are_evicted_and_their_capacity_released() {
        let expired = Instant::now();
        let now = expired + Duration::from_secs(1);
        let mut cache = vec![
            ("expired", expired),
            ("live", now + SNAPSHOT_LIFETIME),
            ("expiring-now", now),
        ];
        evict_expired(&mut cache, now, |entry| entry.1);
        assert_eq!(cache, vec![("live", now + SNAPSHOT_LIFETIME)]);
        // Once the TTL passes for the last one the buffer itself is returned.
        evict_expired(&mut cache, now + SNAPSHOT_LIFETIME, |entry| entry.1);
        assert_eq!(cache, Vec::new());
        assert_eq!(cache.capacity(), 0);
    }

    #[test]
    fn genie_is_wanted_only_with_the_effect_on_and_motion_allowed() {
        let mut settings = opentaskbar_core::settings::DockSettings {
            genie_effect: true,
            animations_enabled: true,
            focus_mode: false,
            ..Default::default()
        };
        assert!(genie_wanted(&settings));
        settings.focus_mode = true;
        assert!(!genie_wanted(&settings));
        settings.focus_mode = false;
        settings.animations_enabled = false;
        assert!(!genie_wanted(&settings));
        settings.animations_enabled = true;
        settings.genie_effect = false;
        assert!(!genie_wanted(&settings));
    }
}
