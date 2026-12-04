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
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::{
    Foundation::RECT as RawRect,
    Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowDisplayAffinity, GetWindowPlacement,
        GetWindowThreadProcessId, IsIconic, KillTimer, SW_MINIMIZE, SetTimer, ShowWindow, WDA_NONE,
        WINDOWPLACEMENT,
    },
};

pub(super) const TIMER: usize = 15;
const PREPARE_LIMIT: Duration = Duration::from_millis(150);
const TRAVEL: Duration = Duration::from_millis(420);
const SNAPSHOT_LIFETIME: Duration = Duration::from_secs(5);
static CAPTURE_BUSY: AtomicBool = AtomicBool::new(false);
static RENDERER: Mutex<Renderer> = Mutex::new(Renderer::Disabled);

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
    let Ok(mut renderer) = RENDERER.lock() else {
        return;
    };
    if !settings.genie_effect || !settings.animations_enabled || settings.focus_mode {
        *renderer = Renderer::Disabled;
        return;
    }
    if !matches!(*renderer, Renderer::Disabled) {
        return;
    }
    let (send, receive) = channel();
    *renderer = match std::thread::Builder::new()
        .name("genie-renderer".into())
        .spawn(move || drop(send.send(Gpu::new().map(Arc::new))))
    {
        Ok(_) => Renderer::Preparing(receive),
        Err(error) => {
            opentaskbar_core::log::warn(format!("Genie: starting renderer preparation: {error}"));
            Renderer::Unavailable
        }
    };
}

