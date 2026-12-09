//! Eyedropper Color Picker widget: interactive full-screen crosshair + zoomed
//! magnifying loupe, exact `BitBlt(..., SRCCOPY | CAPTUREBLT)` pixel sampling,
//! clipboard copy, and a `SurfaceAtmosphere::ColorSwatch` flyout that morphs to
//! the picked color.
//!
//! 100% local: screen capture uses a 32-bit BGRA `DIBSECTION` with `BitBlt`
//! (`SRCCOPY | CAPTUREBLT`), the clipboard write uses `OpenClipboard` +
//! `SetClipboardData` (`CF_UNICODETEXT`), and the last eight picks are journaled
//! to `%LOCALAPPDATA%\OpenTaskbar\picked_colors.json`. No network I/O ever happens.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use opentaskbar_core::i18n as loc;

use crate::design::Rgb;
use crate::dock::dynamic_island::SurfaceAtmosphere;
use crate::ui::flyout::FlyoutButton;
use crate::ui::flyout::{FlyoutBlock, FlyoutSpec};
use crate::widgets::color_math::{self, PICKED_COLORS_MAX};

mod overlay;
pub use overlay::start_interactive_pick;

/// Segoe Fluent Icons eyedropper glyph shown on the chip and flyout rows.
pub const EYEDROPPER_GLYPH: u16 = 0xEF3C;

/// Delay between dismissing the flyout and sampling the pixel underneath the
/// cursor, so the flyout itself is never the sampled surface.
pub const PICK_SAMPLE_DELAY_MS: u64 = 120;

/// Clipboard format id for `CF_UNICODETEXT` (`windows-sys` exposes it under the
/// `Win32_System_Ole` feature; the value is ABI-stable).
const CF_UNICODETEXT: u16 = 13;

/// Shared, lazily loaded recent-pick state (newest first).
pub type SharedPickedColors = Arc<Mutex<VecDeque<Rgb>>>;

/// Shared recent-pick state, starting from `initial`.
pub fn picked_colors_shared_from(initial: VecDeque<Rgb>) -> SharedPickedColors {
    Arc::new(Mutex::new(initial))
}

/// Loads the persisted picks on first use (missing files yield an empty list).
pub fn picked_colors_shared() -> SharedPickedColors {
    picked_colors_shared_from(color_math::load_picked_colors())
}

/// Records a fresh pick: newest first, de-duplicated, capped at
/// [`PICKED_COLORS_MAX`], then journaled back to disk.
pub fn record_picked_color(shared: &SharedPickedColors, rgb: Rgb) {
    if let Ok(mut colors) = shared.lock() {
        colors.retain(|kept| *kept != rgb);
        colors.push_front(rgb);
        while colors.len() > PICKED_COLORS_MAX {
            colors.pop_back();
        }
        color_math::save_picked_colors(&colors);
    }
}

/// The active swatch: the newest pick, or `None` before the first pick.
#[must_use]
pub fn active_color(colors: &VecDeque<Rgb>) -> Option<Rgb> {
    colors.front().copied()
}

/// Samples the screen pixel under the cursor via a 1×1 32-bit BGRA `DIBSECTION`
/// and `BitBlt(..., SRCCOPY | CAPTUREBLT)` so hardware-accelerated DWM surfaces
/// and secondary monitors report exact colors.
#[must_use]
pub fn sample_pixel_under_cursor() -> Option<Rgb> {
    overlay::sample_pixel_under_cursor_bitblt()
}

/// Copies `text` to the Windows clipboard as `CF_UNICODETEXT`. Synchronous and
/// best-effort: a locked clipboard returns `false` instead of blocking the UI thread.
pub fn copy_text_to_clipboard(text: &str) -> bool {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let bytes = wide.len() * size_of::<u16>();
    // SAFETY: the sequence owns the clipboard between Open and Close, and the
    // global handle's ownership transfers to the system on a successful set.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let result = (|| -> bool {
            if EmptyClipboard() == 0 {
                return false;
            }
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if handle.is_null() {
                return false;
            }
            let dst = GlobalLock(handle);
            if dst.is_null() {
                GlobalFree(handle);
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst.cast::<u16>(), wide.len());
            // GlobalUnlock returns 0 on the final unlock; that is the success path.
            let _ = GlobalUnlock(handle);
            if SetClipboardData(u32::from(CF_UNICODETEXT), handle).is_null() {
                GlobalFree(handle);
                return false;
            }
            true
        })();
        CloseClipboard();
        result
    }
}

