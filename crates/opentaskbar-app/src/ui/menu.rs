//! Native Windows 11 Acrylic + Direct2D/DirectWrite popup context menu with cascading hover submenus.
//!
//! Uses `DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW` (Windows 11 Acrylic glass)
//! with hardware-accelerated Direct2D rounded hover pills, DirectWrite grayscale anti-aliasing,
//! `Segoe UI Variable Text`, and `Segoe Fluent Icons`.
// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(
    clippy::borrow_as_ptr,
    clippy::ref_as_ptr,
    clippy::undocumented_unsafe_blocks
)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(
    clippy::cast_lossless,
    clippy::ref_option,
    clippy::struct_excessive_bools
)]
#![allow(unused_imports)]

use crate::design::d2d::d2d_color_channels as rgba_f;
use crate::platform::win32_helpers::{pt_in_rect, set_dwm_u32, set_window_long_ptr};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use windows::Win32::Foundation::HWND as WinHwnd;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Factory,
    ID2D1HwndRenderTarget, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::HSTRING;
use windows_numerics::Vector2;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME,
    VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetMenu, GetMenuItemCount, GetMenuItemID, GetMenuStringW, GetSystemMenu,
    GetWindowLongPtrW, HWND_TOPMOST, IDC_ARROW, IDC_HAND, LoadCursorW, MF_BYPOSITION, SW_SHOW,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageW, SetCursor, SetForegroundWindow, SetWindowPos,
    ShowWindow, WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SYSCOMMAND,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use opentaskbar_core::settings::{DockSettings, SurfaceBackground, clear_crystal_tint_alpha};

use super::components::{StepMode, step_index};
use super::{ModalStep, modal_loop, register_popup_class};
use crate::design::fonts;
use crate::design::icons::{self, AppIcon};
use crate::design::spatial_glass::{
    DCompForeground, SpatialGlassConfig, SpatialGlassHost, configure_host_backdrop_window,
};
use crate::design::{self, Rgb};
use crate::platform::win32;
use opentaskbar_core::placement::{
    PlacementRequest, PopupAlignment, PopupSide, ScreenRect, place_popup,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const DWMWCP_ROUND: u32 = 2;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
const DWMSBT_TRANSIENTWINDOW: u32 = 3; // Windows 11 Acrylic backdrop
const MENU_W_DIPS: f32 = 268.0;
const MENU_MAX_W_DIPS: f32 = 360.0;
const MENU_WIDTH_HEADROOM_DIPS: f32 = 8.0;
const SUBMENU_W_DIPS: f32 = 232.0;
const MENU_LABEL_SHORTCUT_GAP_DIPS: f32 = 24.0;
const DOCK_POPUP_GAP_DIPS: f32 = 8.0;
const ROW_H_DIPS: f32 = 32.0;
const SEP_H_DIPS: f32 = 9.0;
const PAD_X_DIPS: f32 = 5.0;
const PAD_Y_DIPS: f32 = 5.0;
/// Maximum popup-menu viewport height in DIPs. Taller menus keep their full
/// content but scroll inside a window that always fits on the monitor.
const MENU_MAX_H_DIPS: f32 = 600.0;
/// Time the pointer is allowed to travel from a parent row into the submenu
/// before the submenu is considered abandoned.
const SUBMENU_HOVER_GRACE_MS: u64 = 200;

/// Optional icon image for a menu row, supplied by the caller when the row
/// should show an app's own button image instead of a Fluent glyph. Pixels are
/// top-down straight (unpremultiplied) BGRA32, as produced by the icon cache.
#[derive(Clone, Debug)]
pub struct MenuBitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: std::sync::Arc<[u8]>,
}

impl MenuBitmap {
    #[must_use]
    pub fn new(width: u32, height: u32, bgra: impl Into<std::sync::Arc<[u8]>>) -> Self {
        Self {
            width,
            height,
            bgra: bgra.into(),
        }
    }

