//! Native Win32 + DWM live window thumbnail preview popup (`DwmRegisterThumbnail`).
//!
//! Renders up to 6 live hardware-composited DWM window thumbnails side by side above the hovered
//! dock icon with crisp window titles, hover states, click-to-activate, middle-click close,
//! and an `X` close button per card. Uses 0% 3D GPU overhead because DWM composites thumbnails
//! directly into the desktop pass.
#![allow(clippy::ref_as_ptr)]
#![allow(clippy::borrow_as_ptr, clippy::undocumented_unsafe_blocks)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_untyped)]
#![allow(
    clippy::cast_lossless,
    clippy::manual_midpoint,
    clippy::struct_excessive_bools
)]

use super::layout;
use crate::design::d2d::{TextAlign, d2d_color as d2d_rgba, d2d_rect, paint_dib_d2d};
use crate::design::spatial_glass::{
    DCompForeground, SpatialGlassConfig, SpatialGlassHost, configure_host_backdrop_window,
};
use crate::design::{self, gdi_rgb};
use crate::platform::win32_helpers::{
    close_window_via_uia, pt_in_rect, read_hkcu_dword, set_dwm_u32, set_window_long_ptr,
};
use crate::ui::register_popup_class;
use opentaskbar_core::wide;
use opentaskbar_shell::tracker;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;
use windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_MEDIUM;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
    DWMWA_BORDER_COLOR, DWMWA_EXCLUDED_FROM_PEEK, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmFlush,
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId, HWND_TOPMOST,
    IDC_ARROW, IDC_HAND, IsIconic, IsWindow, KillTimer, LWA_ALPHA, LoadCursorW, PostMessageW,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetCursor,
    SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, WINDOWPLACEMENT, WM_CLOSE,
    WM_ERASEBKGND, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_TIMER,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::platform::win32;

// Aero Peek through DWM's live preview. `DwmpActivateLivePreview` is exported
// from dwmapi.dll by ordinal 113 only (never by name). Cloaking other
// processes' windows is not an option: DWM answers E_ACCESSDENIED for any
// window this process does not own. One peek is active at a time (single
// hovered popup), so the peeked window is thread-local; the window picker ends
// a peek through the free function.
thread_local! {
    static PEEKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `HRESULT DwmpActivateLivePreview(BOOL on, HWND target, HWND topmost, UINT
/// kind, UINT_PTR reserved)`; Windows 8 reads the first four arguments only.
type LivePreviewFn = unsafe extern "system" fn(i32, HWND, HWND, u32, usize) -> i32;

/// Live-preview kind used by the taskbar's thumbnail peek.
const LIVE_PREVIEW_TASKBAR: u32 = 1;

/// Popup timer that starts a peek once the pointer rests on a thumbnail card.
const PEEK_TIMER_ID: usize = 0x5045;
/// How long the pointer rests on a card before the first peek, like the
/// Windows taskbar; later cards switch the peek at once.
pub(crate) const PEEK_HOVER_DELAY_MS: u32 = 400;

fn live_preview_fn() -> Option<LivePreviewFn> {
    static FN: OnceLock<usize> = OnceLock::new();
    let addr = *FN.get_or_init(|| {
        let name = wide("dwmapi.dll");
        // SAFETY: valid NUL-terminated module name; dwmapi stays loaded for
        // the process lifetime, so the cached address stays valid.
        unsafe {
            let module = LoadLibraryW(name.as_ptr());
            if module.is_null() {
                return 0;
            }
            GetProcAddress(module, 113usize as *const u8).map_or(0, |f| f as usize)
        }
    });
    // SAFETY: a non-zero address is dwmapi's ordinal 113 export, whose ABI
    // matches `LivePreviewFn`.
    (addr != 0).then(|| unsafe { std::mem::transmute::<usize, LivePreviewFn>(addr) })
}

fn set_live_preview(target: Option<HWND>) -> bool {
    let Some(peek) = live_preview_fn() else {
        return false;
    };
    // SAFETY: plain values; DWM validates the window handle itself.
    let hr = unsafe {
        peek(
            i32::from(target.is_some()),
            target.unwrap_or(std::ptr::null_mut()),
            std::ptr::null_mut(),
            LIVE_PREVIEW_TASKBAR,
            0,
        )
    };
    hr >= 0
}

/// Ends any active Aero Peek (used by the window picker activation path).
pub fn deactivate_live_preview() {
    if PEEKED.with(|cell| cell.replace(0)) != 0 {
        let _ = set_live_preview(None);
    }
}

/// Honours the user's `HKCU\Software\Microsoft\Windows\DWM\EnableAeroPeek`
/// setting. A missing value, a failed query or a non-DWORD value defaults to
/// enabled; only an explicit REG_DWORD `0` suppresses Aero Peek. The registry is
/// read once per preview show (an infrequent, hover-settled event), never from
/// the VSync or mouse hot path.
pub fn aero_peek_enabled() -> bool {
    super::layout::aero_peek_enabled(read_hkcu_dword(
        "Software\\Microsoft\\Windows\\DWM",
        "EnableAeroPeek",
    ))
}

/// Clamps an overlay window to the primary screen (`PositionOverlayWindow`).
pub fn position_overlay_window(
    width: i32,
    height: i32,
    center_x: i32,
    bottom_y: i32,
    screen: (i32, i32),
    margin: i32,
) -> (i32, i32) {
    let x = (center_x - width / 2).clamp(margin, (screen.0 - width - margin).max(margin));
    let y = (bottom_y - height).clamp(margin, (screen.1 - height - margin).max(margin));
    (x, y)
}

/// Where a hover preview anchors: centered above a horizontal dock icon,
/// or beside a vertical (Left/Right) dock icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewAnchor {
    /// Popup centered horizontally on the icon, bottom edge at the anchor.
    AboveCenter { center_x_px: i32, bottom_y_px: i32 },
    /// Popup beside the icon: centered vertically on it (the main axis),
    /// with its nearest vertical edge at `near_x_px` on the dock-facing side.
    BesideIcon {
        center_y_px: i32,
        near_x_px: i32,
        /// `true` for a Left-edge dock (popup to the right of the pill).
        to_right: bool,
    },
}

