//! Taskbar-wide alert: covers the visible dock with blurred glass and a
//! centered, readable message whose tint pulses for a while so it is noticed.
//! It never takes focus; a click on it dismisses it. One banner shows at a
//! time; a new alert replaces the text of the one already shown.
// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::undocumented_unsafe_blocks)]

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use opentaskbar_core::i18n as loc;
use opentaskbar_core::wide;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, LWA_ALPHA, MA_NOACTIVATE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetLayeredWindowAttributes, SetTimer, SetWindowPos,
    ShowWindow, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::design::d2d::{DcD2d, DibBuffer, TextAlign, d2d_color, d2d_rect, paint_buffered_d2d};
use crate::design::spatial_glass::{
    DCompForeground, SpatialGlassConfig, SpatialGlassHost, configure_host_backdrop_window,
};
use crate::design::{self, Rgb};

const CLASS_NAME: &str = "OpenTaskBarAlertBanner";
const TIMER_PULSE: usize = 1;
/// About 30 frames a second while the tint pulses.
const PULSE_FRAME_MS: u32 = 33;
/// One full blink.
const PULSE_PERIOD: Duration = Duration::from_millis(1200);
/// The tint blinks this long, then stays steady until the banner is dismissed.
const PULSE_FOR: Duration = Duration::from_secs(60);
/// Tint opacity at the dim and bright ends of a blink.
const TINT_LOW: f32 = 0.12;
const TINT_HIGH: f32 = 0.85;
/// Segoe Fluent Icons `Ringer`.
const BELL_GLYPH: char = '\u{EA8F}';
/// Below this height (DIPs) the dismiss hint does not fit under the message.
const HINT_MIN_HEIGHT_DIPS: f32 = 44.0;

/// Where and how to show a banner.
pub struct BannerRequest<'a> {
    pub text: &'a str,
    /// The area to cover, in physical screen pixels.
    pub rect: RECT,
    pub radius_px: f32,
    pub dpi: f32,
    pub is_dark: bool,
    pub glass: SpatialGlassConfig,
    /// `false` when Windows animations are off: the tint does not blink.
    pub animate: bool,
}

/// Tint opacity `elapsed` after the banner appeared.
pub fn tint_alpha(elapsed: Duration, animate: bool) -> f32 {
    if !animate || elapsed >= PULSE_FOR {
        return (TINT_LOW + TINT_HIGH) / 2.0;
    }
    let phase = elapsed.as_secs_f32() / PULSE_PERIOD.as_secs_f32();
    let wave = 0.5 - 0.5 * (phase * TAU).cos();
    TINT_LOW + (TINT_HIGH - TINT_LOW) * wave
}

struct Banner {
    hwnd: HWND,
    text: String,
    shown_at: Instant,
    dpi: f32,
    radius_px: f32,
    is_dark: bool,
    animate: bool,
    glass: Option<SpatialGlassHost>,
    foreground: Option<DCompForeground>,
    buffer: Option<DibBuffer>,
}

impl Drop for Banner {
    fn drop(&mut self) {
        // The compositor bindings go before the window they draw into.
        self.foreground = None;
        self.glass = None;
        unsafe {
            KillTimer(self.hwnd, TIMER_PULSE);
            DestroyWindow(self.hwnd);
        }
    }
}

thread_local! {
    static BANNER: RefCell<Option<Banner>> = const { RefCell::new(None) };
}

/// Shows `request.text` over `request.rect`, or replaces the text of the banner
/// already shown. Returns `false` when the window could not be created.
pub fn show(request: &BannerRequest<'_>) -> bool {
    let reused = BANNER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(banner) = slot.as_mut() else {
            return false;
        };
        request.text.clone_into(&mut banner.text);
        banner.shown_at = Instant::now();
        banner.place(request);
        true
    });
    if reused {
        return true;
    }
    let Some(banner) = Banner::create(request) else {
        return false;
    };
    BANNER.with(|slot| *slot.borrow_mut() = Some(banner));
    true
}

/// Removes the banner, if one is shown.
pub fn dismiss() {
    // Taken out first: destroying the window dispatches messages that look at the slot.
    let banner = BANNER.with(|slot| slot.borrow_mut().take());
    drop(banner);
}

impl Banner {
    fn create(request: &BannerRequest<'_>) -> Option<Self> {
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        super::register_popup_class(CLASS_NAME, wnd_proc, hinstance, 0);
        // Blurred glass when the compositor host attaches, else a plain tinted window.
        let banner =
            Self::create_window(request, true).or_else(|| Self::create_window(request, false))?;
        unsafe { ShowWindow(banner.hwnd, SW_SHOWNOACTIVATE) };
        Some(banner)
    }

    fn create_window(request: &BannerRequest<'_>, glass: bool) -> Option<Self> {
        let rect = request.rect;
        let ex_style = WS_EX_TOOLWINDOW
            | WS_EX_TOPMOST
            | WS_EX_NOACTIVATE
            | if glass {
                WS_EX_NOREDIRECTIONBITMAP
            } else {
                WS_EX_LAYERED
            };
        let class_name = wide(CLASS_NAME);
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                wide("").as_ptr(),
                WS_POPUP,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        let mut banner = Self {
            hwnd,
            text: request.text.to_owned(),
            shown_at: Instant::now(),
            dpi: request.dpi,
            radius_px: request.radius_px,
            is_dark: request.is_dark,
            animate: request.animate,
            glass: None,
            foreground: None,
            buffer: None,
        };
        if glass {
            configure_host_backdrop_window(hwnd as usize, request.is_dark, true);
            let config = SpatialGlassConfig {
                enabled: true,
                pointer_light: false,
                ..request.glass
            };
            banner.glass = SpatialGlassHost::attach(hwnd as usize, true, config);
            banner.foreground = DCompForeground::new(hwnd as usize);
            if banner.glass.is_none() || banner.foreground.is_none() {
                // Dropping it destroys the window.
                return None;
            }
        } else {
            unsafe { SetLayeredWindowAttributes(hwnd, 0, 240, LWA_ALPHA) };
        }
        banner.place(request);
        Some(banner)
    }