/// Eyedropper Color Picker flyout: exact-color atmosphere, HEX hero with the
/// rgb/hsl subtitle, copy buttons and the recent swatch rows.
#[must_use]
pub fn build_colorpicker_flyout(colors: &VecDeque<Rgb>, is_dark: bool) -> FlyoutSpec {
    let active = active_color(colors);
    let atmosphere = active.map(|rgb| SurfaceAtmosphere::ColorSwatch { rgb });
    let mut blocks = Vec::new();
    match active {
        Some(rgb) => {
            blocks.push(FlyoutBlock::HeroHeader {
                glyph: EYEDROPPER_GLYPH,
                glyph_color: swatch_chip_color(rgb, is_dark),
                title: color_math::format_color_hex(rgb),
                subtitle: Some(format!(
                    "{} · {}",
                    color_math::format_color_rgb(rgb),
                    color_math::format_color_hsl(rgb)
                )),
                right_value: Some(loc::t("WidgetColorPicker")),
            });
        }
        None => {
            blocks.push(FlyoutBlock::HeroHeader {
                glyph: EYEDROPPER_GLYPH,
                glyph_color: if is_dark {
                    (0x94, 0xa3, 0xb8)
                } else {
                    (0x64, 0x74, 0x8b)
                },
                title: loc::t("WidgetColorPicker"),
                subtitle: Some(loc::t("EyedropperNoColors")),
                right_value: None,
            });
        }
    }
    blocks.push(FlyoutBlock::ButtonBar(vec![
        FlyoutButton::new(1, loc::t("EyedropperPick"), true),
        FlyoutButton::new(2, loc::t("EyedropperCopyHex"), false).with_glyph(0xE8C8),
        FlyoutButton::new(3, loc::t("EyedropperCopyRgb"), false).with_glyph(0xE8C8),
    ]));
    if colors.len() > 1 {
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("EyedropperRecent"),
            value: String::new(),
        });
        for (idx, rgb) in colors.iter().skip(1).enumerate() {
            blocks.push(FlyoutBlock::GlyphActionRow {
                id: 100 + idx as u32,
                glyph: EYEDROPPER_GLYPH,
                glyph_color: swatch_chip_color(*rgb, is_dark),
                title: color_math::format_color_hex(*rgb),
                subtitle: Some(color_math::format_color_rgb(*rgb)),
                badge: Some(color_math::format_color_hsl(*rgb)),
            });
        }
    }
    blocks.push(FlyoutBlock::Note(loc::t("EyedropperPickHint")));
    FlyoutSpec {
        atmosphere,
        title: String::new(),
        subtitle: None,
        width_dips: 312.0,
        blocks,
    }
}

/// Chip / glyph color for a swatch: the exact picked color on dark chrome, and
/// a contrast-preserving darkened tone on light chrome.
#[must_use]
pub fn swatch_chip_color(rgb: Rgb, is_dark: bool) -> Rgb {
    let (h, s, _) = color_math::rgb_to_hsl(rgb);
    if is_dark {
        rgb
    } else {
        color_math::hsl_to_rgb(h, s.max(55), 38)
    }
}

/// Dock chip lines for the current picks: `#HEX` and `rgb(...)` (or dashes).
#[must_use]
pub fn colorpicker_chip_lines(colors: &VecDeque<Rgb>) -> (String, String) {
    match active_color(colors) {
        Some(rgb) => (
            color_math::format_color_hex(rgb),
            color_math::format_color_rgb(rgb),
        ),
        None => ("—".to_owned(), loc::t("EyedropperNoColors").clone()),
    }
}

#[cfg(test)]
mod tests;
