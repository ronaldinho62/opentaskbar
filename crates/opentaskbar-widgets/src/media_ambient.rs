//! Adaptive Ambient Background palette extraction, caching, contrast helpers and motion policy
//! for the Media widget.
//!
//! Pure, deterministic and allocation-light: color extraction runs only when `artwork_revision`
//! changes, never per frame or per poll tick, and preserves monochrome artwork without inventing
//! artificial hues.

use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

use opentaskbar_core::settings::DockSettings;

use crate::Rgb;

/// Maximum number of extracted ambient palettes retained in memory via LRU eviction.
pub const AMBIENT_PALETTE_CACHE_MAX_ENTRIES: usize = 16;

/// Base organic mesh-gradient cycle period at `1.0x` animation speed (14 seconds).
/// At the default `3.0x` speed, one full cycle takes `14.0 / 3.0 ≈ 4.67` seconds.
pub const AMBIENT_BASE_CYCLE_SECS: f32 = 14.0;
/// Smooth crossfade duration when switching between album covers or tracks (600 ms).
pub const AMBIENT_CROSSFADE_SECS: f32 = 0.6;
/// Pre-rendered radial blob surface edge length in pixels (3 surfaces ≈ 108 KiB total VRAM).
pub const AMBIENT_BLOB_EDGE_PX: u32 = 96;
/// Translucent contrast scrim opacity over the adaptive ambient gradient in dark / light themes,
/// sized so primary foreground text stays WCAG AA (>= 4.5:1) even at 100% color intensity.
pub const AMBIENT_DARK_SCRIM_ALPHA: f32 = 0.56;
pub const AMBIENT_LIGHT_SCRIM_ALPHA: f32 = 0.62;

/// Extracted 3-layer ambient gradient palette plus an accessible accent derived from album art.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientPalette {
    pub colors: [Rgb; 3],
    pub accent: Rgb,
    pub is_monochrome: bool,
}

/// Resolved ambient rendering mode for a Media widget surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AmbientRenderMode {
    /// Disabled, intensity == 0%, hidden/suspended, or no valid artwork palette.
    Disabled,
    /// Static multi-layer gradient (animated toggle off, reduced motion, or paused while idle).
    Static { opacity: f32 },
    /// Compositor-driven sinusoidal mesh gradient animation.
    Animated { opacity: f32, cycle_secs: f32 },
}

impl AmbientRenderMode {
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Disabled)
    }

    pub const fn is_animated(self) -> bool {
        matches!(self, Self::Animated { .. })
    }

    pub const fn opacity(self) -> f32 {
        match self {
            Self::Disabled => 0.0,
            Self::Static { opacity } | Self::Animated { opacity, .. } => opacity,
        }
    }
}

/// Explicit runtime inputs for [`resolve_ambient_mode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct AmbientModeInput {
    pub has_palette: bool,
    pub playing: bool,
    pub os_animations: bool,
    pub visible: bool,
}

/// Resolves whether the ambient background should be disabled, static, or animated.
///
/// Media playback speed is deliberately excluded: `animation_speed` is strictly user-controlled.
pub fn resolve_ambient_mode(settings: &DockSettings, input: AmbientModeInput) -> AmbientRenderMode {
    if !input.visible || !input.has_palette || !settings.media_adaptive_background_enabled() {
        return AmbientRenderMode::Disabled;
    }
    let intensity = settings.media_color_intensity();
    if intensity == 0 {
        return AmbientRenderMode::Disabled;
    }
    let opacity = (intensity as f32 / 100.0).clamp(0.0, 1.0);
    let allow_motion = settings.media_animated_gradient_enabled()
        && settings.animations_enabled
        && !settings.focus_mode
        && input.os_animations
        && (input.playing || !settings.media_pause_animation_when_idle());
    if !allow_motion {
        return AmbientRenderMode::Static { opacity };
    }
    let speed = settings.media_animation_speed() as f32;
    let cycle_secs = (AMBIENT_BASE_CYCLE_SECS / speed.max(0.25)).clamp(1.0, 120.0);
    AmbientRenderMode::Animated {
        opacity,
        cycle_secs,
    }
}