#[derive(Clone, Copy)]
struct PreviewPlacementBounds {
    size: (i32, i32),
    work_origin: (i32, i32),
    work_size: (i32, i32),
    margin: i32,
}

/// Popup origin for `anchor`, clamped inside a work area of `work_size` whose
/// top-left corner is `work_origin` (all physical screen pixels).
fn anchored_origin(
    anchor: PreviewAnchor,
    size: (i32, i32),
    work_origin: (i32, i32),
    work_size: (i32, i32),
    margin: i32,
) -> (i32, i32) {
    let (x, y) = match anchor {
        PreviewAnchor::AboveCenter {
            center_x_px,
            bottom_y_px,
        } => position_overlay_window(
            size.0,
            size.1,
            center_x_px - work_origin.0,
            bottom_y_px - work_origin.1,
            work_size,
            margin,
        ),
        PreviewAnchor::BesideIcon {
            center_y_px,
            near_x_px,
            to_right,
        } => side_preview_origin(
            size.0,
            size.1,
            center_y_px - work_origin.1,
            near_x_px - work_origin.0,
            work_size,
            margin,
            to_right,
        ),
    };
    (work_origin.0 + x, work_origin.1 + y)
}

/// What the popup shows after card `closed` goes away: the other items at the
/// anchor it was opened with, or `None` when no card would be left.
fn reflow_plan<'a>(
    items: impl ExactSizeIterator<Item = &'a PreviewItem>,
    closed: usize,
    anchor: Option<PreviewAnchor>,
) -> Option<(Vec<PreviewItem>, PreviewAnchor)> {
    if items.len() <= 1 {
        return None;
    }
    let remaining = items
        .enumerate()
        .filter(|&(i, _)| i != closed)
        .map(|(_, item)| item.clone())
        .collect();
    Some((remaining, anchor?))
}

/// Clamps a side-anchored preview inside the work area: vertically centered
/// on the icon, horizontally starting (or ending) at the pill edge.
pub fn side_preview_origin(
    width: i32,
    height: i32,
    center_y: i32,
    near_x: i32,
    screen: (i32, i32),
    margin: i32,
    to_right: bool,
) -> (i32, i32) {
    let unclamped_x = if to_right { near_x } else { near_x - width };
    let x = unclamped_x.clamp(margin, (screen.0 - width - margin).max(margin));
    let y = (center_y - height / 2).clamp(margin, (screen.1 - height - margin).max(margin));
    (x, y)
}

/// Whether a pointer moving from `from` to `to` is heading into `rect`
/// (inflated by `slack` px): the ray from `from` through `to` crosses it.
/// Lets a diagonal move from a dock icon to a far preview card cross other
/// icons on the way without swapping the popup out from under the pointer.
pub fn pointer_aims_at_rect(from: POINT, to: POINT, rect: RECT, slack: i32) -> bool {
    let dx = f64::from(to.x - from.x);
    let dy = f64::from(to.y - from.y);
    if dx.hypot(dy) < 3.0 {
        return false;
    }
    let bounds = [
        (
            f64::from(from.x),
            dx,
            f64::from(rect.left - slack),
            f64::from(rect.right + slack),
        ),
        (
            f64::from(from.y),
            dy,
            f64::from(rect.top - slack),
            f64::from(rect.bottom + slack),
        ),
    ];
    let (mut t_min, mut t_max) = (0.0_f64, f64::INFINITY);
    for (origin, dir, lo, hi) in bounds {
        if dir.abs() < f64::EPSILON {
            if origin < lo || origin > hi {
                return false;
            }
            continue;
        }
        let (t0, t1) = ((lo - origin) / dir, (hi - origin) / dir);
        t_min = t_min.max(t0.min(t1));
        t_max = t_max.min(t0.max(t1));
        if t_min > t_max {
            return false;
        }
    }
    true
}

/// Physical card size bounded by the work area when margins and gaps fit.
fn fit_card_size(
    desired: (i32, i32),
    count: i32,
    work_size: (i32, i32),
    pad: i32,
    gap: i32,
    margin: i32,
    min_h: i32,
) -> (i32, i32) {
    let count = count.max(1);
    let (want_w, want_h) = (desired.0.max(1), desired.1.max(1));
    let available = work_size.0 - 2 * (margin + pad) - gap * (count - 1);
    let fit_w = (available / count).max(1);
    let fit_h = (work_size.1 - 2 * (margin + pad)).max(1);
    if want_w <= fit_w {
        return (want_w, want_h.min(fit_h));
    }
    let scaled_h = (i64::from(want_h) * i64::from(fit_w) / i64::from(want_w)) as i32;
    (fit_w, scaled_h.max(min_h.min(want_h)).clamp(1, fit_h))
}

/// Computes `(visible_count, overflow_count)` so hover preview never shrinks cards below a
/// usable minimum width on narrow monitors and exposes any truncated windows as `+N`.
fn visible_card_count(
    total_items: usize,
    work_w: i32,
    pad: i32,
    gap: i32,
    margin: i32,
    min_card_w: i32,
) -> (usize, usize) {
    if total_items == 0 {
        return (0, 0);
    }
    let capped = total_items.min(MAX_CARDS);
    let min_w = min_card_w.max(1);
    let mut visible = capped;
    while visible > 1 {
        let avail = work_w - 2 * (margin + pad) - gap * (visible as i32 - 1);
        if avail / (visible as i32) >= min_w {
            break;
        }
        visible -= 1;
    }
    (visible, total_items.saturating_sub(visible))
}

