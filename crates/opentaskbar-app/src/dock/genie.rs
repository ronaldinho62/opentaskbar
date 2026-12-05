//! Draws a disposable snapshot around the existing Win32 window action.

mod gpu;

use super::{DockEdge, DockState, effective_edge};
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
    Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowDisplayAffinity, GetWindowPlacement,
        GetWindowThreadProcessId, IsIconic, SW_MINIMIZE, ShowWindow, WDA_NONE, WINDOWPLACEMENT,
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

enum Renderer {
    Disabled,
    Preparing(Receiver<windows::core::Result<Arc<Gpu>>>),
    Ready(Arc<Gpu>),
    Unavailable,
}

pub(super) fn update_renderer(settings: &opentaskbar_core::settings::DockSettings) {
    let mut renderer = RENDERER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !settings.genie_effect || !settings.animations_enabled || settings.focus_mode {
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
        is_foreground_for_toggle(foreground_hwnd(), dock_hwnd, last_foreground, self.hwnd)
    }

    fn capture_excluded(self) -> bool {
        let mut affinity = WDA_NONE;
        // SAFETY: Win32 validates the HWND and writes into a local value.
        let read = unsafe { GetWindowDisplayAffinity(self.hwnd().0, &raw mut affinity) };
        read != 0 && affinity != WDA_NONE
    }

    fn normal_position(self) -> Option<RECT> {
        let mut placement = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        // SAFETY: the structure is initialized to its documented size before Win32 fills it.
        let success = unsafe { GetWindowPlacement(self.hwnd().0, &raw mut placement) };
        let rect = placement.rcNormalPosition;
        (success != 0).then_some(RECT {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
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
            DockEdge::Bottom => (MOUTH_MARGIN, 0),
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
    normal_position: RECT,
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
    },
    Minimizing {
        image: Image,
        overlay: Overlay,
        geometry: Geometry,
        start: Instant,
        minimized_confirmed: bool,
    },
    Restoring {
        image: Image,
        overlay: Overlay,
        geometry: Geometry,
        start: Instant,
        foreground: usize,
        dock_hwnd: usize,
    },
}

enum StepOutcome {
    Continue(Stage),
    MinimizeComplete { image: Image, expires: Instant },
    RestoreComplete,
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
/// NULL foreground (right after restore) or the dock HWND as falling back to the
/// last known external foreground app.
#[must_use]
fn is_foreground_for_toggle(
    live_fg: usize,
    dock_hwnd: usize,
    last_foreground: usize,
    window_hwnd: usize,
) -> bool {
    let effective = if live_fg == 0 || live_fg == dock_hwnd {
        last_foreground
    } else {
        live_fg
    };
    effective == window_hwnd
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
    let Some(normal_position) = window.normal_position() else {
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
                        normal_position,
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
        let (_, pill_top, _, pill_height) = self.live_pill_geometry();
        let scroll = self.live_scroll_metrics();
        let center = self.slot_centers(&scroll, false)[index] + slot.slide_x;
        if slot.is_exiting() || center < scroll.vp_left || center > scroll.vp_right {
            return None;
        }
        let icon_size = self.size_profile().icon;
        let (_, icon_bottom, _) =
            super::app_icon_vertical_metrics(pill_top, pill_height, icon_size);
        let icon_center = icon_bottom - self.slot_lift(slot) - icon_size * slot.scale * 0.5;
        let (left, top, right, bottom) = self.dock_screen_rect();
        let x =
            left + ((center * self.dpi).round() + self.dcomp.root_x.get().unwrap_or(0.0)) as i32;
        let y = top
            + ((icon_center * self.dpi).round() + self.dcomp.root_y.get().unwrap_or(0.0)) as i32;

        // The native window clips the DirectComposition tree, including on side docks.
        // A slot outside that clip cannot serve as the visible end of the animation.
        let monitor = self.genie_monitor();
        (left.max(monitor.left) <= x
            && x < right.min(monitor.right)
            && top.max(monitor.top) <= y
            && y < bottom.min(monitor.bottom))
        .then_some(((x, y), effective_edge(&self.settings)))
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
                    ..
                } => transition.window.minimize(dock_hwnd, last_foreground),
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
            }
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

    fn try_genie(&mut self, window: Window, point: (i32, i32), edge: DockEdge) -> bool {
        // Retry a failed or stuck GPU init on each attempt (throttled inside),
        // so a transient device loss cannot disable Genie until restart.
        update_renderer(&self.settings);
        let monitor = self.genie_monitor();
        let now = Instant::now();
        // While this window already has a healthy transition in flight, swallow
        // further clicks instead of tearing the overlay down and starting a new
        // capture. A stalled transition (VSync stopped, capture hung) must not
        // swallow clicks forever: past the timeout it is abandoned below.
        if let Some(transition) = &self.genie
            && transition.window == window
            && now.duration_since(transition.started) < TRANSITION_TIMEOUT
        {
            return true;
        }
        let dock_hwnd = self.hwnd;
        let last_foreground = self.keyboard_target_hwnd;
        let is_minimized = window.minimized();
        if !is_minimized && !window.foreground_for_toggle(dock_hwnd, last_foreground) {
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
                return false;
            };
            if window.capture_excluded() || window.normal_position() != Some(image.normal_position)
            {
                return false;
            }
            let geometry = Geometry {
                rect: image.rect,
                point,
                edge,
            };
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
                Ok(None) => return false,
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
                return false;
            };
            let geometry = Geometry { rect, point, edge };
            let deadline = now + PREPARE_LIMIT;
            let Some((result, cancel)) = start_capture(
                window,
                rect,
                was_clamped,
                dock_hwnd,
                last_foreground,
                deadline,
            ) else {
                return false;
            };
            Stage::Capturing {
                result,
                _cancel: cancel,
                geometry,
                deadline,
                dock_hwnd,
                last_foreground,
            }
        };
        self.genie = Some(Transition {
            window,
            monitor,
            stage,
            started: now,
        });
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
        if !window.live() || self.genie_monitor() != monitor {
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
            Ok(StepOutcome::RestoreComplete) => {
                // Keep our remembered foreground synchronized so an immediate
                // follow-up click sees this window as active even while
                // `GetForegroundWindow` has not finished switching yet.
                self.record_restored_foreground(window.hwnd);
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
            geometry,
            deadline,
            dock_hwnd,
            last_foreground,
        } => {
            if !window.foreground_for_toggle(dock_hwnd, last_foreground) || window.minimized() {
                return Ok(StepOutcome::Abort);
            }
            if window.capture_excluded() {
                window.minimize(dock_hwnd, last_foreground);
                return Ok(StepOutcome::Abort);
            }
            match result.try_recv() {
                Ok(Ok(Some(image))) => {
                    // Use the captured geometry (or refreshed bounds if still on
                    // this monitor) rather than aborting over minor DWM settle jitter
                    // right after a restore.
                    if window.bounds().is_none_or(|bounds| {
                        clamp_window_rect_to_monitor(bounds, monitor).is_none()
                    }) || window.normal_position() != Some(image.normal_position)
                    {
                        window.minimize(dock_hwnd, last_foreground);
                        return Ok(StepOutcome::Abort);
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
                            window.minimize(dock_hwnd, last_foreground);
                            return Ok(StepOutcome::Abort);
                        }
                        Err(error) => {
                            window.minimize(dock_hwnd, last_foreground);
                            return Err(error);
                        }
                    };
                    overlay.show();
                    window.minimize(dock_hwnd, last_foreground);
                    // Cross-process `ShowWindow(SW_MINIMIZE)` can update `IsIconic`
                    // asynchronously a few milliseconds later; let `Stage::Minimizing`
                    // observe the transition within `MINIMIZE_SETTLE` instead of
                    // aborting immediately here.
                    Ok(StepOutcome::Continue(Stage::Minimizing {
                        image,
                        overlay,
                        geometry,
                        start: Instant::now(),
                        minimized_confirmed: window.minimized(),
                    }))
                }
                Err(TryRecvError::Empty) => {
                    if now >= deadline {
                        opentaskbar_core::log::info("Genie: capture aborted (deadline)");
                        window.minimize(dock_hwnd, last_foreground);
                        return Ok(StepOutcome::Abort);
                    }
                    Ok(StepOutcome::Continue(Stage::Capturing {
                        result,
                        _cancel,
                        geometry,
                        deadline,
                        dock_hwnd,
                        last_foreground,
                    }))
                }
                Ok(Err(error)) => {
                    window.minimize(dock_hwnd, last_foreground);
                    Err(error)
                }
                Ok(Ok(None)) | Err(TryRecvError::Disconnected) => {
                    window.minimize(dock_hwnd, last_foreground);
                    Ok(StepOutcome::Abort)
                }
            }
        }
        Stage::Minimizing {
            image,
            overlay,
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
                geometry,
                start,
                minimized_confirmed: confirmed,
            }))
        }
        Stage::Restoring {
            image,
            overlay,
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
                super::tracker::activate_window(window.hwnd);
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
                geometry,
                start,
                foreground,
                dock_hwnd,
            }))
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
        const APP: usize = 0x20;
        const OTHER: usize = 0x30;
        assert!(is_foreground_for_toggle(APP, DOCK, OTHER, APP));
        assert!(is_foreground_for_toggle(0, DOCK, APP, APP));
        assert!(is_foreground_for_toggle(DOCK, DOCK, APP, APP));
        assert!(!is_foreground_for_toggle(OTHER, DOCK, APP, APP));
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
}