/// Fast 128-bit fingerprint over the exact deterministic sampling grid read by
/// [`extract_ambient_palette`]. Returns `None` for invalid/undersized buffers.
fn ambient_pixel_fingerprint(width: u32, height: u32, bgra: &[u8]) -> Option<(u64, u64)> {
    if width == 0 || height == 0 {
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if bgra.len() < expected {
        return None;
    }
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325 ^ (u64::from(width) << 32) ^ u64::from(height);
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4 ^ (u64::from(height) << 32) ^ u64::from(width);
    let step_x = (width as usize / 32).max(1);
    let step_y = (height as usize / 32).max(1);
    let mut y = 0usize;
    while y < height as usize {
        let mut x = 0usize;
        while x < width as usize {
            let idx = (y * width as usize + x) * 4;
            let px = u32::from_le_bytes([bgra[idx], bgra[idx + 1], bgra[idx + 2], bgra[idx + 3]]);
            h1 ^= u64::from(px);
            h1 = h1.wrapping_mul(0x0100_0000_01b3);
            h2 = h2.rotate_left(13) ^ u64::from(px);
            h2 = h2.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            x += step_x;
        }
        y += step_y;
    }
    Some((h1, h2))
}

/// Revision-keyed ambient palette cache backed by a strictly bounded LRU
/// ([`AMBIENT_PALETTE_CACHE_MAX_ENTRIES`]) keyed by sampled-pixel fingerprint, ensuring album
/// covers are extracted at most once per distinct artwork even across track skips and player
/// switches while keeping RAM flat over long listening sessions.
#[derive(Clone, Debug, Default)]
pub struct AmbientPaletteCache {
    revision: u64,
    initialized: bool,
    palette: Option<AmbientPalette>,
    lru: VecDeque<((u64, u64), Option<AmbientPalette>)>,
    extraction_count: u64,
    cache_hit_count: u64,
}

impl AmbientPaletteCache {
    pub fn resolve(
        &mut self,
        artwork_revision: u64,
        cover_pixels: Option<&(u32, u32, Vec<u8>)>,
    ) -> Option<AmbientPalette> {
        if self.initialized && self.revision == artwork_revision {
            return self.palette;
        }
        self.revision = artwork_revision;
        self.initialized = true;
        let Some((w, h, pixels)) = cover_pixels else {
            self.extraction_count = self.extraction_count.saturating_add(1);
            self.palette = None;
            return None;
        };
        if let Some(fp) = ambient_pixel_fingerprint(*w, *h, pixels) {
            if let Some(pos) = self.lru.iter().position(|(key, _)| *key == fp) {
                if pos > 0
                    && let Some(entry) = self.lru.remove(pos)
                {
                    self.lru.push_front(entry);
                }
                self.cache_hit_count = self.cache_hit_count.saturating_add(1);
                self.palette = self.lru.front().and_then(|(_, pal)| *pal);
                return self.palette;
            }
            self.extraction_count = self.extraction_count.saturating_add(1);
            let extracted = extract_ambient_palette(*w, *h, pixels);
            if self.lru.len() >= AMBIENT_PALETTE_CACHE_MAX_ENTRIES {
                self.lru.pop_back();
            }
            self.lru.push_front((fp, extracted));
            self.palette = extracted;
            return self.palette;
        }
        self.extraction_count = self.extraction_count.saturating_add(1);
        self.palette = None;
        None
    }

    pub fn clear(&mut self) {
        self.revision = 0;
        self.initialized = false;
        self.palette = None;
        self.lru.clear();
        self.lru.shrink_to_fit();
    }

    pub const fn extraction_count(&self) -> u64 {
        self.extraction_count
    }

    pub const fn cache_hit_count(&self) -> u64 {
        self.cache_hit_count
    }

    pub fn cached_palette_len(&self) -> usize {
        self.lru.len()
    }
}

#[derive(Clone, Copy, Default)]
struct ColorBucket {
    r_sum: u64,
    g_sum: u64,
    b_sum: u64,
    count: u64,
}

/// Extracts 3 harmonious dominant colors + an accent from premultiplied BGRA32 album art.
///
/// - Skips transparent pixels (`alpha < 128`).
/// - Prevents dominant pure-black / pure-white borders from drowning out colorful artwork.
/// - Preserves monochrome / low-saturation covers as neutral tonal gradients without inventing
///   artificial hues.
/// - Deterministic, fixed-memory (`125` stack buckets, zero heap allocations).
pub fn extract_ambient_palette(width: u32, height: u32, bgra: &[u8]) -> Option<AmbientPalette> {
    if width == 0 || height == 0 {
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if bgra.len() < expected {
        return None;
    }

    const BINS: usize = 5;
    let mut buckets = [ColorBucket::default(); BINS * BINS * BINS];
    let mut opaque_count = 0u64;
    let mut r_total = 0u64;
    let mut g_total = 0u64;
    let mut b_total = 0u64;
    let mut colorful_count = 0u64;
    let mut min_luma = 255u8;
    let mut max_luma = 0u8;

    // Sample at most ~1024 pixels on a deterministic grid for O(1) bounded work.
    let step_x = (width as usize / 32).max(1);
    let step_y = (height as usize / 32).max(1);

    let mut y = 0usize;
    while y < height as usize {
        let mut x = 0usize;
        while x < width as usize {
            let idx = (y * width as usize + x) * 4;
            let a = bgra[idx + 3];
            if a >= 128 {
                let a_u32 = u32::from(a);
                let b = ((u32::from(bgra[idx]) * 255 + a_u32 / 2) / a_u32).min(255) as u8;
                let g = ((u32::from(bgra[idx + 1]) * 255 + a_u32 / 2) / a_u32).min(255) as u8;
                let r = ((u32::from(bgra[idx + 2]) * 255 + a_u32 / 2) / a_u32).min(255) as u8;

                opaque_count += 1;
                r_total += u64::from(r);
                g_total += u64::from(g);
                b_total += u64::from(b);

                let luma =
                    ((u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000) as u8;
                min_luma = min_luma.min(luma);
                max_luma = max_luma.max(luma);

                let (_, sat, lum) = rgb_to_hsl((r, g, b));
                if sat >= 0.14 && (0.07..=0.93).contains(&lum) {
                    colorful_count += 1;
                }

                let br = ((usize::from(r) * BINS) / 256).min(BINS - 1);
                let bg = ((usize::from(g) * BINS) / 256).min(BINS - 1);
                let bb = ((usize::from(b) * BINS) / 256).min(BINS - 1);
                let bucket = &mut buckets[br * BINS * BINS + bg * BINS + bb];
                bucket.r_sum += u64::from(r);
                bucket.g_sum += u64::from(g);
                bucket.b_sum += u64::from(b);
                bucket.count += 1;
            }
            x += step_x;
        }
        y += step_y;
    }

    if opaque_count == 0 {
        return None;
    }

    let avg_rgb = (
        (r_total / opaque_count) as u8,
        (g_total / opaque_count) as u8,
        (b_total / opaque_count) as u8,
    );

    // Truly monochrome / low-saturation cover: stay strictly neutral, never invent unrelated hues.
    let colorful_ratio = colorful_count as f32 / opaque_count as f32;
    if colorful_count == 0 || colorful_ratio < 0.03 {
        let base_luma =
            ((u32::from(avg_rgb.0) * 299 + u32::from(avg_rgb.1) * 587 + u32::from(avg_rgb.2) * 114)
                / 1000) as u8;
        let mid = base_luma.clamp(46, 196);
        let dark = min_luma.max(30).min(mid.saturating_sub(18).max(28));
        let light = max_luma.min(218).max(mid.saturating_add(22).min(218));
        let c0 = (mid, mid, mid);
        let c1 = (dark, dark, dark);
        let c2 = (light, light, light);
        let accent_v = if mid < 128 { 196 } else { 96 };
        return Some(AmbientPalette {
            colors: [c0, c1, c2],
            accent: (accent_v, accent_v, accent_v),
            is_monochrome: true,
        });
    }

    // Score each non-empty bucket, favoring meaningful population + healthy saturation while
    // suppressing pure black/white margins when colorful regions exist.
    let mut candidates: [(Rgb, f32); BINS * BINS * BINS] = [((0, 0, 0), 0.0); BINS * BINS * BINS];
    let mut cand_len = 0usize;
    for bucket in &buckets {
        if bucket.count == 0 {
            continue;
        }
        let rgb = (
            (bucket.r_sum / bucket.count) as u8,
            (bucket.g_sum / bucket.count) as u8,
            (bucket.b_sum / bucket.count) as u8,
        );
        let (_, sat, lum) = rgb_to_hsl(rgb);
        let is_extreme_bw = !(0.07..=0.93).contains(&lum) || sat < 0.08;
        let pop = (bucket.count as f32 / opaque_count as f32).powf(0.65);
        let sat_weight = if is_extreme_bw {
            0.08
        } else {
            0.35 + 1.55 * sat
        };
        let lum_weight = 1.0 - ((lum - 0.48).abs() * 1.15).min(0.82);
        let score = pop * sat_weight * lum_weight;
        candidates[cand_len] = (rgb, score);
        cand_len += 1;
    }

    candidates[..cand_len].sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut chosen = [(0u8, 0u8, 0u8); 3];
    let mut chosen_len = 0usize;
    for &(rgb, _) in &candidates[..cand_len] {
        let (_, sat, lum) = rgb_to_hsl(rgb);
        if chosen_len == 0 && (sat < 0.08 || !(0.06..=0.94).contains(&lum)) {
            continue;
        }
        let distinct = chosen[..chosen_len]
            .iter()
            .all(|&prev| rgb_distance_sq(prev, rgb) >= 42 * 42);
        if distinct {
            chosen[chosen_len] = normalize_ambient_color(rgb);
            chosen_len += 1;
            if chosen_len == 3 {
                break;
            }
        }
    }

    // Fallback if all distinct candidates were filtered out.
    if chosen_len == 0 {
        let best = candidates.first().map_or(avg_rgb, |&(rgb, _)| rgb);
        chosen[0] = normalize_ambient_color(best);
        chosen_len = 1;
    }

    // Complete single-color or dual-color covers with tonal variations of the dominant hue
    // rather than inventing unrelated colors.
    if chosen_len == 1 {
        let base = chosen[0];
        chosen[1] = shift_tone(base, -0.14, 0.06);
        chosen[2] = shift_tone(base, 0.12, -0.05);
    } else if chosen_len == 2 {
        chosen[2] = blend_rgb(chosen[0], chosen[1], 0.5);
        chosen[2] = shift_tone(chosen[2], 0.08, 0.04);
    }

    let accent = tune_accent_color(chosen[0]);
    Some(AmbientPalette {
        colors: chosen,
        accent,
        is_monochrome: false,
    })
}

/// Deterministic 32x32 premultiplied BGRA32 sample album cover used by Settings preview when no
/// live media artwork is active. Its palette is extracted through the exact same
/// [`extract_ambient_palette`] pipeline used by live SMTC covers.
pub fn sample_preview_artwork() -> Arc<(u32, u32, Vec<u8>)> {
    static SAMPLE: OnceLock<Arc<(u32, u32, Vec<u8>)>> = OnceLock::new();
    Arc::clone(SAMPLE.get_or_init(|| {
        const EDGE: u32 = 32;
        let mut bgra = Vec::with_capacity((EDGE * EDGE * 4) as usize);
        for y in 0..EDGE {
            let fy = y as f32 / (EDGE - 1) as f32;
            for x in 0..EDGE {
                let fx = x as f32 / (EDGE - 1) as f32;
                // Smooth multi-tone sunset/indigo album art: deep indigo, warm coral, soft amber.
                let r = (36.0 + 188.0 * fx * (1.0 - 0.35 * fy) + 28.0 * fy).clamp(0.0, 255.0) as u8;
                let g = (48.0 + 78.0 * fy + 56.0 * fx * (1.0 - fy)).clamp(0.0, 255.0) as u8;
                let b = (142.0 * (1.0 - 0.55 * fx) + 92.0 * (1.0 - fy)).clamp(0.0, 255.0) as u8;
                bgra.extend_from_slice(&[b, g, r, 255]);
            }
        }
        Arc::new((EDGE, EDGE, bgra))
    }))
}

/// Evaluates the 3 organic blob normalized anchor positions `(x_norm, y_norm)` in `[0.0, 1.0]`
/// for a given elapsed time and cycle duration, matching the compositor sinusoidal motion.
pub fn ambient_blob_positions(elapsed_secs: f32, cycle_secs: f32) -> [(f32, f32); 3] {
    let omega = if cycle_secs > 0.01 {
        std::f32::consts::TAU / cycle_secs
    } else {
        0.0
    };
    const CONFIGS: [(f32, f32, f32, f32, f32, f32); 3] = [
        // (base_x, base_y, amp_x, amp_y, phase_x_rad, phase_y_rad)
        (0.24, 0.34, 0.22, 0.20, 0.0, 1.15),
        (0.76, 0.64, 0.20, 0.22, 2.10, 3.65),
        (0.50, 0.48, 0.24, 0.18, 4.20, 5.45),
    ];
    let mut out = [(0.5, 0.5); 3];
    for (i, &(bx, by, ax, ay, px, py)) in CONFIGS.iter().enumerate() {
        let t = elapsed_secs * omega;
        out[i] = (
            (bx + ax * (t + px).sin()).clamp(0.0, 1.0),
            (by + ay * (t + py).sin()).clamp(0.0, 1.0),
        );
    }
    out
}

/// Relative luminance per WCAG 2.1 (`0.0` black .. `1.0` white).
pub fn relative_luminance(rgb: Rgb) -> f32 {
    fn channel(c: u8) -> f32 {
        let s = f32::from(c) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgb.0) + 0.7152 * channel(rgb.1) + 0.0722 * channel(rgb.2)
}

/// WCAG 2.1 contrast ratio (`1.0` .. `21.0`).
pub fn wcag_contrast_ratio(a: Rgb, b: Rgb) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Alpha-composites `fg` (with `alpha` in `0.0..=1.0`) over `bg`.
pub fn composite_over(fg: Rgb, alpha: f32, bg: Rgb) -> Rgb {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    (
        (f32::from(fg.0) * a + f32::from(bg.0) * inv)
            .round()
            .clamp(0.0, 255.0) as u8,
        (f32::from(fg.1) * a + f32::from(bg.1) * inv)
            .round()
            .clamp(0.0, 255.0) as u8,
        (f32::from(fg.2) * a + f32::from(bg.2) * inv)
            .round()
            .clamp(0.0, 255.0) as u8,
    )
}

/// Computes an adaptive scrim `(rgb, alpha)` tailored to the active theme's `text_primary`
/// foreground color (including custom theme packs) so foreground text stays WCAG AA (>= 4.5:1)
/// even at 100% ambient color intensity.
pub fn adaptive_scrim_for_foreground(text_primary: Rgb) -> (Rgb, f32) {
    let fg_luma = relative_luminance(text_primary);
    let use_dark_scrim = fg_luma >= 0.36;
    let (scrim_rgb, base_alpha, worst_ambient) = if use_dark_scrim {
        (
            (0x0c, 0x0e, 0x14),
            AMBIENT_DARK_SCRIM_ALPHA,
            (230, 210, 140),
        )
    } else {
        ((0xff, 0xff, 0xff), AMBIENT_LIGHT_SCRIM_ALPHA, (30, 20, 60))
    };
    let worst_norm = normalize_ambient_color(worst_ambient);
    let mut alpha = base_alpha;
    while alpha < 0.86 {
        let surface = composite_over(scrim_rgb, alpha, worst_norm);
        if wcag_contrast_ratio(text_primary, surface) >= 4.5 {
            return (scrim_rgb, alpha);
        }
        alpha = (alpha + 0.04).min(0.86);
    }
    (scrim_rgb, alpha)
}

fn rgb_distance_sq(a: Rgb, b: Rgb) -> i32 {
    let dr = i32::from(a.0) - i32::from(b.0);
    let dg = i32::from(a.1) - i32::from(b.1);
    let db = i32::from(a.2) - i32::from(b.2);
    dr * dr + dg * dg + db * db
}

fn blend_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    composite_over(b, t, a)
}

fn normalize_ambient_color(rgb: Rgb) -> Rgb {
    let (h, s, l) = rgb_to_hsl(rgb);
    let clamped_s = s.clamp(0.18, 0.86);
    let clamped_l = l.clamp(0.24, 0.68);
    hsl_to_rgb(h, clamped_s, clamped_l)
}

fn shift_tone(rgb: Rgb, delta_l: f32, delta_s: f32) -> Rgb {
    let (h, s, l) = rgb_to_hsl(rgb);
    hsl_to_rgb(
        h,
        (s + delta_s).clamp(0.12, 0.90),
        (l + delta_l).clamp(0.18, 0.78),
    )
}

fn tune_accent_color(rgb: Rgb) -> Rgb {
    let (h, s, l) = rgb_to_hsl(rgb);
    hsl_to_rgb(h, s.clamp(0.42, 0.90), l.clamp(0.46, 0.68))
}

fn rgb_to_hsl(rgb: Rgb) -> (f32, f32, f32) {
    let r = f32::from(rgb.0) / 255.0;
    let g = f32::from(rgb.1) / 255.0;
    let b = f32::from(rgb.2) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d <= 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() <= 1e-5 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() <= 1e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    (h.rem_euclid(1.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Rgb {
    if s <= 1e-5 {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue = |mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (
        (hue(h + 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8,
        (hue(h) * 255.0).round().clamp(0.0, 255.0) as u8,
        (hue(h - 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_bgra(w: u32, h: u32, r: u8, g: u8, b: u8, a: u8) -> Vec<u8> {
        let pm = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        let pixel = [pm(b), pm(g), pm(r), a];
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            out.extend_from_slice(&pixel);
        }
        out
    }

    #[test]
    fn extraction_is_deterministic_and_handles_missing_and_transparent_images() {
        assert_eq!(extract_ambient_palette(0, 16, &[]), None);
        assert_eq!(extract_ambient_palette(16, 16, &[0; 10]), None);
        let transparent = solid_bgra(16, 16, 220, 40, 80, 0);
        assert_eq!(extract_ambient_palette(16, 16, &transparent), None);

        let sample = sample_preview_artwork();
        let p1 = extract_ambient_palette(sample.0, sample.1, &sample.2).expect("sample palette");
        let p2 = extract_ambient_palette(sample.0, sample.1, &sample.2).expect("sample palette");
        assert_eq!(p1, p2);
        assert!(!p1.is_monochrome);
    }

    #[test]
    fn monochrome_and_black_white_covers_never_invent_artificial_hues() {
        let gray = solid_bgra(16, 16, 120, 120, 120, 255);
        let pal = extract_ambient_palette(16, 16, &gray).expect("monochrome palette");
        assert!(pal.is_monochrome);
        for (r, g, b) in pal.colors {
            assert_eq!(r, g);
            assert_eq!(g, b);
        }

        let black = solid_bgra(16, 16, 4, 4, 4, 255);
        let pal_black = extract_ambient_palette(16, 16, &black).expect("black palette");
        assert!(pal_black.is_monochrome);
    }

    #[test]
    fn colorful_region_is_not_drowned_out_by_black_borders() {
        let mut bgra = solid_bgra(16, 16, 0, 0, 0, 255);
        // Paint a 6x6 vibrant teal patch in the center.
        for y in 5..11 {
            for x in 5..11 {
                let idx = (y * 16 + x) * 4;
                bgra[idx] = 210; // B
                bgra[idx + 1] = 220; // G
                bgra[idx + 2] = 20; // R
                bgra[idx + 3] = 255; // A
            }
        }
        let pal = extract_ambient_palette(16, 16, &bgra).expect("teal palette");
        assert!(!pal.is_monochrome);
        assert!(pal.colors[0].1 > pal.colors[0].0 && pal.colors[0].2 > pal.colors[0].0);
    }

    #[test]
    fn palette_cache_extracts_only_when_artwork_revision_changes() {
        let art_a = sample_preview_artwork();
        let art_b = (8, 8, solid_bgra(8, 8, 200, 60, 40, 255));
        let mut cache = AmbientPaletteCache::default();

        let first = cache.resolve(1, Some(&art_a));
        let second = cache.resolve(1, Some(&art_a));
        assert_eq!(first, second);
        assert_eq!(cache.extraction_count(), 1);

        let third = cache.resolve(2, Some(&art_b));
        assert_ne!(first, third);
        assert_eq!(cache.extraction_count(), 2);

        cache.clear();
        let fourth = cache.resolve(2, Some(&art_b));
        assert_eq!(third, fourth);
        assert_eq!(cache.extraction_count(), 3);
    }

    #[test]
    fn palette_cache_reuses_identical_pixels_across_revisions_and_evicts_lru() {
        let mut cache = AmbientPaletteCache::default();
        let art_a = (8, 8, solid_bgra(8, 8, 220, 50, 70, 255));
        let art_b = (8, 8, solid_bgra(8, 8, 40, 180, 210, 255));

        let pal_a1 = cache.resolve(1, Some(&art_a));
        let _pal_b = cache.resolve(2, Some(&art_b));
        // Switching back to art_a with a new revision must hit the bounded LRU without re-extracting.
        let pal_a2 = cache.resolve(3, Some(&art_a));
        assert_eq!(pal_a1, pal_a2);
        assert_eq!(cache.extraction_count(), 2);
        assert_eq!(cache.cache_hit_count(), 1);

        // 48 distinct covers stay strictly bounded to AMBIENT_PALETTE_CACHE_MAX_ENTRIES.
        for i in 0u8..48 {
            let cover = (
                8,
                8,
                solid_bgra(8, 8, i.wrapping_mul(5), i.wrapping_mul(11), 180, 255),
            );
            let _ = cache.resolve(10 + u64::from(i), Some(&cover));
            assert!(cache.cached_palette_len() <= AMBIENT_PALETTE_CACHE_MAX_ENTRIES);
        }
        assert_eq!(
            cache.cached_palette_len(),
            AMBIENT_PALETTE_CACHE_MAX_ENTRIES
        );
    }

    #[test]
    fn scrim_preserves_wcag_aa_contrast_at_full_intensity() {
        let white_text: Rgb = (0xf8, 0xfa, 0xfc);
        let dark_text: Rgb = (0x18, 0x18, 0x1b);
        let dark_scrim: Rgb = (0x0c, 0x0e, 0x14);
        let light_scrim: Rgb = (0xff, 0xff, 0xff);

        // Worst-case bright background under dark theme + dark scrim.
        let bright_cover = (230, 210, 140);
        let dark_surface = composite_over(
            dark_scrim,
            AMBIENT_DARK_SCRIM_ALPHA,
            normalize_ambient_color(bright_cover),
        );
        assert!(
            wcag_contrast_ratio(white_text, dark_surface) >= 4.5,
            "dark theme scrim must keep >= 4.5:1 contrast"
        );

        // Worst-case dark background under light theme + light scrim.
        let dark_cover = (30, 20, 60);
        let light_surface = composite_over(
            light_scrim,
            AMBIENT_LIGHT_SCRIM_ALPHA,
            normalize_ambient_color(dark_cover),
        );
        assert!(
            wcag_contrast_ratio(dark_text, light_surface) >= 4.5,
            "light theme scrim must keep >= 4.5:1 contrast"
        );

        // Custom theme foreground colors (muted light silver, deep navy) also maintain
        // WCAG AA (>= 4.5:1) via `adaptive_scrim_for_foreground`.
        for custom_fg in [
            (0xf8, 0xfa, 0xfc),
            (0xc8, 0xd0, 0xdc),
            (0x18, 0x18, 0x1b),
            (0x24, 0x2e, 0x42),
        ] {
            let (scrim_rgb, alpha) = adaptive_scrim_for_foreground(custom_fg);
            let worst = if relative_luminance(custom_fg) >= 0.36 {
                normalize_ambient_color((230, 210, 140))
            } else {
                normalize_ambient_color((30, 20, 60))
            };
            let surface = composite_over(scrim_rgb, alpha, worst);
            assert!(
                wcag_contrast_ratio(custom_fg, surface) >= 4.5,
                "custom foreground {custom_fg:?} must keep >= 4.5:1 contrast"
            );
        }
    }

    #[test]
    fn resolve_ambient_mode_honors_defaults_speed_intensity_idle_reduced_motion_and_visibility() {
        let mut settings = DockSettings::default();
        let mode = |s: &DockSettings, has_palette, playing, os_animations, visible| {
            resolve_ambient_mode(
                s,
                AmbientModeInput {
                    has_palette,
                    playing,
                    os_animations,
                    visible,
                },
            )
        };
        // Factory defaults: adaptive=true, animated=true, speed=3x (~4.67s), intensity=100%, pause_idle=true.
        assert_eq!(
            mode(&settings, true, true, true, true),
            AmbientRenderMode::Animated {
                opacity: 1.0,
                cycle_secs: AMBIENT_BASE_CYCLE_SECS / 3.0,
            }
        );

        // 0.25x speed -> 56s cycle.
        settings.set_media_animation_speed(0.25);
        assert_eq!(
            mode(&settings, true, true, true, true),
            AmbientRenderMode::Animated {
                opacity: 1.0,
                cycle_secs: 56.0,
            }
        );

        // Paused while `pause_when_idle == true` -> static.
        assert_eq!(
            mode(&settings, true, false, true, true),
            AmbientRenderMode::Static { opacity: 1.0 }
        );
        // Paused while `pause_when_idle == false` -> stays animated.
        settings.set_media_pause_animation_when_idle(false);
        assert!(mode(&settings, true, false, true, true).is_animated());

        // OS reduced motion -> static adaptive gradient.
        assert_eq!(
            mode(&settings, true, true, false, true),
            AmbientRenderMode::Static { opacity: 1.0 }
        );

        // Animated gradient disabled -> static gradient at configured intensity.
        settings.set_media_animated_gradient_enabled(false);
        settings.set_media_color_intensity(60);
        assert_eq!(
            mode(&settings, true, true, true, true),
            AmbientRenderMode::Static { opacity: 0.6 }
        );

        // 0% intensity, hidden widget, or adaptive disabled -> Disabled.
        settings.set_media_color_intensity(0);
        assert_eq!(
            mode(&settings, true, true, true, true),
            AmbientRenderMode::Disabled
        );
        settings.set_media_color_intensity(100);
        assert_eq!(
            mode(&settings, true, true, true, false),
            AmbientRenderMode::Disabled
        );
        settings.set_media_adaptive_background_enabled(false);
        assert_eq!(
            mode(&settings, true, true, true, true),
            AmbientRenderMode::Disabled
        );
    }
}