const WM_MOUSELEAVE: u32 = 0x02A3;
const MAX_CARDS: usize = 6;
const MIN_USABLE_CARD_W_DIPS: f32 = 96.0;
/// `Design/Tokens/Layout.xaml`: PreviewWidth/Height = 228x154 DIP.
/// The Large profile uses 250x180 (set by the dock at show time).
const CARD_W_DIPS: f32 = layout::PREVIEW_CARD_DIPS.0;
const CARD_H_DIPS: f32 = layout::PREVIEW_CARD_DIPS.1;
const HEADER_H_DIPS: f32 = 32.0;
const CARD_GAP_DIPS: f32 = 8.0;
const OUTER_PAD_DIPS: f32 = 8.0;
const CLOSE_BTN_DIPS: f32 = 22.0;

#[derive(Clone, Debug)]
pub struct PreviewItem {
    pub hwnd: usize,
    /// Process captured with the HWND, used to reject recycled handles before acting on them.
    pub pid: u32,
    pub title: String,
}

impl PreviewItem {
    pub(super) fn is_current(&self) -> bool {
        let mut pid = 0;
        self.pid != 0
            && unsafe { GetWindowThreadProcessId(self.hwnd as HWND, &mut pid) } != 0
            && pid == self.pid
    }
}

struct RegisteredCard {
    item: PreviewItem,
    thumb: isize,
    card_rect: RECT,
    close_rect: RECT,
}

pub struct PreviewPopup {
    hwnd: HWND,
    owner_dock_hwnd: usize,
    dpi: f32,
    card_w_dips: f32,
    card_h_dips: f32,
    is_dark: bool,
    glass_mode: bool,
    glass_tint_alpha: f32,
    glass_config: SpatialGlassConfig,
    spatial_glass: Option<SpatialGlassHost>,
    dcomp_fg: Option<DCompForeground>,
    visible: bool,
    pointer_inside: bool,
    tracking_mouse: bool,
    owner_key: Option<String>,
    /// Anchor of the current show, reused when closing a card reflows the popup.
    anchor: Option<PreviewAnchor>,
    placement_bounds: Option<PreviewPlacementBounds>,
    cards: Vec<RegisteredCard>,
    overflow_count: usize,
    hovered_card: Option<usize>,
    hovered_close: Option<usize>,
    live_preview_enabled: bool,
    on_pointer_leave: Box<dyn FnMut()>,
}

/// Pure comparison behind [`PreviewPopup::matches_items`]: the shown cards
/// must be exactly the leading `items` by (HWND, PID).
fn preview_card_items_match(cards: &[(usize, u32)], items: &[PreviewItem]) -> bool {
    cards.len() <= items.len()
        && cards
            .iter()
            .zip(items)
            .all(|(&(hwnd, pid), item)| hwnd == item.hwnd && pid == item.pid)
}

fn unregister_unusable_thumbnail(thumb: isize) {
    let result = unsafe { DwmUnregisterThumbnail(thumb) };
    if result < 0 {
        opentaskbar_core::log::warn(format!("DWM thumbnail cleanup failed: {result:#x}"));
    }
}

/// Registers one live DWM thumbnail inside `bounds` (letterboxed, never upscaled).
/// Returns `0` when DWM cannot provide it so callers can render a fallback.
pub(super) fn register_dwm_thumbnail(dest_hwnd: HWND, item: &PreviewItem, bounds: RECT) -> isize {
    if !item.is_current() {
        return 0;
    }
    let mut thumb: isize = 0;
    if unsafe { DwmRegisterThumbnail(dest_hwnd, item.hwnd as HWND, &mut thumb) } != 0 || thumb == 0
    {
        return 0;
    }
    let mut src = SIZE { cx: 0, cy: 0 };
    let query_result = unsafe { DwmQueryThumbnailSourceSize(thumb, &mut src) };
    if query_result < 0 || src.cx <= 0 || src.cy <= 0 {
        // DWM binds a fresh thumbnail to its source asynchronously; querying
        // in the same instant (minimized or just-shown windows especially)
        // can report no source size yet. Wait one compositor frame and ask
        // once more before giving up — the watch timer retries later shows
        // that still fail, but they should not have to wait for a re-hover.
        let _ = unsafe { DwmFlush() };
        let retry_result = unsafe { DwmQueryThumbnailSourceSize(thumb, &mut src) };
        if retry_result < 0 || src.cx <= 0 || src.cy <= 0 {
            unregister_unusable_thumbnail(thumb);
            return 0;
        }
    }
    let avail_w = (bounds.right - bounds.left).max(16);
    let avail_h = (bounds.bottom - bounds.top).max(16);
    let scale = (avail_w as f32 / src.cx as f32)
        .min(avail_h as f32 / src.cy as f32)
        .min(1.0);
    let (dest_w, dest_h) = (
        ((src.cx as f32 * scale).round() as i32).max(16),
        ((src.cy as f32 * scale).round() as i32).max(16),
    );
    let dx = bounds.left + (avail_w - dest_w) / 2;
    let dy = bounds.top + (avail_h - dest_h) / 2;
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
        rcDestination: RECT {
            left: dx,
            top: dy,
            right: dx + dest_w,
            bottom: dy + dest_h,
        },
        rcSource: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        opacity: 255,
        fVisible: 1,
        fSourceClientAreaOnly: 0,
    };
    if unsafe { DwmUpdateThumbnailProperties(thumb, &props) } < 0 {
        unregister_unusable_thumbnail(thumb);
        return 0;
    }
    thumb
}