    #[must_use]
    pub fn is_usable(&self) -> bool {
        self.width > 0
            && self.height > 0
            && (self.width as usize)
                .checked_mul(self.height as usize)
                .is_some_and(|px| px.checked_mul(4).is_some_and(|len| self.bgra.len() >= len))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuIcon {
    /// No glyph at all: the icon column is left blank and the label keeps its
    /// usual alignment. Used for app-provided entries with no own image.
    None,
    Search,
    Settings,
    Activity,
    Folder,
    Terminal,
    Shield,
    Play,
    Monitor,
    Refresh,
    Power,
    Plus,
    Pin,
    Close,
    Trash,
    ChevronLeft,
    ChevronRight,
    Layers,
    Bell,
    Focus,
}

#[derive(Clone, Debug)]
pub enum MenuEntry {
    Item {
        id: u32,
        icon: MenuIcon,
        /// Optional app-supplied image drawn in the icon column in place of a glyph.
        image: Option<MenuBitmap>,
        label: String,
        shortcut: Option<String>,
        destructive: bool,
    },
    Submenu {
        icon: MenuIcon,
        label: String,
        items: Vec<MenuEntry>,
    },
    Separator,
}

impl MenuEntry {
    pub fn item(id: u32, icon: MenuIcon, label: impl Into<String>) -> Self {
        Self::item_with_image(id, icon, None, label)
    }

    /// Item with an app-supplied icon image. The image takes precedence over
    /// `icon`; when absent, `MenuIcon::None` leaves the column blank.
    pub fn item_with_image(
        id: u32,
        icon: MenuIcon,
        image: Option<MenuBitmap>,
        label: impl Into<String>,
    ) -> Self {
        Self::Item {
            id,
            icon,
            image,
            label: label.into(),
            shortcut: None,
            destructive: false,
        }
    }

    pub fn with_shortcut(
        id: u32,
        icon: MenuIcon,
        label: impl Into<String>,
        shortcut: impl Into<String>,
    ) -> Self {
        Self::Item {
            id,
            icon,
            image: None,
            label: label.into(),
            shortcut: Some(shortcut.into()),
            destructive: false,
        }
    }

    pub fn destructive(id: u32, icon: MenuIcon, label: impl Into<String>) -> Self {
        Self::Item {
            id,
            icon,
            image: None,
            label: label.into(),
            shortcut: None,
            destructive: true,
        }
    }

    pub fn submenu(icon: MenuIcon, label: impl Into<String>, items: Vec<MenuEntry>) -> Self {
        Self::Submenu {
            icon,
            label: label.into(),
            items,
        }
    }
}

/// Stroke style for popup surfaces (menus and flyouts).
///
/// `width_dips <= 0.0` disables the stroke entirely. Values are clamped to the
/// settings UI range (`0..8`) and invalid (NaN/infinite) widths fall back to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderStyle {
    pub rgb: Rgb,
    pub width_dips: f32,
    /// True only when the owning surface (`menu_background` / `widget_background`) is in Glass mode.
    pub glass_mode: bool,
    /// Clear Crystal translucent tint alpha derived from the surface opacity.
    pub glass_tint_alpha: f32,
    /// Full optical Clear Crystal configuration used by `SpatialGlassHost` in Glass mode.
    pub glass_config: SpatialGlassConfig,
}

impl BorderStyle {
    /// Palette hairline used by call sites that do not have `DockSettings`.
    pub fn default_for(is_dark: bool) -> Self {
        Self {
            rgb: design::active_palette(is_dark).border_rgb,
            width_dips: 1.0,
            glass_mode: true,
            glass_tint_alpha: clear_crystal_tint_alpha(0.9, is_dark),
            glass_config: SpatialGlassConfig::default_glass(is_dark, 0.9),
        }
    }

