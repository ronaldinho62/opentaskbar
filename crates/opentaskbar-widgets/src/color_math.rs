//! Pure color math and persistence for the Eyedropper Color Picker widget.
//!
//! Everything here is 100% local: HEX/RGB/HSL formatting, `COLORREF` conversion
//! for the Win32 screen pixel sampler, the harmonious three-stop
//! [`AmbientPalette`] derived from the last picked color (driving the
//! `SurfaceAtmosphere::ColorSwatch` flyout wash), and the last eight picked
//! colors persisted as JSON under `%LOCALAPPDATA%\OpenTaskbar\picked_colors.json`.
//! No network I/O ever happens from this module.

use std::collections::VecDeque;
use std::path::Path;

use crate::Rgb;
use crate::media_ambient::AmbientPalette;

/// `ColorPickerWidget.RecentCount` — remembered picks shown in the flyout.
pub const PICKED_COLORS_MAX: usize = 8;

const LUMA_DARK_CEILING: f32 = 0.62;
const LUMA_LIGHT_FLOOR: f32 = 0.30;

/// `#RRGGBB` (uppercase) for a picked color.
#[must_use]
pub fn format_color_hex(rgb: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

/// `rgb(r, g, b)` CSS notation for a picked color.
#[must_use]
pub fn format_color_rgb(rgb: Rgb) -> String {
    format!("rgb({}, {}, {})", rgb.0, rgb.1, rgb.2)
}

/// `hsl(h, s%, l%)` CSS notation for a picked color.
#[must_use]
pub fn format_color_hsl(rgb: Rgb) -> String {
    let (h, s, l) = rgb_to_hsl(rgb);
    format!("hsl({h}, {s}%, {l}%)")
}

/// Converts an sRGB triple to `(hue degrees 0..360, saturation %, lightness %)`.
#[must_use]
pub fn rgb_to_hsl(rgb: Rgb) -> (u16, u8, u8) {
    let (r, g, b) = (
        f32::from(rgb.0) / 255.0,
        f32::from(rgb.1) / 255.0,
        f32::from(rgb.2) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return (0, 0, (l * 100.0).round() as u8);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = match () {
        () if (max - r).abs() < f32::EPSILON => (g - b) / d + (if g < b { 6.0 } else { 0.0 }),
        () if (max - g).abs() < f32::EPSILON => (b - r) / d + 2.0,
        () => (r - g) / d + 4.0,
    } * 60.0;
    (
        (h.round() as u16) % 360,
        (s * 100.0).round().min(100.0) as u8,
        (l * 100.0).round().min(100.0) as u8,
    )
}

/// Converts `(hue degrees, saturation %, lightness %)` back to an sRGB triple.
#[must_use]
pub fn hsl_to_rgb(h: u16, s: u8, l: u8) -> Rgb {
    let s = (f32::from(s) / 100.0).clamp(0.0, 1.0);
    let l = (f32::from(l) / 100.0).clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = f32::from(h % 360) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to_u8 = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    (to_u8(r1), to_u8(g1), to_u8(b1))
}

/// Converts a Win32 `COLORREF` (`0x00BBGGRR`) to an sRGB triple.
#[must_use]
pub fn colorref_to_rgb(colorref: u32) -> Rgb {
    (
        (colorref & 0xFF) as u8,
        ((colorref >> 8) & 0xFF) as u8,
        ((colorref >> 16) & 0xFF) as u8,
    )
}

fn lerp_f(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    (
        lerp_f(f32::from(a.0), f32::from(b.0), t).round() as u8,
        lerp_f(f32::from(a.1), f32::from(b.1), t).round() as u8,
        lerp_f(f32::from(a.2), f32::from(b.2), t).round() as u8,
    )
}

fn scale_luminance(rgb: Rgb, floor: f32, ceiling: f32) -> Rgb {
    let luma = crate::media_ambient::relative_luminance(rgb);
    if luma < floor {
        // Lighten toward the floor by blending with white, five percent at a time.
        let mut mixed = rgb;
        let mut t = 0.0;
        while t <= 1.0 {
            mixed = mix_rgb(rgb, (255, 255, 255), t);
            if crate::media_ambient::relative_luminance(mixed) >= floor {
                break;
            }
            t += 0.05;
        }
        mixed
    } else if luma > ceiling {
        // Darken toward the ceiling by blending with black, five percent at a time.
        let mut mixed = rgb;
        let mut t = 0.0;
        while t <= 1.0 {
            mixed = mix_rgb(rgb, (0, 0, 0), t);
            if crate::media_ambient::relative_luminance(mixed) <= ceiling {
                break;
            }
            t += 0.05;
        }
        mixed
    } else {
        rgb
    }
}

/// Harmonious three-stop palette derived from the last picked color:
/// a shaded dark companion, the pure swatch hue and a luminous highlight,
/// adapted per theme family so both dark and light flyouts keep AA ink
/// contrast while the wash visibly morphs to the exact picked color.
#[must_use]
pub fn swatch_ambient_palette(rgb: Rgb, dark: bool) -> AmbientPalette {
    let (h, s, l) = rgb_to_hsl(rgb);
    // Saturated near-black companions stay readable behind white ink.
    let companion = hsl_to_rgb(h, s.min(72), 14);
    // The pure swatch stays the exact picked color when it is mid-toned;
    // extreme picks are nudged just enough to remain a wash, not a solid.
    let swatch = if l < 10 {
        hsl_to_rgb(h, s, 22)
    } else if l > 88 {
        hsl_to_rgb(h, s.min(90), 84)
    } else {
        rgb
    };
    let highlight = hsl_to_rgb(h, s.clamp(28, 85), lerp_f(f32::from(l), 66.0, 0.6) as u8);

    let (colors, accent) = if dark {
        // Dark wash: keep every stop under the luminance ceiling the header
        // text (white ink) needs, then tint the accent toward the highlight.
        let stops = [
            companion,
            scale_luminance(swatch, 0.0, LUMA_DARK_CEILING),
            scale_luminance(highlight, 0.0, LUMA_DARK_CEILING + 0.1),
        ];
        (
            stops,
            scale_luminance(highlight, 0.0, LUMA_DARK_CEILING + 0.1),
        )
    } else {
        // Light wash: raise the stops above the floor the dark ink needs.
        let stops = [
            scale_luminance(companion, LUMA_LIGHT_FLOOR - 0.08, 1.0),
            scale_luminance(swatch, LUMA_LIGHT_FLOOR, 1.0),
            scale_luminance(highlight, LUMA_LIGHT_FLOOR + 0.06, 1.0),
        ];
        // The accent tints rims/markers over a light surface: darken it for AA contrast.
        let accent_l = l.clamp(24, 46);
        (stops, hsl_to_rgb(h, s.max(45), accent_l))
    };
    AmbientPalette {
        colors,
        accent,
        is_monochrome: s == 0,
    }
}

/// Path of the picked-colors journal (`picked_colors.json`).
#[must_use]
pub fn picked_colors_path() -> std::path::PathBuf {
    opentaskbar_core::paths::shared_app_data_dir().join("picked_colors.json")
}

/// Normalizes a recent-pick list: expects newest-first input, de-duplicates and
/// caps it at [`PICKED_COLORS_MAX`].
#[must_use]
pub fn normalize_picked_colors(colors: &[Rgb]) -> VecDeque<Rgb> {
    let mut out: VecDeque<Rgb> = VecDeque::with_capacity(PICKED_COLORS_MAX);
    for color in colors {
        if !out.contains(color) {
            out.push_back(*color);
        }
        if out.len() == PICKED_COLORS_MAX {
            break;
        }
    }
    out
}

/// Loads the persisted picks from `path`, newest first. Missing or corrupt
/// files yield an empty list (the journal is best-effort by design).
#[must_use]
pub fn load_picked_colors_from(path: &Path) -> VecDeque<Rgb> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return VecDeque::new();
    };
    let Ok(value) = serde_json::from_str::<Vec<String>>(&text) else {
        return VecDeque::new();
    };
    let colors: Vec<Rgb> = value
        .iter()
        .filter_map(|hex| parse_color_hex(hex))
        .collect();
    normalize_picked_colors(&colors)
}

/// Best-effort persistence of the recent-pick list to `path`.
pub fn save_picked_colors_to(path: &Path, colors: &VecDeque<Rgb>) {
    let hexes: Vec<String> = colors.iter().map(|c| format_color_hex(*c)).collect();
    if let Ok(json) = serde_json::to_string_pretty(&hexes) {
        let _ = std::fs::write(path, json);
    }
}

/// Loads the recent picks from their default location.
#[must_use]
pub fn load_picked_colors() -> VecDeque<Rgb> {
    load_picked_colors_from(&picked_colors_path())
}

/// Persists the recent picks to their default location.
pub fn save_picked_colors(colors: &VecDeque<Rgb>) {
    save_picked_colors_to(&picked_colors_path(), colors);
}

/// Parses `#RRGGBB` (case-insensitive, `#` optional).
#[must_use]
pub fn parse_color_hex(text: &str) -> Option<Rgb> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    Some((byte(0..2)?, byte(2..4)?, byte(4..6)?))
}

#[cfg(test)]
#[path = "../tests/unit/color_math_tests.rs"]
mod tests;