impl PreviewPopup {
    pub fn new(
        owner_dock_hwnd: usize,
        on_pointer_leave: impl FnMut() + 'static,
    ) -> Option<Rc<RefCell<Self>>> {
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        register_popup_class("OpenTaskBarPreview", preview_wnd_proc, hinstance, 0);
        let class_name = wide("OpenTaskBarPreview");

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
                class_name.as_ptr(),
                wide("").as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }

        let default_glass = SpatialGlassConfig::disabled(true);
        configure_host_backdrop_window(hwnd as usize, true, false);
        let spatial_glass = None;
        // `WS_EX_NOREDIRECTIONBITMAP` has no GDI redirection bitmap, so DirectComposition
        // foreground presentation must stay active in both Glass and non-Glass modes.
        let dcomp_fg = DCompForeground::new(hwnd as usize);

        set_dwm_u32(hwnd, DWMWA_EXCLUDED_FROM_PEEK, 1);

        let dpi = win32::dpi_scale(hwnd as usize);
        let popup = Rc::new(RefCell::new(Self {
            hwnd,
            owner_dock_hwnd,
            dpi,
            card_w_dips: CARD_W_DIPS,
            card_h_dips: CARD_H_DIPS,
            is_dark: true,
            glass_mode: false,
            glass_tint_alpha: default_glass.tint_alpha,
            glass_config: default_glass,
            spatial_glass,
            dcomp_fg,
            visible: false,
            pointer_inside: false,
            tracking_mouse: false,
            owner_key: None,
            anchor: None,
            placement_bounds: None,
            cards: Vec::new(),
            overflow_count: 0,
            hovered_card: None,
            hovered_close: None,
            live_preview_enabled: false,
            on_pointer_leave: Box::new(on_pointer_leave),
        }));
        set_window_long_ptr(hwnd, GWLP_USERDATA, Rc::as_ptr(&popup) as isize);
        super::external_drop::register_preview(hwnd as usize, owner_dock_hwnd);
        Some(popup)
    }

    pub(crate) fn drag_hover_item(&self, x: i32, y: i32) -> Option<&PreviewItem> {
        if !self.visible {
            return None;
        }
        let mut point = windows_sys::Win32::Foundation::POINT { x, y };
        if unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut point) } == 0
        {
            return None;
        }
        self.cards
            .iter()
            .find(|card| pt_in_rect(&card.card_rect, point.x, point.y))
            .map(|card| &card.item)
    }

    /// Whether hovering a card activates that window's live preview (Aero Peek).
    /// Resolved once per preview show by the dock (registry read), never per move.
    pub fn set_live_preview_enabled(&mut self, enabled: bool) {
        self.live_preview_enabled = enabled;
    }

    pub fn set_glass_config(&mut self, config: SpatialGlassConfig) {
        // Active theme packs tint the preview glass body and rim; stock themes stay neutral.
        let (tint, rim) = design::theme::theme_surface_tint("MenuMaterial", "DockBorderMaterial");
        let config = config.with_theme_tint(tint, rim);
        self.glass_mode = config.enabled;
        self.glass_tint_alpha = config.tint_alpha;
        self.glass_config = config;
        configure_host_backdrop_window(self.hwnd as usize, config.is_dark, config.enabled);
        if self.dcomp_fg.is_none() {
            self.dcomp_fg = DCompForeground::new(self.hwnd as usize);
        }
        if config.enabled {
            if let Some(ref mut glass) = self.spatial_glass {
                glass.apply_config(config);
            } else {
                self.spatial_glass = SpatialGlassHost::attach(self.hwnd as usize, false, config);
            }
        } else {
            self.spatial_glass = None;
        }
        if self.visible {
            unsafe {
                InvalidateRect(self.hwnd, std::ptr::null(), 1);
            }
        }
    }

    /// Applies the reference size-profile card dimensions (228x154 / 250x180 DIP).
    pub fn set_card_size(&mut self, width_dips: f32, height_dips: f32) {
        if width_dips.is_finite() && width_dips >= 120.0 {
            self.card_w_dips = width_dips;
        }
        if height_dips.is_finite() && height_dips >= 80.0 {
            self.card_h_dips = height_dips;
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn is_pointer_inside(&self) -> bool {
        self.pointer_inside
    }

    pub fn owner_key(&self) -> Option<&str> {
        self.owner_key.as_deref()
    }

    pub fn window_rect(&self) -> Option<RECT> {
        if !self.visible {
            return None;
        }
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(self.hwnd, &mut rc)
        };
        (ok != 0).then_some(rc)
    }

    /// True when the registered cards still are the leading `items` (same
    /// HWND + PID sequence), i.e. no window opened/closed behind this icon
    /// since the show. Overflow beyond the shown cards is not compared.
    pub fn matches_items(&self, items: &[PreviewItem]) -> bool {
        preview_card_items_match(
            &self
                .cards
                .iter()
                .map(|card| (card.item.hwnd, card.item.pid))
                .collect::<Vec<_>>(),
            items,
        )
    }

    /// Follow the rendered icon without recreating thumbnails during animation.
    pub(crate) fn update_anchor(&mut self, anchor: PreviewAnchor) {
        if !self.visible || self.anchor == Some(anchor) {
            return;
        }
        let Some(bounds) = self.placement_bounds else {
            return;
        };
        let (x, y) = anchored_origin(
            anchor,
            bounds.size,
            bounds.work_origin,
            bounds.work_size,
            bounds.margin,
        );
        // SAFETY: the preview owns this HWND on the dock UI thread.
        let moved = unsafe {
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                x,
                y,
                0,
                0,
                windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                    | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                    | SWP_NOACTIVATE,
            )
        };
        if moved != 0 {
            self.anchor = Some(anchor);
        }
    }

    /// Re-registers thumbnails that failed on the show that opened this popup
    /// (the cold-source race in `register_dwm_thumbnail`). Bounded by the
    /// watch timer cadence while the preview stays open; a card whose source
    /// window is gone keeps its unavailable placeholder via `is_current`.
    pub fn retry_failed_thumbnails(&mut self) {
        let header_h = (HEADER_H_DIPS * self.dpi).round() as i32;
        let inner_pad = (6.0 * self.dpi).round() as i32;
        let mut changed = false;
        for card in &mut self.cards {
            if card.thumb != 0 || !card.item.is_current() {
                continue;
            }
            let thumb_bounds = RECT {
                left: card.card_rect.left + inner_pad,
                top: card.card_rect.top + header_h,
                right: card.card_rect.right - inner_pad,
                bottom: card.card_rect.bottom - inner_pad,
            };
            let item = card.item.clone();
            let thumb = register_dwm_thumbnail(self.hwnd, &item, thumb_bounds);
            if thumb != 0 {
                card.thumb = thumb;
                changed = true;
            }
        }
        if changed {
            unsafe {
                InvalidateRect(self.hwnd, std::ptr::null(), 1);
            }
        }
    }

    fn clear_thumbnails(&mut self) {
        for card in self.cards.drain(..) {
            if card.thumb != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(card.thumb);
                }
            }
        }
    }

    /// Aero Peek: DWM shows only the target window (and windows excluded from
    /// peek, such as the dock and this popup) until `deactivate_peek`.
    pub fn activate_peek(&mut self, item: &PreviewItem) -> bool {
        if !item.is_current() {
            return false;
        }
        let target = item.hwnd;
        if PEEKED.with(std::cell::Cell::get) == target {
            return true;
        }
        if set_live_preview(Some(target as HWND)) {
            PEEKED.with(|cell| cell.set(target));
            true
        } else {
            false
        }
    }

    pub fn deactivate_peek(&mut self) {
        // SAFETY: plain timer id on this popup's own window.
        unsafe {
            KillTimer(self.hwnd, PEEK_TIMER_ID);
        }
        deactivate_live_preview();
    }

    pub fn hide(&mut self) {
        self.deactivate_peek();
        if !self.visible && self.cards.is_empty() {
            return;
        }
        self.clear_thumbnails();
        self.visible = false;
        self.pointer_inside = false;
        self.tracking_mouse = false;
        self.owner_key = None;
        self.anchor = None;
        self.placement_bounds = None;
        self.hovered_card = None;
        self.hovered_close = None;
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Shows live DWM thumbnails for `items` at an axis-aware `anchor`
    /// (above a horizontal-dock icon, beside a vertical-dock icon).
    pub fn show_anchored(
        &mut self,
        owner_key: &str,
        items: &[PreviewItem],
        anchor: PreviewAnchor,
        is_dark: bool,
    ) {
        let (anchor_center_x_px, anchor_bottom_y_px) = match anchor {
            PreviewAnchor::AboveCenter {
                center_x_px,
                bottom_y_px,
            } => (center_x_px, bottom_y_px),
            PreviewAnchor::BesideIcon {
                center_y_px,
                near_x_px,
                ..
            } => (near_x_px, center_y_px),
        };
        if items.is_empty() {
            self.hide();
            return;
        }
        // The popup is created with `WS_EX_NOREDIRECTIONBITMAP`, so it has no
        // GDI redirection bitmap and only DirectComposition can present it. A
        // GDI fallback would leave an invisible window that still hit-tests and
        // eats clicks under the cursor; keep it hidden instead.
        if self.dcomp_fg.is_none() {
            self.dcomp_fg = DCompForeground::new(self.hwnd as usize);
        }
        if self.dcomp_fg.is_none() {
            opentaskbar_core::log::warn(
                "Preview popup has no DirectComposition foreground; keeping it hidden.",
            );
            self.hide();
            return;
        }

        self.deactivate_peek();
        self.clear_thumbnails();
        self.is_dark = is_dark;
        let pal = design::active_palette(is_dark);
        set_dwm_u32(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(is_dark));
        set_dwm_u32(self.hwnd, DWMWA_BORDER_COLOR, gdi_rgb(pal.border_rgb));
        // Resolve the DPI of the monitor the cards will appear on *before* sizing
        // them: the popup HWND may still sit on another display from its last show.
        let (work, dpi) = crate::ui::flyout::monitor_work_area_and_dpi(
            anchor_center_x_px,
            anchor_bottom_y_px,
            || win32::dpi_scale(self.hwnd as usize),
        );
        self.dpi = dpi;

        let header_h = (HEADER_H_DIPS * dpi).round() as i32;
        let gap = (CARD_GAP_DIPS * dpi).round() as i32;
        let pad = (OUTER_PAD_DIPS * dpi).round() as i32;
        let close_sz = (CLOSE_BTN_DIPS * dpi).round() as i32;
        let inner_pad = (6.0 * dpi).round() as i32;
        let margin = (8.0 * dpi).round() as i32;
        let work_w = (work.right - work.left).max(1);
        let work_h = (work.bottom - work.top).max(1);

        let min_card_w = (MIN_USABLE_CARD_W_DIPS * dpi).round() as i32;
        let (count, overflow_count) =
            visible_card_count(items.len(), work_w, pad, gap, margin, min_card_w);
        self.overflow_count = overflow_count;

        let (card_w, card_h) = fit_card_size(
            (
                (self.card_w_dips * dpi).round() as i32,
                (self.card_h_dips * dpi).round() as i32,
            ),
            count as i32,
            (work_w, work_h),
            pad,
            gap,
            margin,
            header_h + inner_pad + (40.0 * dpi).round() as i32,
        );

        let total_w = pad * 2 + card_w * (count as i32) + gap * ((count as i32) - 1);
        let total_h = pad * 2 + card_h;

        let (x, y) = anchored_origin(
            anchor,
            (total_w, total_h),
            (work.left, work.top),
            (work_w, work_h),
            margin,
        );

        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                total_w,
                total_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }

        let dir = opentaskbar_ui::direction::direction();
        for (i, item) in items.iter().take(count).enumerate() {
            let vis_i = opentaskbar_ui::direction::grid_col(dir, i, count);
            let left = pad + (vis_i as i32) * (card_w + gap);
            let top = pad;
            let card_rect = RECT {
                left,
                top,
                right: left + card_w,
                bottom: top + card_h,
            };
            let base_close_right = (card_rect.right - inner_pad).max(card_rect.left);
            let base_close_left = (base_close_right - close_sz).max(card_rect.left);
            let (close_left, close_right) = opentaskbar_ui::direction::mirror_span_i32(
                dir,
                card_rect.left,
                card_rect.right,
                base_close_left,
                base_close_right,
            );
            let close_rect = RECT {
                left: close_left,
                top: card_rect.top + (header_h - close_sz) / 2,
                right: close_right,
                bottom: card_rect.top + (header_h - close_sz) / 2 + close_sz,
            };

            let thumb_bounds = RECT {
                left: card_rect.left + inner_pad,
                top: card_rect.top + header_h,
                right: card_rect.right - inner_pad,
                bottom: card_rect.bottom - inner_pad,
            };
            let thumb_handle = register_dwm_thumbnail(self.hwnd, item, thumb_bounds);

            self.cards.push(RegisteredCard {
                item: item.clone(),
                thumb: thumb_handle,
                card_rect,
                close_rect,
            });
        }

        self.visible = true;
        self.owner_key = Some(owner_key.to_owned());
        self.anchor = Some(anchor);
        self.placement_bounds = Some(PreviewPlacementBounds {
            size: (total_w, total_h),
            work_origin: (work.left, work.top),
            work_size: (work_w, work_h),
            margin,
        });
        self.hovered_card = None;
        self.hovered_close = None;
        unsafe {
            InvalidateRect(self.hwnd, std::ptr::null(), 1);
        }
    }

    fn paint(&mut self) {
        let dpi = self.dpi;
        let header_h = HEADER_H_DIPS * dpi;
        let inner_pad = 9.0 * dpi;
        let corner = 10.0 * dpi;
        let is_dark = self.is_dark;
        let glass_mode = self.glass_mode;
        let glass_tint_alpha = self.glass_tint_alpha;
        let pal = design::active_palette(is_dark);
        let use_spatial_glass =
            self.spatial_glass.is_some() && self.dcomp_fg.is_some() && self.glass_config.enabled;
        let spatial_glass = &mut self.spatial_glass;
        let cards = &self.cards;
        let overflow_count = self.overflow_count;
        let hovered_card = self.hovered_card;
        let hovered_close = self.hovered_close;
        let close_glyph = design::icons::glyph_for_icon(design::icons::AppIcon::Close)
            .chars()
            .next()
            .unwrap_or('\u{E711}');

        // SAFETY: `self.hwnd` is this preview popup's own window, painted on its owner thread.
        unsafe {
            paint_dib_d2d(self.hwnd, self.dcomp_fg.as_mut(), |d2d, cw, ch| {
                if let Some(glass) = spatial_glass {
                    glass.sync_rect(
                        0.0,
                        0.0,
                        cw as f32,
                        ch as f32,
                        (14.0 * dpi).round(),
                        dpi,
                        0.0,
                        0.0,
                    );
                }
                let bg = if use_spatial_glass {
                    d2d_rgba((0, 0, 0), 0.0)
                } else if glass_mode {
                    let tint = if is_dark {
                        (0x10_u8, 0x12_u8, 0x18_u8)
                    } else {
                        (0xf6_u8, 0xf8_u8, 0xfc_u8)
                    };
                    d2d_rgba(tint, glass_tint_alpha.clamp(0.18, 0.48))
                } else {
                    d2d_rgba(pal.surface, 1.0)
                };
                d2d.clear(bg);

                // Subtle top specular highlight matching flyouts and menus.
                let inset = 10.0 * dpi;
                d2d.draw_line(
                    inset,
                    0.5,
                    (cw as f32 - inset).max(inset),
                    0.5,
                    d2d_rgba(pal.specular_top, if is_dark { 0.45 } else { 0.8 }),
                    1.0,
                );

                for (idx, card) in cards.iter().enumerate() {
                    let is_hovered = hovered_card == Some(idx);
                    let is_close_hovered = hovered_close == Some(idx);

                    let fill_col = d2d_rgba(if is_hovered { pal.hover } else { pal.elevated }, 1.0);
                    let stroke_col = if is_hovered {
                        d2d_rgba(pal.selected_stroke, 1.0)
                    } else {
                        d2d_rgba(pal.border_rgb, if is_dark { 0.65 } else { 0.9 })
                    };
                    d2d.fill_rrect_bordered(
                        card.card_rect.left as f32,
                        card.card_rect.top as f32,
                        card.card_rect.right as f32,
                        card.card_rect.bottom as f32,
                        corner,
                        fill_col,
                        stroke_col,
                        1.0,
                    );

                    if card.thumb == 0 {
                        d2d.draw_text(
                            opentaskbar_core::i18n::t(
                                opentaskbar_core::i18n::Key::PreviewUnavailable,
                            ),
                            d2d_rect(
                                card.card_rect.left as f32 + inner_pad,
                                card.card_rect.top as f32 + header_h,
                                card.card_rect.right as f32 - inner_pad,
                                card.card_rect.bottom as f32 - inner_pad,
                            ),
                            11.0 * dpi,
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Center,
                            d2d_rgba(pal.text_secondary, 1.0),
                            false,
                        );
                    }

                    // Window title.
                    if !card.item.title.is_empty() {
                        let (title_left, title_right) =
                            if opentaskbar_ui::direction::direction().is_rtl() {
                                (
                                    card.close_rect.right as f32 + 4.0 * dpi,
                                    card.card_rect.right as f32 - inner_pad,
                                )
                            } else {
                                (
                                    card.card_rect.left as f32 + inner_pad,
                                    card.close_rect.left as f32 - 4.0 * dpi,
                                )
                            };
                        d2d.draw_text(
                            &card.item.title,
                            d2d_rect(
                                title_left,
                                card.card_rect.top as f32,
                                title_right,
                                card.card_rect.top as f32 + header_h,
                            ),
                            12.0 * dpi,
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Start,
                            d2d_rgba(pal.text_primary, 1.0),
                            false,
                        );
                    }

                    // Anti-aliased close button (semantic `AppIcon::Close` glyph).
                    if is_hovered || is_close_hovered {
                        let (btn_fill, btn_stroke, x_col) = if is_close_hovered {
                            (
                                d2d_rgba(pal.danger, 1.0),
                                d2d_rgba(pal.danger, 1.0),
                                d2d_rgba((0xff, 0xff, 0xff), 1.0),
                            )
                        } else {
                            (
                                d2d_rgba(pal.elevated, 0.9),
                                d2d_rgba(pal.border_rgb, 0.85),
                                d2d_rgba(pal.text_primary, 1.0),
                            )
                        };
                        d2d.fill_rrect_bordered(
                            card.close_rect.left as f32,
                            card.close_rect.top as f32,
                            card.close_rect.right as f32,
                            card.close_rect.bottom as f32,
                            6.0 * dpi,
                            btn_fill,
                            btn_stroke,
                            1.0,
                        );
                        d2d.draw_glyph(
                            close_glyph,
                            d2d_rect(
                                card.close_rect.left as f32,
                                card.close_rect.top as f32,
                                card.close_rect.right as f32,
                                card.close_rect.bottom as f32,
                            ),
                            10.5 * dpi,
                            x_col,
                        );
                    }

                    // When more windows exist than fit in the hover preview, show a `+N` badge on
                    // the last card so users know additional windows are available in Window Picker.
                    if overflow_count > 0 && idx + 1 == cards.len() {
                        let badge_txt = format!("+{overflow_count}");
                        let bw = 34.0 * dpi;
                        let bh = 18.0 * dpi;
                        let br = card.card_rect.right as f32 - inner_pad;
                        let bb = card.card_rect.bottom as f32 - inner_pad;
                        let bl = (br - bw).max(card.card_rect.left as f32 + inner_pad);
                        let bt = (bb - bh).max(card.card_rect.top as f32 + header_h);
                        let accent = design::tokens::Rgba::from_rgb(
                            pal.accent.0,
                            pal.accent.1,
                            pal.accent.2,
                        );
                        let fg = accent.contrast_foreground();
                        d2d.fill_rrect(bl, bt, br, bb, 9.0 * dpi, d2d_rgba(pal.accent, 0.94));
                        d2d.draw_text(
                            &badge_txt,
                            d2d_rect(bl, bt, br, bb),
                            10.5 * dpi,
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Center,
                            d2d_rgba((fg.r, fg.g, fg.b), 1.0),
                            false,
                        );
                    }
                }
            });
        }
    }

    fn handle_mouse_move(&mut self, x: i32, y: i32) {
        self.pointer_inside = true;
        if let Some(ref mut glass) = self.spatial_glass {
            glass.set_pointer(x as f32, y as f32);
        }
        if !self.tracking_mouse {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                TrackMouseEvent(&mut tme);
            }
            self.tracking_mouse = true;
        }
        let next_card = self
            .cards
            .iter()
            .position(|c| pt_in_rect(&c.card_rect, x, y));
        let next_close = next_card.filter(|&i| pt_in_rect(&self.cards[i].close_rect, x, y));
        if next_card != self.hovered_card || next_close != self.hovered_close {
            let card_changed = next_card != self.hovered_card;
            self.hovered_card = next_card;
            self.hovered_close = next_close;
            // Peek like the native taskbar: only over a thumbnail card, after a
            // short rest; once a peek shows, moving to another card switches it.
            if card_changed {
                match next_card {
                    Some(idx) if self.live_preview_enabled => {
                        if PEEKED.with(std::cell::Cell::get) != 0 {
                            let item = self.cards[idx].item.clone();
                            let _ = self.activate_peek(&item);
                        } else {
                            // SAFETY: plain timer on this popup's own window.
                            unsafe {
                                SetTimer(self.hwnd, PEEK_TIMER_ID, PEEK_HOVER_DELAY_MS, None);
                            }
                        }
                    }
                    _ => self.deactivate_peek(),
                }
            }
            // SAFETY: `self.hwnd` is owned by `self` for the popup's lifetime.
            unsafe {
                InvalidateRect(self.hwnd, std::ptr::null(), 0);
            }
        }
    }

    /// The pointer rested on a card: peek its window if it is still hovered.
    fn handle_peek_timer(&mut self) {
        // SAFETY: plain timer id on this popup's own window.
        unsafe {
            KillTimer(self.hwnd, PEEK_TIMER_ID);
        }
        if self.live_preview_enabled
            && let Some(card) = self.hovered_card.and_then(|idx| self.cards.get(idx))
        {
            let item = card.item.clone();
            let _ = self.activate_peek(&item);
        }
    }

    fn handle_mouse_leave(&mut self) {
        self.pointer_inside = false;
        self.tracking_mouse = false;
        self.hovered_card = None;
        self.hovered_close = None;
        unsafe {
            InvalidateRect(self.hwnd, std::ptr::null(), 0);
        }
        (self.on_pointer_leave)();
    }

    /// Closes a preview card and rebuilds the popup for the remaining windows.
    /// Shared by the `X` button and middle-click so neither leaves a dead card
    /// (and its DWM thumbnail) on screen.
    fn close_card_and_reflow(&mut self, idx: usize) {
        let target = &self.cards[idx].item;
        // SAFETY: `IsIconic` safely inspects `target.hwnd`.
        let minimized = unsafe { IsIconic(target.hwnd as HWND) != 0 };
        if !minimized
            && target.is_current()
            && super::genie::is_genie_globally_enabled()
            && super::run::post_genie_window_action(
                Some(self.owner_dock_hwnd),
                super::run::GenieWindowAction::Close {
                    hwnd: target.hwnd,
                    pid: target.pid,
                },
            )
        {
            self.reflow_without(idx);
            return;
        }
        if !tracker::close_window_verified(target.hwnd, target.pid) {
            let target = target.clone();
            self.hide();
            // Some windows expose a standard accessibility close action even
            // when posting WM_CLOSE fails. Keep provider calls off the UI thread.
            if target.is_current() {
                let error_message =
                    opentaskbar_core::i18n::t(opentaskbar_core::i18n::Key::ErrorAppGracefulClose);
                if let Err(error) = std::thread::Builder::new()
                    .name("preview-window-close".into())
                    .spawn(move || {
                        if !close_window_via_uia(target.hwnd, target.pid) && target.is_current() {
                            super::tray::show_action_error(0, error_message);
                        }
                    })
                {
                    opentaskbar_core::log::warn(format!(
                        "Could not start preview window close worker: {error}"
                    ));
                    super::tray::show_action_error(
                        0,
                        opentaskbar_core::i18n::t(
                            opentaskbar_core::i18n::Key::ErrorAppGracefulClose,
                        ),
                    );
                }
            }
            return;
        }
        self.reflow_without(idx);
    }

    /// Drops card `idx` and re-shows the rest, hiding the popup if none remain.
    fn reflow_without(&mut self, idx: usize) {
        self.hovered_card = None;
        self.hovered_close = None;
        let Some((remaining, anchor)) =
            reflow_plan(self.cards.iter().map(|c| &c.item), idx, self.anchor)
        else {
            self.hide();
            return;
        };
        let key = self.owner_key.clone().unwrap_or_default();
        self.show_anchored(&key, &remaining, anchor, self.is_dark);
    }

    fn handle_lbutton_up(&mut self, x: i32, y: i32) {
        let Some(idx) = self
            .cards
            .iter()
            .position(|c| pt_in_rect(&c.card_rect, x, y))
        else {
            return;
        };
        if pt_in_rect(&self.cards[idx].close_rect, x, y) {
            self.close_card_and_reflow(idx);
        } else {
            let target = self.cards[idx].item.clone();
            let can_activate = target.is_current();
            self.hide();
            if can_activate
                && !super::run::post_genie_window_action(
                    Some(self.owner_dock_hwnd),
                    super::run::GenieWindowAction::Activate {
                        hwnd: target.hwnd,
                        pid: target.pid,
                    },
                )
            {
                tracker::activate_window(target.hwnd);
            }
        }
    }

    fn handle_mbutton_up(&mut self, x: i32, y: i32) {
        let Some(idx) = self
            .cards
            .iter()
            .position(|c| pt_in_rect(&c.card_rect, x, y))
        else {
            return;
        };
        self.close_card_and_reflow(idx);
    }
}