    /// Popup menus follow the `menu_border_*` and `menu_background` settings.
    pub fn from_menu_settings(is_dark: bool, settings: &DockSettings) -> Self {
        let mut style = Self::from_settings(
            is_dark,
            &settings.menu_border_color,
            settings.menu_border_thickness,
        );
        style.glass_mode = settings.menu_background == SurfaceBackground::Glass;
        style.glass_tint_alpha = clear_crystal_tint_alpha(settings.menu_opacity, is_dark);
        // Active theme packs tint the glass body and rim; stock themes stay neutral.
        let (tint, rim) = design::theme::theme_surface_tint("MenuMaterial", "DockBorderMaterial");
        style.glass_config = SpatialGlassConfig::from_settings(
            settings,
            settings.menu_background,
            settings.menu_opacity,
            is_dark,
            false,
        )
        .with_theme_tint(tint, rim);
        style
    }

    /// Widget flyouts follow the `widget_border_*` and `widget_background` settings.
    pub fn from_widget_settings(is_dark: bool, settings: &DockSettings) -> Self {
        let mut style = Self::from_settings(
            is_dark,
            &settings.widget_border_color,
            settings.widget_border_thickness,
        );
        style.glass_mode = settings.widget_background == SurfaceBackground::Glass;
        style.glass_tint_alpha = clear_crystal_tint_alpha(settings.widget_opacity, is_dark);
        style.glass_config = SpatialGlassConfig::from_settings(
            settings,
            settings.widget_background,
            settings.widget_opacity,
            is_dark,
            false,
        );
        style
    }

    fn from_settings(is_dark: bool, color: &Option<String>, thickness: f64) -> Self {
        let rgb = color
            .as_deref()
            .and_then(design::parse_hex_rgb)
            .unwrap_or_else(|| design::active_palette(is_dark).border_rgb);
        let width_dips = if thickness.is_finite() {
            thickness.clamp(0.0, 8.0) as f32
        } else {
            1.0
        };
        Self {
            rgb,
            width_dips,
            glass_mode: true,
            glass_tint_alpha: clear_crystal_tint_alpha(0.9, is_dark),
            glass_config: SpatialGlassConfig::default_glass(is_dark, 0.9),
        }
    }
}

/// Screen edge a dock or bar is anchored to, used to place popup menus cleanly
/// outside the visible pill without guessing from raw HWND dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEdge {
    Bottom,
    Top,
    Left,
    Right,
}

/// Explicit physical screen-pixel anchor for popup menus opened from a dock or top bar.
#[derive(Clone, Copy, Debug)]
pub struct MenuAnchor {
    /// Visible dock/bar pill rect in physical screen pixels (excluding transparent headroom).
    pub visible_rect: windows::Win32::Foundation::RECT,
    /// Known dock edge, or `None` for cursor-anchored popups (e.g., flyouts/trays).
    pub edge: Option<MenuEdge>,
}

/// Explicit origin for the next popup menu on this UI thread. Set by dock
/// right-click handling so the menu opens at the clicked icon instead of at
/// whatever position the cursor drifted to while the modal loop ran.
#[derive(Clone, Copy)]
pub(crate) struct MenuOrigin {
    point: POINT,
    anchor: Option<MenuAnchor>,
}

thread_local! {
    static EXPLICIT_MENU_ORIGIN: std::cell::RefCell<Option<MenuOrigin>> =
        const { std::cell::RefCell::new(None) };
}

pub(crate) struct MenuTextFormats {
    dwrite: IDWriteFactory,
    text_fmt: IDWriteTextFormat,
    hint_fmt: IDWriteTextFormat,
    icon_fmt: IDWriteTextFormat,
    chevron_fmt: IDWriteTextFormat,
}

pub(crate) struct MenuD2d {
    rt: ID2D1HwndRenderTarget,
    formats: MenuTextFormats,
}