    /// Moves the banner over `request.rect` and restarts its pulse.
    fn place(&mut self, request: &BannerRequest<'_>) {
        let rect = request.rect;
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        self.dpi = request.dpi;
        self.radius_px = request.radius_px;
        self.is_dark = request.is_dark;
        self.animate = request.animate;
        unsafe {
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                rect.left,
                rect.top,
                w,
                h,
                SWP_NOACTIVATE,
            );
        }
        if let Some(glass) = self.glass.as_mut() {
            glass.sync_rect(
                0.0,
                0.0,
                w as f32,
                h as f32,
                self.radius_px,
                self.dpi,
                0.0,
                0.0,
            );
        }
        if self.animate {
            unsafe { SetTimer(self.hwnd, TIMER_PULSE, PULSE_FRAME_MS, None) };
        }
        unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
    }

    fn paint(&mut self) {
        let elapsed = self.shown_at.elapsed();
        if elapsed >= PULSE_FOR {
            unsafe { KillTimer(self.hwnd, TIMER_PULSE) };
        }
        let alpha = tint_alpha(elapsed, self.animate);
        let (dpi, radius, is_dark) = (self.dpi, self.radius_px, self.is_dark);
        let text = self.text.as_str();
        let draw = |d2d: &mut DcD2d, w: i32, h: i32| {
            draw_banner(d2d, w as f32, h as f32, dpi, radius, is_dark, alpha, text);
        };
        // SAFETY: `self.hwnd` is this banner's own window, painted on its owner thread.
        unsafe {
            paint_buffered_d2d(self.hwnd, &mut self.buffer, self.foreground.as_mut(), draw);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_banner(
    d2d: &mut DcD2d,
    w: f32,
    h: f32,
    dpi: f32,
    radius: f32,
    is_dark: bool,
    tint: f32,
    text: &str,
) {
    let sf = |v: f32| v * dpi;
    let pal = design::palette(is_dark);
    d2d.clear(d2d_color(Rgb::default(), 0.0));
    d2d.fill_rrect(0.0, 0.0, w, h, radius, d2d_color(pal.accent, tint));
    let ink = d2d_color(pal.text_primary, 1.0);
    let show_hint = h >= sf(HINT_MIN_HEIGHT_DIPS);
    let text_size = sf(15.0);
    let line_h = sf(22.0);
    let text_top = if show_hint {
        (h - line_h - sf(14.0)) / 2.0
    } else {
        (h - line_h) / 2.0
    };
    // The bell sits just left of the centered message.
    let glyph_w = sf(24.0);
    let text_w = d2d
        .measure_text_width(text, text_size, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)
        .min(w - glyph_w - sf(32.0));
    let left = ((w - text_w - glyph_w) / 2.0).max(sf(16.0));
    d2d.draw_glyph(
        BELL_GLYPH,
        d2d_rect(left, text_top, left + glyph_w - sf(6.0), text_top + line_h),
        sf(15.0),
        ink,
    );
    d2d.draw_text(
        text,
        d2d_rect(left + glyph_w, text_top, w - sf(16.0), text_top + line_h),
        text_size,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        TextAlign::Left,
        ink,
        false,
    );
    if show_hint {
        d2d.draw_text(
            &loc::t("AlertBannerDismissHint"),
            d2d_rect(0.0, text_top + line_h, w, text_top + line_h + sf(14.0)),
            sf(10.5),
            DWRITE_FONT_WEIGHT_NORMAL,
            TextAlign::Center,
            d2d_color(pal.text_secondary, 1.0),
            false,
        );
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONUP | WM_RBUTTONUP => {
            dismiss();
            0
        }
        WM_TIMER if wparam == TIMER_PULSE => {
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            0
        }
        WM_PAINT => {
            let painted = BANNER.with(|slot| {
                let Ok(mut slot) = slot.try_borrow_mut() else {
                    return false;
                };
                match slot.as_mut() {
                    Some(banner) if banner.hwnd == hwnd => {
                        banner.paint();
                        true
                    }
                    _ => false,
                }
            });
            if painted {
                0
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tint_pulses_for_a_while_then_rests() {
        let at = |ms: u64| tint_alpha(Duration::from_millis(ms), true);
        assert!((at(0) - TINT_LOW).abs() < 1e-4);
        assert!((at(600) - TINT_HIGH).abs() < 1e-4);
        assert!((at(1200) - TINT_LOW).abs() < 1e-4);
        let rest = (TINT_LOW + TINT_HIGH) / 2.0;
        assert!((at(60_000) - rest).abs() < 1e-4);
        assert!((at(120_000) - rest).abs() < 1e-4);
        // Reduced motion: steady from the start.
        assert!((tint_alpha(Duration::from_millis(800), false) - rest).abs() < 1e-4);
    }
}
