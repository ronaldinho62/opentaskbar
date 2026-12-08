//! Full-virtual-desktop interactive eyedropper overlay with a precision
//! `IDC_CROSS` crosshair cursor, 11×11 zoomed magnifying loupe, live HEX/RGB
//! readout, and exact `BitBlt(..., SRCCOPY | CAPTUREBLT)` pixel sampling.

use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CAPTUREBLT, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DIB_RGB_COLORS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, GdiFlush, GetDC, GetMonitorInfoW, HBITMAP, HDC,
    HFONT, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, HCURSOR, IDC_CROSS,
    LoadCursorW, MSG, PostQuitMessage, RegisterClassExW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW, SetCursor, SetCursorPos, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE,
    WM_CAPTURECHANGED, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_MOUSEMOVE, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONDOWN, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::design::Rgb;
use crate::widgets::color_math;

use super::{
    PICK_SAMPLE_DELAY_MS, SharedPickedColors, copy_text_to_clipboard, record_picked_color,
};

/// Half-span of the magnified pixel grid (`11 × 11` sampled pixels).
pub(crate) const LOUPE_RADIUS: i32 = 5;
/// Total sampled pixels per axis in the magnifying loupe.
pub(crate) const LOUPE_GRID: i32 = LOUPE_RADIUS * 2 + 1;
/// Physical pixels per zoomed cell in the loupe.
pub(crate) const LOUPE_CELL_PX: i32 = 14;
/// Total pixel dimension of the zoomed square (`11 * 14 = 154`).
pub(crate) const LOUPE_GRID_PX: i32 = LOUPE_GRID * LOUPE_CELL_PX;
/// Card inner padding in physical pixels.
const HUD_PAD: i32 = 10;
/// Total loupe HUD card width (`10 + 154 + 10`).
pub(crate) const HUD_W: i32 = LOUPE_GRID_PX + HUD_PAD * 2;
/// Total loupe HUD card height (`10 + 154 + 10 + 36 + 26`).
pub(crate) const HUD_H: i32 = LOUPE_GRID_PX + HUD_PAD * 2 + 62;
/// Distance between the cursor hotspot and the loupe HUD corner.
const HUD_CURSOR_OFFSET: i32 = 24;
/// Margin kept between the loupe HUD and the monitor edges.
const HUD_EDGE_MARGIN: i32 = 8;
/// Guard against absurd virtual desktop dimensions (> 64 megapixels).
const MAX_CAPTURE_PIXELS: u64 = 64_000_000;

static PICK_SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);
static OVERLAY_CLASS_ATOM: OnceLock<u16> = OnceLock::new();

/// RAII lock ensuring at most one interactive eyedropper overlay runs at once.
pub(crate) struct PickSessionGuard {
    _private: (),
}

impl PickSessionGuard {
    pub(crate) fn try_acquire() -> Option<Self> {
        PICK_SESSION_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self { _private: () })
    }
}

impl Drop for PickSessionGuard {
    fn drop(&mut self) {
        PICK_SESSION_ACTIVE.store(false, Ordering::Release);
    }
}

/// Decodes one `(r, g, b)` pixel from a top-down 32-bit BGRA buffer.
#[must_use]
pub(crate) fn pixel_from_bgra_slice(
    bgra: &[u8],
    width: i32,
    height: i32,
    local_x: i32,
    local_y: i32,
) -> Option<Rgb> {
    if width <= 0
        || height <= 0
        || local_x < 0
        || local_y < 0
        || local_x >= width
        || local_y >= height
    {
        return None;
    }
    let row = usize::try_from(local_y).ok()?;
    let col = usize::try_from(local_x).ok()?;
    let stride = usize::try_from(width).ok()?;
    let offset = row.checked_mul(stride)?.checked_add(col)?.checked_mul(4)?;
    let b = *bgra.get(offset)?;
    let g = *bgra.get(offset + 1)?;
    let r = *bgra.get(offset + 2)?;
    Some((r, g, b))
}