pub(crate) struct MenuPane {
    hwnd: HWND,
    dpi: f32,
    is_dark: bool,
    acrylic: bool,
    screen_rect: RECT,
    entries: Vec<MenuEntry>,
    /// Full, unscrolled content height in physical pixels (all rows).
    content_h: i32,
    /// Viewport height in physical pixels; the HWND is never taller than this.
    viewport_h: i32,
    /// Scroll offset in physical pixels into `content_h`.
    scroll_y: i32,
    row_rects: Vec<Option<RECT>>,
    hovered: Option<usize>,
    /// Keyboard cursor over selectable rows; independent of hover so mouse and
    /// keyboard highlighting can coexist without fighting each other.
    keyboard_index: Option<usize>,
    open_submenu_idx: Option<usize>,
    tracking: bool,
    d2d: Option<MenuD2d>,
    /// Clear Crystal optical glass host (`topmost = false`) + DComp foreground (`topmost = true`),
    /// active strictly when `border.glass_config.enabled` is true.
    spatial_glass: Option<SpatialGlassHost>,
    dcomp_fg: Option<DCompForeground>,
    glass_formats: Option<MenuTextFormats>,
    is_submenu: bool,
    border: BorderStyle,
    session: *mut MenuSession,
}

pub(crate) struct MenuSession {
    hinstance: windows_sys::Win32::Foundation::HINSTANCE,
    class_name: Vec<u16>,
    dpi: f32,
    is_dark: bool,
    border: BorderStyle,
    root: *mut MenuPane,
    submenu: Option<Box<MenuPane>>,
    /// Monotonic open time, used for the parent-to-submenu travel grace window.
    submenu_opened_at: Option<Instant>,
    /// Cached parent geometry (screen coords) so hover checks never need to
    /// hold a borrow of `root` while closing the submenu.
    submenu_parent_rect: Option<RECT>,
    submenu_parent_row: Option<RECT>,
    selected_id: Option<u32>,
    done: AtomicBool,
}