impl Drop for PreviewPopup {
    fn drop(&mut self) {
        self.deactivate_peek();
        set_window_long_ptr(self.hwnd, GWLP_USERDATA, 0);
        self.clear_thumbnails();
        self.dcomp_fg = None;
        self.spatial_glass = None;
        if !self.hwnd.is_null() {
            super::external_drop::unregister(self.hwnd as usize);
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn preview_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<PreviewPopup> };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // Dock calls and this procedure can both reenter through User32.
    let Ok(mut popup) = (unsafe { &*ptr }).try_borrow_mut() else {
        if msg == WM_CLOSE {
            unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
            return 0;
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            popup.paint();
            0
        }
        WM_CLOSE => {
            popup.hide();
            0
        }
        WM_SETCURSOR => {
            let cur = if popup.hovered_card.is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            unsafe {
                SetCursor(LoadCursorW(std::ptr::null_mut(), cur));
            }
            1
        }
        WM_MOUSEMOVE => {
            let x = (lparam as u32 & 0xffff) as i16 as i32;
            let y = ((lparam as u32 >> 16) & 0xffff) as i16 as i32;
            popup.handle_mouse_move(x, y);
            0
        }
        WM_TIMER if wparam == PEEK_TIMER_ID => {
            popup.handle_peek_timer();
            0
        }
        WM_MOUSELEAVE => {
            popup.handle_mouse_leave();
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam as u32 & 0xffff) as i16 as i32;
            let y = ((lparam as u32 >> 16) & 0xffff) as i16 as i32;
            popup.handle_lbutton_up(x, y);
            0
        }
        WM_MBUTTONUP => {
            let x = (lparam as u32 & 0xffff) as i16 as i32;
            let y = ((lparam as u32 >> 16) & 0xffff) as i16 as i32;
            popup.handle_mbutton_up(x, y);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests;