/// Computes the loupe HUD top-left position in virtual-screen coordinates,
/// flipping horizontally or vertically so the card stays completely inside the
/// cursor's active monitor bounds (including negative secondary-monitor coords).
#[must_use]
pub(crate) fn place_loupe_hud(
    cursor: (i32, i32),
    hud_size: (i32, i32),
    monitor: (i32, i32, i32, i32),
) -> (i32, i32) {
    let (cx, cy) = cursor;
    let (hw, hh) = hud_size;
    let (left, top, right, bottom) = monitor;

    let min_x = left + HUD_EDGE_MARGIN;
    let max_x = (right - HUD_EDGE_MARGIN - hw).max(min_x);
    let right_x = cx + HUD_CURSOR_OFFSET;
    let hud_x = if right_x + hw <= right - HUD_EDGE_MARGIN {
        right_x
    } else {
        cx - HUD_CURSOR_OFFSET - hw
    }
    .clamp(min_x, max_x);

    let min_y = top + HUD_EDGE_MARGIN;
    let max_y = (bottom - HUD_EDGE_MARGIN - hh).max(min_y);
    let below_y = cy + HUD_CURSOR_OFFSET;
    let hud_y = if below_y + hh <= bottom - HUD_EDGE_MARGIN {
        below_y
    } else {
        cy - HUD_CURSOR_OFFSET - hh
    }
    .clamp(min_y, max_y);

    (hud_x, hud_y)
}