fn renderer() -> Option<Arc<Gpu>> {
    let mut renderer = RENDERER.lock().ok()?;
    if let Renderer::Preparing(receive) = &*renderer {
        *renderer = match receive.try_recv() {
            Ok(Ok(gpu)) => Renderer::Ready(gpu),
            Ok(Err(error)) => {
                log_error("preparing GPU", &error);
                Renderer::Unavailable
            }
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Renderer::Unavailable,
        };
    }
    match &*renderer {
        Renderer::Ready(gpu) => Some(Arc::clone(gpu)),
        _ => None,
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

    fn foreground(self) -> bool {
        foreground_hwnd() == self.hwnd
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

    fn minimize(self) {
        if self.live() && !self.minimized() && self.foreground() {
            // SAFETY: the HWND's process and current window state were just checked.
            unsafe {
                ShowWindow(self.hwnd().0, SW_MINIMIZE);
            }
        }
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

struct Image {
    gpu: Arc<Gpu>,
    snapshot: Snapshot,
    rect: RECT,
    normal_position: RECT,
}

enum Stage {
    Capturing {
        result: Receiver<windows::core::Result<Option<Image>>>,
        geometry: Geometry,
        deadline: Instant,
    },
    Minimizing {
        image: Image,
        overlay: Overlay,
        geometry: Geometry,
        start: Instant,
    },
    Cached {
        image: Image,
        expires: Instant,
    },
    Restoring {
        image: Image,
        overlay: Overlay,
        geometry: Geometry,
        start: Instant,
        foreground: usize,
    },
}

pub(super) struct Transition {
    window: Window,
    monitor: RECT,
    stage: Stage,
}

fn start_capture(
    window: Window,
    rect: RECT,
    deadline: Instant,
) -> Option<Receiver<windows::core::Result<Option<Image>>>> {
    let gpu = renderer()?;
    struct CapturePermit;
    impl Drop for CapturePermit {
        fn drop(&mut self) {
            CAPTURE_BUSY.store(false, Ordering::Release);
        }
    }
    if CAPTURE_BUSY.swap(true, Ordering::Acquire) {
        return None;
    }
    let permit = CapturePermit;
    let (send, receive) = channel();
    let worker = std::thread::Builder::new()
        .name("genie-capture".into())
        .spawn(move || {
            let _permit = permit;
            // SAFETY: this thread owns the COM apartment and balances successful initialization.
            let apartment = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() };
            let initialized = apartment.is_ok();
            let result = apartment.and_then(|()| capture_image(gpu, window, rect, deadline));
            drop(send.send(result));
            if initialized {
                // SAFETY: balances CoInitializeEx on the same thread after the capture closed.
                unsafe { CoUninitialize() };
            }
        });
    match worker {
        Ok(_) => Some(receive),
        Err(error) => {
            opentaskbar_core::log::warn(format!("Genie: could not start capture worker: {error}"));
            None
        }
    }
}

fn capture_image(
    gpu: Arc<Gpu>,
    window: Window,
    rect: RECT,
    deadline: Instant,
) -> windows::core::Result<Option<Image>> {
    if !GraphicsCaptureSession::IsSupported()? {
        return Ok(None);
    }
    if Instant::now() >= deadline
        || !window.live()
        || !window.foreground()
        || window.minimized()
        || window.capture_excluded()
    {
        return Ok(None);
    }
    let Some(normal_position) = window.normal_position() else {
        return Ok(None);
    };
    let capture = Capture::start(&gpu, window.hwnd())?;
    while Instant::now() < deadline {
        if let Some(snapshot) = capture.snapshot(&gpu)? {
            return Ok(Some(Image {
                gpu,
                snapshot,
                rect,
                normal_position,
            }));
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    Ok(None)
}

fn timer(dock: usize, interval_ms: u32) -> bool {
    // SAFETY: the dock HWND belongs to this thread and TIMER is reserved for Genie.
    unsafe { SetTimer(dock as _, TIMER, interval_ms, None) != 0 }
}

fn stop_timer(dock: usize) {
    // SAFETY: this removes only the Genie timer attached to the dock HWND.
    unsafe {
        KillTimer(dock as _, TIMER);
    }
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

    pub(super) fn cancel_genie(&mut self, finish_pending: bool) {
        if let Some(transition) = self.genie.take() {
            stop_timer(self.hwnd);
            if finish_pending {
                match transition.stage {
                    Stage::Capturing { .. } => transition.window.minimize(),
                    Stage::Restoring { foreground, .. }
                        if transition.window.live()
                            && transition.window.minimized()
                            && foreground == foreground_hwnd() =>
                    {
                        super::tracker::activate_window(transition.window.hwnd);
                    }
                    _ => {}
                }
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
        let monitor = self.genie_monitor();
        if let Some(transition) = &self.genie
            && transition.window == window
            && matches!(
                transition.stage,
                Stage::Capturing { .. } | Stage::Restoring { .. }
            )
        {
            return true;
        }
        let previous = self.genie.take();
        stop_timer(self.hwnd);
        let now = Instant::now();
        let stage = if window.minimized() {
            let Some(Transition {
                window: old,
                monitor: display,
                stage: Stage::Cached { image, expires },
            }) = previous
            else {
                return false;
            };
            if old != window
                || monitor != display
                || expires <= now
                || window.capture_excluded()
                || window.normal_position() != Some(image.normal_position)
            {
                return false;
            }
            let geometry = Geometry {
                rect: image.rect,
                point,
                edge,
            };
            let overlay = match Overlay::new(&image.gpu, geometry.surface()) {
                Ok(overlay) => overlay,
                Err(error) => {
                    log_error("preparing restore", &error);
                    return false;
                }
            };
            let foreground = foreground_hwnd();
            Stage::Restoring {
                image,
                overlay,
                geometry,
                start: Instant::now(),
                foreground,
            }
        } else {
            let Some(rect) = window.bounds().filter(|rect| {
                window.foreground()
                    && monitor.left <= rect.left
                    && monitor.top <= rect.top
                    && rect.right <= monitor.right
                    && rect.bottom <= monitor.bottom
            }) else {
                return false;
            };
            let geometry = Geometry { rect, point, edge };
            let deadline = now + PREPARE_LIMIT;
            let Some(result) = start_capture(window, rect, deadline) else {
                return false;
            };
            Stage::Capturing {
                result,
                geometry,
                deadline,
            }
        };
        if !timer(self.hwnd, 10) {
            opentaskbar_core::log::warn("Genie: could not start animation timer");
            return false;
        }
        self.genie = Some(Transition {
            window,
            monitor,
            stage,
        });
        true
    }

    pub(super) fn tick_genie(&mut self) {
        let Some(Transition {
            window,
            monitor,
            stage,
        }) = self.genie.take()
        else {
            stop_timer(self.hwnd);
            return;
        };
        if !window.live() || self.genie_monitor() != monitor {
            stop_timer(self.hwnd);
            return;
        }
        if !self.genie_enabled() {
            self.genie = Some(Transition {
                window,
                monitor,
                stage,
            });
            self.cancel_genie(!self.session_locked && !self.display_off);
            return;
        }
        let now = Instant::now();
        match step(window, stage, now) {
            Ok(Some(stage)) => {
                if matches!(stage, Stage::Cached { .. })
                    && !timer(self.hwnd, SNAPSHOT_LIFETIME.as_millis() as u32)
                {
                    stop_timer(self.hwnd);
                    return;
                }
                self.genie = Some(Transition {
                    window,
                    monitor,
                    stage,
                });
            }
            Ok(None) => stop_timer(self.hwnd),
            Err(error) => {
                log_error("rendering transition", &error);
                stop_timer(self.hwnd);
                if matches!(
                    error.code(),
                    DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_RESET
                ) {
                    if let Ok(mut renderer) = RENDERER.lock() {
                        *renderer = Renderer::Disabled;
                    }
                    update_renderer(&self.settings);
                }
            }
        }
    }
}

fn step(window: Window, stage: Stage, now: Instant) -> windows::core::Result<Option<Stage>> {
    match stage {
        Stage::Capturing {
            result,
            geometry,
            deadline,
        } => {
            if !window.foreground() || window.minimized() {
                return Ok(None);
            }
            if now >= deadline
                || window.bounds() != Some(geometry.rect)
                || window.capture_excluded()
            {
                window.minimize();
                return Ok(None);
            }
            match result.try_recv() {
                Ok(Ok(Some(image))) => {
                    let rect = geometry.rect;
                    let size = (rect.right - rect.left, rect.bottom - rect.top);
                    if image.snapshot.size != size
                        || window.normal_position() != Some(image.normal_position)
                    {
                        window.minimize();
                        return Ok(None);
                    }
                    let first_frame =
                        Overlay::new(&image.gpu, geometry.surface()).and_then(|overlay| {
                            overlay
                                .draw(
                                    &image.gpu,
                                    &image.snapshot,
                                    rect,
                                    geometry.point,
                                    geometry.edge,
                                    0.0,
                                )
                                .map(|presented| presented.then_some(overlay))
                        });
                    let overlay = match first_frame {
                        Ok(Some(overlay)) => overlay,
                        Ok(None) => {
                            window.minimize();
                            return Ok(None);
                        }
                        Err(error) => {
                            window.minimize();
                            return Err(error);
                        }
                    };
                    if Instant::now() >= deadline {
                        window.minimize();
                        return Ok(None);
                    }
                    overlay.show();
                    window.minimize();
                    if !window.minimized() {
                        return Ok(None);
                    }
                    Ok(Some(Stage::Minimizing {
                        image,
                        overlay,
                        geometry,
                        start: Instant::now(),
                    }))
                }
                Err(TryRecvError::Empty) => Ok(Some(Stage::Capturing {
                    result,
                    geometry,
                    deadline,
                })),
                Ok(Err(error)) => {
                    window.minimize();
                    Err(error)
                }
                Ok(Ok(None)) | Err(TryRecvError::Disconnected) => {
                    window.minimize();
                    Ok(None)
                }
            }
        }
        Stage::Minimizing {
            image,
            overlay,
            geometry,
            start,
        } => {
            if !window.minimized() {
                return Ok(None);
            }
            if now.duration_since(start) >= TRAVEL {
                return Ok(Some(Stage::Cached {
                    image,
                    expires: now + SNAPSHOT_LIFETIME,
                }));
            }
            let progress = (now - start).as_secs_f32() / TRAVEL.as_secs_f32();
            overlay.draw(
                &image.gpu,
                &image.snapshot,
                geometry.rect,
                geometry.point,
                geometry.edge,
                progress,
            )?;
            Ok(Some(Stage::Minimizing {
                image,
                overlay,
                geometry,
                start,
            }))
        }
        Stage::Cached { .. } => Ok(None),
        Stage::Restoring {
            image,
            overlay,
            geometry,
            start,
            foreground,
        } => {
            if !window.minimized() || foreground != foreground_hwnd() {
                return Ok(None);
            }
            let elapsed = now.duration_since(start);
            if elapsed >= TRAVEL {
                super::tracker::activate_window(window.hwnd);
                return Ok(None);
            }
            let progress = 1.0 - elapsed.as_secs_f32() / TRAVEL.as_secs_f32();
            match overlay.draw(
                &image.gpu,
                &image.snapshot,
                geometry.rect,
                geometry.point,
                geometry.edge,
                progress,
            ) {
                Ok(presented) => {
                    if presented {
                        overlay.show();
                    }
                }
                Err(error) => {
                    super::tracker::activate_window(window.hwnd);
                    return Err(error);
                }
            }
            Ok(Some(Stage::Restoring {
                image,
                overlay,
                geometry,
                start,
                foreground,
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
}