use opentaskbar_core::wide;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuKeyAction {
    Escape,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Left,
    Right,
    Confirm,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuCloseAction {
    None,
    EndSession,
}

#[cfg(test)]
fn compute_menu_width_dips(entries: &[MenuEntry], min_w: f32, max_w: f32) -> f32 {
    let formats = create_menu_formats();
    compute_menu_width_dips_with_formats(entries, min_w, max_w, formats.as_ref())
}

/// Snapshot of immutable session data needed to create a pane.
///
/// Passed by value so `open_submenu` never has to borrow the `MenuSession` it
/// already holds mutably while Win32 synchronously dispatches messages.
#[derive(Clone, Copy)]
pub(crate) struct SessionInfo {
    /// Raw pointer only: never dereferenced by `create_pane_window`, so no borrow
    /// of the (possibly mutably borrowed) `MenuSession` is created there.
    session: *mut MenuSession,
    hinstance: windows_sys::Win32::Foundation::HINSTANCE,
    class_name: *const u16,
    dpi: f32,
    is_dark: bool,
    border: BorderStyle,
}

impl MenuSession {
    fn info(&mut self) -> SessionInfo {
        SessionInfo {
            session: self as *mut MenuSession,
            hinstance: self.hinstance,
            class_name: self.class_name.as_ptr(),
            dpi: self.dpi,
            is_dark: self.is_dark,
            border: self.border,
        }
    }
}

impl MenuSession {
    fn close_submenu(&mut self) {
        if let Some(mut sub) = self.submenu.take() {
            destroy_pane(&mut sub);
        }
        self.submenu_opened_at = None;
        self.submenu_parent_rect = None;
        self.submenu_parent_row = None;
        if !self.root.is_null() {
            let root = unsafe { &mut *self.root };
            if root.open_submenu_idx.take().is_some() {
                unsafe {
                    InvalidateRect(root.hwnd, std::ptr::null(), 0);
                }
            }
        }
    }

    fn open_submenu(&mut self, parent_idx: usize, items: Vec<MenuEntry>, row_rect: RECT) {
        if self.root.is_null() || items.is_empty() {
            return;
        }
        // Snapshot before borrowing the root pane: `create_pane_window` can
        // synchronously dispatch messages, so it must not borrow `self`.
        let info = self.info();
        let root = unsafe { &mut *self.root };
        if root.open_submenu_idx == Some(parent_idx) && self.submenu.is_some() {
            return;
        }
        if let Some(mut old) = self.submenu.take() {
            destroy_pane(&mut old);
        }
        let sub_formats = create_menu_formats();
        let sub_width_dips = compute_menu_width_dips_with_formats(
            &items,
            SUBMENU_W_DIPS,
            menu_max_width_dips(),
            sub_formats.as_ref(),
        );
        let dpi = self.dpi.max(0.5);
        let (sub_w, sub_content_h, _) = measure_entries(&items, sub_width_dips, dpi);
        let (work_area, _) =
            crate::ui::flyout::monitor_work_area_at(root.screen_rect.left, root.screen_rect.top);
        let margin = (8.0 * dpi).round() as i32;
        // Submenus use the same capped viewport as root menus; a deeply nested
        // menu never grows past the monitor it is shown on.
        let sub_h = capped_viewport_height_px(
            sub_content_h,
            work_area.bottom.saturating_sub(work_area.top),
            margin,
            dpi,
        );
        let pad_y = (PAD_Y_DIPS * dpi).round() as i32;
        let ideal_y = root.screen_rect.top + row_rect.top - pad_y;
        let placement = place_popup(PlacementRequest {
            anchor: ScreenRect {
                left: root.screen_rect.left,
                top: root.screen_rect.top,
                right: root.screen_rect.right,
                bottom: root.screen_rect.bottom,
            },
            work_area: ScreenRect {
                left: work_area.left,
                top: work_area.top,
                right: work_area.right,
                bottom: work_area.bottom,
            },
            popup_width: sub_w,
            popup_height: sub_h,
            preferred_side: PopupSide::Right,
            alignment: PopupAlignment::At(ideal_y),
            gap: 0,
            margin,
            flip_when_needed: true,
        });

        if let Some(sub_pane) = create_pane_window(
            info,
            items,
            sub_width_dips,
            sub_h,
            placement.rect.left,
            placement.rect.top,
            true,
            sub_formats,
        ) {
            self.submenu = Some(sub_pane);
            root.open_submenu_idx = Some(parent_idx);
            self.submenu_opened_at = Some(Instant::now());
            self.submenu_parent_rect = Some(root.screen_rect);
            self.submenu_parent_row = row_rects_row(root, parent_idx);
            unsafe {
                InvalidateRect(root.hwnd, std::ptr::null(), 0);
            }
        }
    }

    /// Re-evaluates the hovered submenu against the current pointer position.
    ///
    /// Only owned geometry is read from the panes: `root` aliases the pane
    /// pointer used by `WndProc`, so no `&MenuPane` may be alive while
    /// `close_submenu` takes `&mut MenuSession` and mutates the root pane.
    fn refresh_submenu_hover(&mut self, pointer_screen: Option<(i32, i32)>) {
        if self.submenu.is_none() {
            return;
        }
        let elapsed_ms = self
            .submenu_opened_at
            .map(|opened| opened.elapsed().as_millis().min(u64::MAX as u128) as u64);
        let submenu_rect = self.submenu.as_ref().map(|sub| sub.screen_rect);
        if should_close_submenu(
            true,
            elapsed_ms,
            pointer_screen,
            self.submenu_parent_rect,
            self.submenu_parent_row,
            submenu_rect,
            SUBMENU_HOVER_GRACE_MS,
        ) {
            self.close_submenu();
        }
    }
}

/// Copies the screen-space rect of a parent pane's row (if any), shifted by the
/// current scroll offset so submenus align with the row the user actually sees.
fn row_rects_row(pane: &MenuPane, idx: usize) -> Option<RECT> {
    pane.row_rects.get(idx).copied().flatten().map(|row| {
        let mut shifted = row;
        shifted.top -= pane.scroll_y;
        shifted.bottom -= pane.scroll_y;
        screen_row_rect(&pane.screen_rect, &shifted)
    })
}

impl MenuPane {
    fn live_client_size_px(&self) -> (u32, u32) {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        if !self.hwnd.is_null() && unsafe { GetClientRect(self.hwnd, &mut rc) } != 0 {
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;
            return (w, h);
        }
        let w = (self.screen_rect.right - self.screen_rect.left).max(1) as u32;
        let h = (self.screen_rect.bottom - self.screen_rect.top).max(1) as u32;
        (w, h)
    }

    fn paint_glass_surface(&mut self) {
        let Some(ref fmts) = self.glass_formats else {
            return;
        };
        let (w_px, h_px) = self.live_client_size_px();
        let dpi = self.dpi.max(0.5);
        let is_dark = self.is_dark;
        let actual_width_dips = (w_px as f32) / dpi;
        let actual_height_dips = (h_px as f32) / dpi;
        let border = self.border;
        let hovered = self.hovered;
        let keyboard_index = self.keyboard_index;
        let open_submenu_idx = self.open_submenu_idx;
        let scroll_y = self.scroll_y;
        let viewport_h = self.viewport_h;
        let entries = &self.entries;
        let row_rects = &self.row_rects;
        if let Some(ref mut fg) = self.dcomp_fg {
            let _ = fg.draw(w_px, h_px, dpi, |dc| {
                let rt: &ID2D1RenderTarget = dc;
                draw_menu_entries_rt(
                    rt,
                    fmts,
                    entries,
                    row_rects,
                    is_dark,
                    true,
                    true,
                    dpi,
                    actual_width_dips,
                    actual_height_dips,
                    border,
                    hovered,
                    keyboard_index,
                    open_submenu_idx,
                    scroll_y,
                    viewport_h,
                )
            });
        }
    }

    fn paint(&mut self) {
        let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
        let hdc = unsafe { BeginPaint(self.hwnd, &mut ps) };
        if hdc.is_null() {
            return;
        }
        if self.dcomp_fg.is_some() {
            self.paint_glass_surface();
        } else if let Some(ref d2d) = self.d2d {
            let _ = self.paint_d2d(d2d);
        }
        unsafe {
            EndPaint(self.hwnd, &ps);
        }
    }

    fn paint_d2d(&self, d2d: &MenuD2d) -> windows::core::Result<()> {
        let rt: &ID2D1RenderTarget = &d2d.rt;
        let (w_px, h_px) = self.live_client_size_px();
        let dpi = self.dpi.max(0.5);
        let actual_width_dips = (w_px as f32) / dpi;
        let actual_height_dips = (h_px as f32) / dpi;
        unsafe {
            rt.BeginDraw();
        }
        let res = draw_menu_entries_rt(
            rt,
            &d2d.formats,
            &self.entries,
            &self.row_rects,
            self.is_dark,
            self.acrylic,
            false,
            dpi,
            actual_width_dips,
            actual_height_dips,
            self.border,
            self.hovered,
            self.keyboard_index,
            self.open_submenu_idx,
            self.scroll_y,
            self.viewport_h,
        );
        unsafe {
            let end_res = rt.EndDraw(None, None);
            res.and(end_res)
        }
    }
}

thread_local! {
    /// Menu `WndProc` frames currently active on this UI thread. Synchronous
    /// Win32 calls (`SetWindowPos`, `ShowWindow`, `DestroyWindow`) can dispatch
    /// messages back into the same window; a re-entrant call must not create a
    /// second `&mut` to the same `MenuPane` / `MenuSession`.
    static MENU_WNDPROC_ACTIVE: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// HWND-based re-entrancy guard, mirroring the dock's `DockWndProcGuard`.
pub(crate) struct MenuWndProcGuard {
    hwnd: usize,
}

impl MenuWndProcGuard {
    fn try_enter(hwnd: usize) -> Option<Self> {
        MENU_WNDPROC_ACTIVE.with(|active| {
            let mut active = active.borrow_mut();
            if active.contains(&hwnd) {
                None
            } else {
                active.push(hwnd);
                Some(Self { hwnd })
            }
        })
    }
}

impl Drop for MenuWndProcGuard {
    fn drop(&mut self) {
        MENU_WNDPROC_ACTIVE.with(|active| {
            active.borrow_mut().retain(|&h| h != self.hwnd);
        });
    }
}

// Modularized facade: implementation lives in the sibling `mod` files below.
mod input;
mod layout;
mod model;
mod paint;

pub use self::input::*;
pub use self::layout::*;
pub use self::model::*;
pub use self::paint::*;

#[cfg(test)]
mod tests;