/// True when two Win32 rectangles have a non-empty intersection.
#[must_use]
pub(crate) fn rects_intersect(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

/// Converts `(r, g, b)` to Win32 `COLORREF` (`0x00BBGGRR`).
#[must_use]
pub(crate) const fn rgb_to_colorref(rgb: Rgb) -> COLORREF {
    (rgb.0 as u32) | ((rgb.1 as u32) << 8) | ((rgb.2 as u32) << 16)
}

#[inline]
fn put_px(buf: &mut [u8], width: i32, height: i32, x: i32, y: i32, rgb: Rgb) {
    if x < 0 || y < 0 || x >= width || y >= height {
        return;
    }
    let idx = ((y as usize) * (width as usize) + (x as usize)) * 4;
    if idx + 3 < buf.len() {
        buf[idx] = rgb.2;
        buf[idx + 1] = rgb.1;
        buf[idx + 2] = rgb.0;
        buf[idx + 3] = 0xFF;
    }
}

fn fill_rect_bgra(buf: &mut [u8], width: i32, height: i32, rect: (i32, i32, i32, i32), rgb: Rgb) {
    let (x0, y0, x1, y1) = rect;
    let lx = x0.max(0);
    let ly = y0.max(0);
    let rx = x1.min(width);
    let ry = y1.min(height);
    for y in ly..ry {
        for x in lx..rx {
            put_px(buf, width, height, x, y, rgb);
        }
    }
}

fn frame_rect_bgra(buf: &mut [u8], width: i32, height: i32, rect: (i32, i32, i32, i32), rgb: Rgb) {
    let (x0, y0, x1, y1) = rect;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for x in x0..x1 {
        put_px(buf, width, height, x, y0, rgb);
        put_px(buf, width, height, x, y1 - 1, rgb);
    }
    for y in y0..y1 {
        put_px(buf, width, height, x0, y, rgb);
        put_px(buf, width, height, x1 - 1, y, rgb);
    }
}

/// Blends a subtle grid separator color against the sampled cell color so grid
/// lines remain legible on both bright and dark pixels without washing them out.
#[inline]
fn gridline_tone(rgb: Rgb) -> Rgb {
    let luma = (u16::from(rgb.0) * 77 + u16::from(rgb.1) * 150 + u16::from(rgb.2) * 29) >> 8;
    if luma > 128 {
        (
            rgb.0.saturating_sub(34),
            rgb.1.saturating_sub(34),
            rgb.2.saturating_sub(34),
        )
    } else {
        (
            rgb.0.saturating_add(34),
            rgb.1.saturating_add(34),
            rgb.2.saturating_add(34),
        )
    }
}

/// Renders the loupe card's pixels (card frame, 11×11 magnified grid, pixel
/// gridlines, high-contrast double-ring center reticle, and live color swatch)
/// directly into a `HUD_W × HUD_H` top-down 32-bit BGRA buffer.
pub(crate) fn render_loupe_pixels(
    buf: &mut [u8],
    center: Rgb,
    mut sample_offset: impl FnMut(i32, i32) -> Rgb,
) {
    // Card background + outer frame.
    fill_rect_bgra(buf, HUD_W, HUD_H, (0, 0, HUD_W, HUD_H), (0x14, 0x17, 0x20));
    frame_rect_bgra(buf, HUD_W, HUD_H, (0, 0, HUD_W, HUD_H), (0x44, 0x4C, 0x5E));

    // Magnified 11×11 grid frame.
    let gx = HUD_PAD;
    let gy = HUD_PAD;
    frame_rect_bgra(
        buf,
        HUD_W,
        HUD_H,
        (
            gx - 1,
            gy - 1,
            gx + LOUPE_GRID_PX + 1,
            gy + LOUPE_GRID_PX + 1,
        ),
        (0x32, 0x38, 0x48),
    );

    for dy in -LOUPE_RADIUS..=LOUPE_RADIUS {
        for dx in -LOUPE_RADIUS..=LOUPE_RADIUS {
            let rgb = sample_offset(dx, dy);
            let cell_x = gx + (dx + LOUPE_RADIUS) * LOUPE_CELL_PX;
            let cell_y = gy + (dy + LOUPE_RADIUS) * LOUPE_CELL_PX;
            fill_rect_bgra(
                buf,
                HUD_W,
                HUD_H,
                (
                    cell_x,
                    cell_y,
                    cell_x + LOUPE_CELL_PX,
                    cell_y + LOUPE_CELL_PX,
                ),
                rgb,
            );
            let sep = gridline_tone(rgb);
            if dx < LOUPE_RADIUS {
                for py in cell_y..(cell_y + LOUPE_CELL_PX) {
                    put_px(buf, HUD_W, HUD_H, cell_x + LOUPE_CELL_PX - 1, py, sep);
                }
            }
            if dy < LOUPE_RADIUS {
                for px in cell_x..(cell_x + LOUPE_CELL_PX) {
                    put_px(buf, HUD_W, HUD_H, px, cell_y + LOUPE_CELL_PX - 1, sep);
                }
            }
        }
    }

    // High-contrast double-ring reticle on the exact center pixel.
    let cx0 = gx + LOUPE_RADIUS * LOUPE_CELL_PX;
    let cy0 = gy + LOUPE_RADIUS * LOUPE_CELL_PX;
    let cx1 = cx0 + LOUPE_CELL_PX;
    let cy1 = cy0 + LOUPE_CELL_PX;
    frame_rect_bgra(
        buf,
        HUD_W,
        HUD_H,
        (cx0 - 1, cy0 - 1, cx1 + 1, cy1 + 1),
        (0, 0, 0),
    );
    frame_rect_bgra(buf, HUD_W, HUD_H, (cx0, cy0, cx1, cy1), (255, 255, 255));

    // Live color swatch box under the grid.
    let sw_x = HUD_PAD;
    let sw_y = gy + LOUPE_GRID_PX + 10;
    let sw_size = 32;
    fill_rect_bgra(
        buf,
        HUD_W,
        HUD_H,
        (sw_x, sw_y, sw_x + sw_size, sw_y + sw_size),
        center,
    );
    frame_rect_bgra(
        buf,
        HUD_W,
        HUD_H,
        (sw_x, sw_y, sw_x + sw_size, sw_y + sw_size),
        (0x68, 0x72, 0x88),
    );

    // Subtle footer rule.
    let rule_y = sw_y + sw_size + 7;
    fill_rect_bgra(
        buf,
        HUD_W,
        HUD_H,
        (HUD_PAD, rule_y, HUD_W - HUD_PAD, rule_y + 1),
        (0x28, 0x2E, 0x3D),
    );
}

/// Owned 32-bit top-down BGRA DIBSection + memory DC containing a frozen
/// desktop rectangle captured via `BitBlt(..., SRCCOPY | CAPTUREBLT)`.
struct DesktopSurface {
    origin_x: i32,
    origin_y: i32,
    width: i32,
    height: i32,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    byte_len: usize,
}

impl DesktopSurface {
    fn capture_rect(origin_x: i32, origin_y: i32, width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let pixels = u64::try_from(width)
            .ok()?
            .checked_mul(u64::try_from(height).ok()?)?;
        if pixels > MAX_CAPTURE_PIXELS {
            return None;
        }
        let byte_len = usize::try_from(pixels.checked_mul(4)?).ok()?;

        // SAFETY: `screen_dc` is released on every exit path; `mem_dc` and
        // `bitmap` are either cleaned up immediately on error or owned by
        // `DesktopSurface` and freed in `Drop`.
        unsafe {
            let screen_dc = GetDC(null_mut());
            if screen_dc.is_null() {
                return None;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(null_mut(), screen_dc);
                return None;
            }

            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };

            let mut raw_bits: *mut core::ffi::c_void = null_mut();
            let bitmap = CreateDIBSection(
                mem_dc,
                &raw const bmi,
                DIB_RGB_COLORS,
                &raw mut raw_bits,
                null_mut(),
                0,
            );
            if bitmap.is_null() || raw_bits.is_null() {
                if !bitmap.is_null() {
                    DeleteObject(bitmap.cast());
                }
                DeleteDC(mem_dc);
                ReleaseDC(null_mut(), screen_dc);
                return None;
            }

            let old_obj = SelectObject(mem_dc, bitmap.cast());
            let blt_ok = BitBlt(
                mem_dc,
                0,
                0,
                width,
                height,
                screen_dc,
                origin_x,
                origin_y,
                SRCCOPY | CAPTUREBLT,
            );
            GdiFlush();
            ReleaseDC(null_mut(), screen_dc);

            if blt_ok == 0 {
                SelectObject(mem_dc, old_obj);
                DeleteObject(bitmap.cast());
                DeleteDC(mem_dc);
                return None;
            }

            Some(Self {
                origin_x,
                origin_y,
                width,
                height,
                mem_dc,
                bitmap,
                old_obj,
                bits: raw_bits.cast::<u8>(),
                byte_len,
            })
        }
    }

    fn capture_virtual_screen() -> Option<Self> {
        // SAFETY: read-only Win32 virtual screen metrics.
        let (x, y, w, h) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        Self::capture_rect(x, y, w, h)
    }

    fn pixel_at(&self, screen_x: i32, screen_y: i32) -> Option<Rgb> {
        let local_x = screen_x.checked_sub(self.origin_x)?;
        let local_y = screen_y.checked_sub(self.origin_y)?;
        // SAFETY: `self.bits` points to `self.byte_len` bytes owned by
        // `self.bitmap`, which stays alive until `DesktopSurface::drop`.
        let slice = unsafe { std::slice::from_raw_parts(self.bits, self.byte_len) };
        pixel_from_bgra_slice(slice, self.width, self.height, local_x, local_y)
    }

    fn sample_or_black(&self, screen_x: i32, screen_y: i32) -> Rgb {
        self.pixel_at(screen_x, screen_y).unwrap_or((0, 0, 0))
    }
}

