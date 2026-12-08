//! Weather flyout backdrop: a soft whole-surface tint in the sky colours and,
//! for rain, storm and snow, a light layer of falling particles drawn behind
//! every card and label so the text stays readable.

use crate::dock::dynamic_island::SurfaceAtmosphere;
use crate::ui::flyout::*;
use crate::widgets::WeatherKind;
use crate::widgets::media_ambient::AmbientPalette;
use std::sync::OnceLock;

/// Frame interval of the precipitation layer (~30 fps; snow and rain stay smooth).
pub(crate) const WEATHER_FX_INTERVAL_MS: u32 = 33;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Precipitation {
    Snow,
    Rain,
    Storm,
}

/// What falls in this flyout, if anything: only the Weather flyout, and only
/// for rain, storm and snow.
pub(crate) fn precipitation(spec: &FlyoutSpec) -> Option<Precipitation> {
    match spec.atmosphere? {
        SurfaceAtmosphere::Weather(WeatherKind::Snow, _) => Some(Precipitation::Snow),
        SurfaceAtmosphere::Weather(WeatherKind::Rain, _) => Some(Precipitation::Rain),
        SurfaceAtmosphere::Weather(WeatherKind::Storm, _) => Some(Precipitation::Storm),
        _ => None,
    }
}

/// Seconds on one shared clock, so reopening the flyout continues the motion.
fn seconds() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f32()
}

/// Stable pseudo-random value in `[0, 1)` for particle `index` and `salt`.
pub(crate) fn unit_hash(index: u32, salt: u32) -> f32 {
    let mut x = index
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(salt.wrapping_mul(0x85EB_CA6B));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Whole-surface sky tint under the header wash, faint enough that body text
/// keeps its normal contrast.
pub(crate) fn paint_body_tint(
    d2d: &DcD2d,
    width: f32,
    height: f32,
    sky: &AmbientPalette,
    dark: bool,
) {
    let alpha = if dark { 0.16 } else { 0.12 };
    d2d.fill_rect(0.0, 0.0, width, height, d2d_rgba(sky.colors[1], alpha));
    d2d.fill_rect(
        0.0,
        height * 0.55,
        width,
        height,
        d2d_rgba(sky.colors[2], alpha * 0.6),
    );
}

/// Falling snow or rain across the whole flyout at the current instant.
pub(crate) fn paint_precipitation(
    d2d: &DcD2d,
    width: f32,
    height: f32,
    dpi: f32,
    kind: Precipitation,
    dark: bool,
) {
    paint_precipitation_at(d2d, width, height, dpi, kind, dark, seconds());
}

fn paint_precipitation_at(
    d2d: &DcD2d,
    width: f32,
    height: f32,
    dpi: f32,
    kind: Precipitation,
    dark: bool,
    t: f32,
) {
    match kind {
        Precipitation::Snow => {
            let color = if dark {
                (255, 255, 255)
            } else {
                (126, 150, 186)
            };
            for i in 0..38u32 {
                let depth = unit_hash(i, 3);
                let radius = (1.1 + 1.9 * depth) * dpi;
                let speed = (12.0 + 24.0 * depth) * dpi;
                let span = height + radius * 4.0;
                let y = (unit_hash(i, 2) * span + t * speed) % span - radius * 2.0;
                let sway = (t * (0.6 + 0.5 * unit_hash(i, 5))
                    + unit_hash(i, 4) * std::f32::consts::TAU)
                    .sin()
                    * (5.0 + 5.0 * depth)
                    * dpi;
                let x = unit_hash(i, 1) * width + sway;
                let alpha = 0.12 + 0.22 * depth;
                d2d.fill_circle(x, y, radius, d2d_rgba(color, alpha));
            }
        }
        Precipitation::Rain | Precipitation::Storm => {
            let storm = kind == Precipitation::Storm;
            let color = if dark {
                (176, 204, 238)
            } else {
                (86, 116, 158)
            };
            let drops = if storm { 64 } else { 46 };
            for i in 0..drops {
                let depth = unit_hash(i, 3);
                let length = (8.0 + 8.0 * depth) * dpi;
                let speed = (70.0 + 40.0 * depth) * dpi * if storm { 1.4 } else { 1.0 };
                let span = height + length * 2.0;
                let y = (unit_hash(i, 2) * span + t * speed) % span - length;
                let slant = length * if storm { 0.32 } else { 0.18 };
                // Each drop travels along its own slant, so it never jumps sideways.
                let drift = slant / length;
                let x = unit_hash(i, 1) * (width + span * drift) - (y + length) * drift + slant;
                let alpha = 0.18 + 0.27 * depth;
                d2d.draw_line(
                    x,
                    y,
                    x - slant,
                    y + length,
                    d2d_rgba(color, alpha),
                    (0.8 + 0.5 * depth) * dpi,
                );
            }
            // A brief, faint lightning flash every few seconds.
            if storm {
                let phase = t % 6.5;
                if phase < 0.09 || (0.16..0.22).contains(&phase) {
                    d2d.fill_rect(0.0, 0.0, width, height, d2d_rgba((255, 255, 255), 0.07));
                }
            }
        }
    }
}