impl Drop for DesktopSurface {
    fn drop(&mut self) {
        // SAFETY: restores the original bitmap into `mem_dc` before deleting
        // our DIBSection and memory DC.
        unsafe {
            SelectObject(self.mem_dc, self.old_obj);
            DeleteObject(self.bitmap.cast());
            DeleteDC(self.mem_dc);
        }
    }
}

/// Reusable `HUD_W × HUD_H` offscreen DIBSection and fonts for flicker-free
/// loupe card compositing with zero per-frame GDI handle allocation.
struct LoupeSurface {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    byte_len: usize,
    font_hex: HFONT,
    font_sub: HFONT,
}

impl LoupeSurface {
    fn create(reference_dc: HDC) -> Option<Self> {
        let byte_len = (HUD_W as usize) * (HUD_H as usize) * 4;
        // SAFETY: creates a small offscreen DIBSection and two cached fonts;
        // every handle is cleaned up on failure or in `Drop`.
        unsafe {
            let mem_dc = CreateCompatibleDC(reference_dc);
            if mem_dc.is_null() {
                return None;
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: HUD_W,
                biHeight: -HUD_H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut raw_bits: *mut core::ffi::c_void = null_mut();
            let bitmap = CreateDIBSection(
                mem_dc,
                &raw const bmi,
                DIB_RGB_COLORS,
                &raw mut raw_bits,
                null_mut(),
                0,
            );
            if bitmap.is_null() || raw_bits.is_null() {
                if !bitmap.is_null() {
                    DeleteObject(bitmap.cast());
                }
                DeleteDC(mem_dc);
                return None;
            }
            let old_obj = SelectObject(mem_dc, bitmap.cast());
            let face = wide("Segoe UI");
            let font_hex = CreateFontW(-15, 0, 0, 0, 700, 0, 0, 0, 0, 0, 0, 5, 0, face.as_ptr());
            let font_sub = CreateFontW(-11, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 5, 0, face.as_ptr());
            Some(Self {
                mem_dc,
                bitmap,
                old_obj,
                bits: raw_bits.cast::<u8>(),
                byte_len,
                font_hex,
                font_sub,
            })
        }
    }

    fn paint_card(
        &mut self,
        target_dc: HDC,
        surface: &DesktopSurface,
        cursor_x: i32,
        cursor_y: i32,
        client_x: i32,
        client_y: i32,
    ) {
        let center = surface.sample_or_black(cursor_x, cursor_y);
        // SAFETY: `GdiFlush` finishes any queued GDI read from `self.bitmap`
        // before CPU writes into `self.bits`.
        unsafe {
            GdiFlush();
            let buf = std::slice::from_raw_parts_mut(self.bits, self.byte_len);
            render_loupe_pixels(buf, center, |dx, dy| {
                surface.sample_or_black(cursor_x + dx, cursor_y + dy)
            });

            SetBkMode(self.mem_dc, TRANSPARENT as i32);

            let text_x = HUD_PAD + 32 + 8;
            let text_r = HUD_W - HUD_PAD;
            let sw_y = HUD_PAD + LOUPE_GRID_PX + 10;

            let hex = wide(&color_math::format_color_hex(center));
            let old_font = if !self.font_hex.is_null() {
                SelectObject(self.mem_dc, self.font_hex.cast())
            } else {
                null_mut()
            };
            SetTextColor(self.mem_dc, rgb_to_colorref((248, 250, 252)));
            let mut hex_rc = RECT {
                left: text_x,
                top: sw_y - 1,
                right: text_r,
                bottom: sw_y + 17,
            };
            DrawTextW(
                self.mem_dc,
                hex.as_ptr(),
                (hex.len().saturating_sub(1)) as i32,
                &raw mut hex_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            if !self.font_sub.is_null() {
                SelectObject(self.mem_dc, self.font_sub.cast());
            }
            SetTextColor(self.mem_dc, rgb_to_colorref((168, 178, 196)));
            let rgb_text = wide(&color_math::format_color_rgb(center));
            let mut rgb_rc = RECT {
                left: text_x,
                top: sw_y + 17,
                right: text_r,
                bottom: sw_y + 33,
            };
            DrawTextW(
                self.mem_dc,
                rgb_text.as_ptr(),
                (rgb_text.len().saturating_sub(1)) as i32,
                &raw mut rgb_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SetTextColor(self.mem_dc, rgb_to_colorref((130, 140, 160)));
            let coord_text = wide(&format!("{cursor_x}, {cursor_y}  ·  LMB / ESC"));
            let mut coord_rc = RECT {
                left: HUD_PAD,
                top: sw_y + 41,
                right: text_r,
                bottom: HUD_H - 4,
            };
            DrawTextW(
                self.mem_dc,
                coord_text.as_ptr(),
                (coord_text.len().saturating_sub(1)) as i32,
                &raw mut coord_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            if !old_font.is_null() {
                SelectObject(self.mem_dc, old_font);
            }

            BitBlt(
                target_dc,
                client_x,
                client_y,
                HUD_W,
                HUD_H,
                self.mem_dc,
                0,
                0,
                SRCCOPY,
            );
        }
    }
}

impl Drop for LoupeSurface {
    fn drop(&mut self) {
        // SAFETY: restores the original bitmap and deletes all owned GDI handles.
        unsafe {
            SelectObject(self.mem_dc, self.old_obj);
            DeleteObject(self.bitmap.cast());
            DeleteDC(self.mem_dc);
            if !self.font_hex.is_null() {
                DeleteObject(self.font_hex.cast());
            }
            if !self.font_sub.is_null() {
                DeleteObject(self.font_sub.cast());
            }
        }
    }
}

/// Samples a single pixel under the current cursor via a 1×1 32-bit BGRA
/// `BitBlt(..., SRCCOPY | CAPTUREBLT)` capture (accurate across DWM-composed,
/// GPU-accelerated, and multi-monitor windows where `GetPixel` fails).
#[must_use]
pub(crate) fn sample_pixel_under_cursor_bitblt() -> Option<Rgb> {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: writes into the stack-owned `POINT`.
    if unsafe { GetCursorPos(&raw mut point) } == 0 {
        return None;
    }
    let surface = DesktopSurface::capture_rect(point.x, point.y, 1, 1)?;
    surface.pixel_at(point.x, point.y)
}

/// Starts the full-screen interactive crosshair + magnifying loupe color picker
/// on a dedicated worker thread so the dock UI thread is never blocked.
///
/// Returns `false` if a picker session is already active or the worker thread
/// could not be spawned.
pub fn start_interactive_pick(shared: SharedPickedColors) -> bool {
    let Some(guard) = PickSessionGuard::try_acquire() else {
        return false;
    };
    let spawned = std::thread::Builder::new()
        .name("otb-eyedropper".to_owned())
        .spawn(move || {
            let _guard = guard;
            // Give the flyout or island a moment to finish dismissing so the
            // captured screen reflects the user's underlying desktop cleanly.
            std::thread::sleep(std::time::Duration::from_millis(PICK_SAMPLE_DELAY_MS));
            let picked = match run_interactive_pick_overlay() {
                OverlayOutcome::Picked(rgb) => Some(rgb),
                OverlayOutcome::Cancelled => None,
                OverlayOutcome::Unavailable => sample_pixel_under_cursor_bitblt(),
            };
            if let Some(rgb) = picked {
                record_picked_color(&shared, rgb);
                let _: bool = copy_text_to_clipboard(&color_math::format_color_hex(rgb));
            }
        });
    spawned.is_ok()
}

enum OverlayOutcome {
    Picked(Rgb),
    Cancelled,
    Unavailable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverlayPhase {
    Initializing,
    Armed,
    Finished,
}

struct OverlayState {
    surface: DesktopSurface,
    loupe: LoupeSurface,
    cross_cursor: HCURSOR,
    cursor_x: i32,
    cursor_y: i32,
    last_hud_client: Option<RECT>,
    picked: Option<Rgb>,
    phase: OverlayPhase,
    was_activated: bool,
    capture_held: bool,
}

impl OverlayState {
    fn hud_client_rect(&self) -> RECT {
        let monitor = monitor_rect_for_point(
            self.cursor_x,
            self.cursor_y,
            (
                self.surface.origin_x,
                self.surface.origin_y,
                self.surface.origin_x + self.surface.width,
                self.surface.origin_y + self.surface.height,
            ),
        );
        let (hx, hy) = place_loupe_hud((self.cursor_x, self.cursor_y), (HUD_W, HUD_H), monitor);
        let cx = hx - self.surface.origin_x;
        let cy = hy - self.surface.origin_y;
        RECT {
            left: cx,
            top: cy,
            right: cx + HUD_W,
            bottom: cy + HUD_H,
        }
    }

    fn finish(&mut self, hwnd: HWND, picked: Option<Rgb>) {
        if self.phase == OverlayPhase::Finished {
            return;
        }
        self.phase = OverlayPhase::Finished;
        self.picked = picked;
        if self.capture_held {
            self.capture_held = false;
            // SAFETY: releases our own thread's mouse capture before destroying `hwnd`.
            unsafe {
                ReleaseCapture();
            }
        }
        // SAFETY: destroys our own overlay window on its owning thread.
        unsafe {
            DestroyWindow(hwnd);
        }
    }

    fn move_cursor_to(&mut self, hwnd: HWND, screen_x: i32, screen_y: i32) {
        let clamped_x = screen_x.clamp(
            self.surface.origin_x,
            self.surface.origin_x + self.surface.width - 1,
        );
        let clamped_y = screen_y.clamp(
            self.surface.origin_y,
            self.surface.origin_y + self.surface.height - 1,
        );
        if clamped_x == self.cursor_x && clamped_y == self.cursor_y {
            return;
        }
        let prev = self
            .last_hud_client
            .unwrap_or_else(|| self.hud_client_rect());
        self.cursor_x = clamped_x;
        self.cursor_y = clamped_y;
        let next = self.hud_client_rect();
        self.last_hud_client = Some(next);
        // SAFETY: invalidating only the old and new HUD rectangles avoids
        // repainting the full multi-monitor desktop on every mouse move.
        unsafe {
            InvalidateRect(hwnd, &raw const prev, 0);
            InvalidateRect(hwnd, &raw const next, 0);
        }
    }
}

fn monitor_rect_for_point(x: i32, y: i32, fallback: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    // SAFETY: `MonitorFromPoint` and `GetMonitorInfoW` only read/write stack structs.
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if hmon.is_null() {
            return fallback;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &raw mut info) == 0 {
            return fallback;
        }
        (
            info.rcMonitor.left,
            info.rcMonitor.top,
            info.rcMonitor.right,
            info.rcMonitor.bottom,
        )
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn ensure_overlay_class(hinstance: HINSTANCE, cross_cursor: HCURSOR) -> Option<u16> {
    if let Some(&atom) = OVERLAY_CLASS_ATOM.get() {
        return (atom != 0).then_some(atom);
    }
    let class_name = wide("OpenTaskBarEyedropper");
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(overlay_wnd_proc),
        hInstance: hinstance,
        hCursor: cross_cursor,
        lpszClassName: class_name.as_ptr(),
        // SAFETY: zero-initialized optional fields of `WNDCLASSEXW`.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: registers our process-local eyedropper overlay window class.
    let atom = unsafe { RegisterClassExW(&raw const wc) };
    if atom != 0 {
        let _: Result<(), u16> = OVERLAY_CLASS_ATOM.set(atom);
        Some(atom)
    } else {
        OVERLAY_CLASS_ATOM.get().copied().filter(|a| *a != 0)
    }
}

fn run_interactive_pick_overlay() -> OverlayOutcome {
    let Some(surface) = DesktopSurface::capture_virtual_screen() else {
        return OverlayOutcome::Unavailable;
    };
    let Some(loupe) = LoupeSurface::create(surface.mem_dc) else {
        return OverlayOutcome::Unavailable;
    };
    // SAFETY: queries current executable handle, standard crosshair cursor, and pointer pos.
    let (hinstance, cross_cursor, mut cursor_pt) = unsafe {
        let hinst = GetModuleHandleW(null());
        let cursor = LoadCursorW(null_mut(), IDC_CROSS);
        let mut pt = POINT {
            x: surface.origin_x + surface.width / 2,
            y: surface.origin_y + surface.height / 2,
        };
        GetCursorPos(&raw mut pt);
        (hinst, cursor, pt)
    };
    cursor_pt.x = cursor_pt
        .x
        .clamp(surface.origin_x, surface.origin_x + surface.width - 1);
    cursor_pt.y = cursor_pt
        .y
        .clamp(surface.origin_y, surface.origin_y + surface.height - 1);

    let Some(atom) = ensure_overlay_class(hinstance, cross_cursor) else {
        return OverlayOutcome::Unavailable;
    };

    let origin_x = surface.origin_x;
    let origin_y = surface.origin_y;
    let width = surface.width;
    let height = surface.height;

    let mut state = Box::new(OverlayState {
        surface,
        loupe,
        cross_cursor,
        cursor_x: cursor_pt.x,
        cursor_y: cursor_pt.y,
        last_hud_client: None,
        picked: None,
        phase: OverlayPhase::Initializing,
        was_activated: false,
        capture_held: false,
    });
    state.last_hud_client = Some(state.hud_client_rect());

    // SAFETY: `state` stays pinned at a stable heap address for the entire
    // lifetime of `hwnd` and is cleared from `GWLP_USERDATA` on `WM_NCDESTROY`.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            atom as usize as *const u16,
            null(),
            WS_POPUP,
            origin_x,
            origin_y,
            width,
            height,
            null_mut(),
            null_mut(),
            hinstance,
            std::ptr::from_mut(&mut *state).cast(),
        )
    };
    if hwnd.is_null() {
        return OverlayOutcome::Unavailable;
    }

    // SAFETY: presents our topmost overlay, activates keyboard focus for Esc /
    // arrow keys, captures mouse input, and applies the crosshair cursor.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        SetCapture(hwnd);
        state.capture_held = true;
        SetCursor(cross_cursor);
        state.phase = OverlayPhase::Armed;

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&raw mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }

    match state.picked {
        Some(rgb) => OverlayOutcome::Picked(rgb),
        None => OverlayOutcome::Cancelled,
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        // SAFETY: `lparam` points to `CREATESTRUCTW` during `WM_NCCREATE`.
        let cs = unsafe { &*(lparam as *const CREATESTRUCTW) };
        // SAFETY: stores the `OverlayState` pointer owned by `run_interactive_pick_overlay`;
        // `as _` infers the platform long-ptr type (i32 on x86, isize on x64).
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as _) };
        // SAFETY: delegates non-client creation to Win32 default handler.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // SAFETY: reads the `OverlayState` pointer stored in `WM_NCCREATE`.
    let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState };
    if state_ptr.is_null() {
        // SAFETY: no state attached; defer to default Win32 handler.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `state` lives on the owning thread's stack until after `GetMessageW` exits.
    let state = unsafe { &mut *state_ptr };

    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            // SAFETY: keeps the precision crosshair active everywhere over the overlay.
            unsafe {
                SetCursor(state.cross_cursor);
            }
            1
        }
        WM_MOUSEMOVE => {
            let mut pt = POINT {
                x: state.cursor_x,
                y: state.cursor_y,
            };
            // SAFETY: reads the physical cursor position in virtual-desktop space.
            if unsafe { GetCursorPos(&raw mut pt) } != 0 {
                state.move_cursor_to(hwnd, pt.x, pt.y);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let client_x = i32::from((lparam as u32 & 0xFFFF) as i16);
            let client_y = i32::from(((lparam as u32 >> 16) & 0xFFFF) as i16);
            let screen_x = state.surface.origin_x + client_x;
            let screen_y = state.surface.origin_y + client_y;
            let picked = state
                .surface
                .pixel_at(screen_x, screen_y)
                .or_else(|| state.surface.pixel_at(state.cursor_x, state.cursor_y));
            state.finish(hwnd, picked);
            0
        }
        WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_CANCELMODE => {
            state.finish(hwnd, None);
            0
        }
        WM_KEYDOWN => {
            let vk = (wparam & 0xFFFF) as u16;
            match vk {
                VK_ESCAPE => state.finish(hwnd, None),
                VK_RETURN | VK_SPACE => {
                    let picked = state.surface.pixel_at(state.cursor_x, state.cursor_y);
                    state.finish(hwnd, picked);
                }
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                    let (dx, dy) = match vk {
                        VK_LEFT => (-1, 0),
                        VK_RIGHT => (1, 0),
                        VK_UP => (0, -1),
                        _ => (0, 1),
                    };
                    let nx = (state.cursor_x + dx).clamp(
                        state.surface.origin_x,
                        state.surface.origin_x + state.surface.width - 1,
                    );
                    let ny = (state.cursor_y + dy).clamp(
                        state.surface.origin_y,
                        state.surface.origin_y + state.surface.height - 1,
                    );
                    // SAFETY: nudges cursor by 1 exact pixel inside the virtual screen.
                    unsafe {
                        SetCursorPos(nx, ny);
                    }
                    state.move_cursor_to(hwnd, nx, ny);
                }
                _ => {}
            }
            0
        }
        WM_ACTIVATE => {
            let active = (wparam & 0xFFFF) as u32;
            if active == WA_INACTIVE {
                if state.phase == OverlayPhase::Armed && state.was_activated {
                    state.finish(hwnd, None);
                }
            } else {
                state.was_activated = true;
            }
            0
        }
        WM_CAPTURECHANGED => {
            if state.phase == OverlayPhase::Armed && state.capture_held && lparam != hwnd as LPARAM
            {
                state.capture_held = false;
                state.finish(hwnd, None);
            }
            0
        }
        WM_PAINT => {
            // SAFETY: standard `BeginPaint` / `BitBlt` / `EndPaint` sequence
            // painting only `ps.rcPaint` from the frozen capture + loupe card.
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &raw mut ps);
                if !hdc.is_null() {
                    let dirty = ps.rcPaint;
                    let dw = (dirty.right - dirty.left).max(0);
                    let dh = (dirty.bottom - dirty.top).max(0);
                    if dw > 0 && dh > 0 {
                        BitBlt(
                            hdc,
                            dirty.left,
                            dirty.top,
                            dw,
                            dh,
                            state.surface.mem_dc,
                            dirty.left,
                            dirty.top,
                            SRCCOPY,
                        );
                    }
                    let hud_rc = state.hud_client_rect();
                    state.last_hud_client = Some(hud_rc);
                    if rects_intersect(dirty, hud_rc) {
                        state.loupe.paint_card(
                            hdc,
                            &state.surface,
                            state.cursor_x,
                            state.cursor_y,
                            hud_rc.left,
                            hud_rc.top,
                        );
                    }
                }
                EndPaint(hwnd, &raw const ps);
            }
            0
        }
        WM_DESTROY => {
            // SAFETY: ends the eyedropper worker thread's `GetMessageW` loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_NCDESTROY => {
            // SAFETY: detaches `OverlayState` pointer before the window dies.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        _ => {
            // SAFETY: delegates unhandled messages to Win32 default window proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
