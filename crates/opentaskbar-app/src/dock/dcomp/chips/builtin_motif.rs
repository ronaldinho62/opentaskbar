use std::f32::consts::{PI, TAU};

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, ID2D1Factory1, ID2D1RenderTarget,
};
use windows::core::Result;
use windows_numerics::Vector2;

use crate::dock::dcomp::color_rgba;
use crate::dock::dynamic_island::{
    AudioMood, BatteryMood, BluetoothMood, BrightnessMood, CountdownMood, DayArcPhase, FocusMood,
    NetworkMood, StorageMood, SurfaceAtmosphere, ThermalLoad, TimerMood,
};
use crate::widgets::media_ambient::AmbientPalette;

/// Draws a crisp 22 DIP Direct2D vector motif inside the shared atmosphere halo.
pub(super) fn draw_builtin_motif(
    factory: &ID2D1Factory1,
    target: &ID2D1RenderTarget,
    (cx, cy): (f32, f32),
    scene: SurfaceAtmosphere,
    palette: AmbientPalette,
    progress: f32,
) -> Result<()> {
    let point = |(x, y): (f32, f32)| Vector2 {
        X: cx + x,
        Y: cy + y,
    };
    let polar = |r: f32, a: f32| (r * a.cos(), r * a.sin());
    // SAFETY: the caller provides the live Direct2D target and its factory. Every
    // geometry sink is closed before the resulting path is used.
    unsafe {
        let (r, g, b) = palette.accent;
        let ink = target.CreateSolidColorBrush(&color_rgba(r, g, b, 0.92), None)?;
        let faint = target.CreateSolidColorBrush(&color_rgba(r, g, b, 0.42), None)?;
        let line = |a, b| target.DrawLine(point(a), point(b), &ink, 0.85, None);
        let ellipse = |center, rx, ry| D2D1_ELLIPSE {
            point: point(center),
            radiusX: rx,
            radiusY: ry,
        };
        let dot = |p, rad| target.FillEllipse(&ellipse(p, rad, rad), &ink);
        let ring = |p, rx, ry| target.DrawEllipse(&ellipse(p, rx, ry), &faint, 0.65, None);
        let pill = |(x, y): (f32, f32), w: f32, h: f32| {
            let rad = w.min(h) / 2.0;
            D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + x - w / 2.0,
                    top: cy + y - h / 2.0,
                    right: cx + x + w / 2.0,
                    bottom: cy + y + h / 2.0,
                },
                radiusX: rad,
                radiusY: rad,
            }
        };
        let arc = |rad: f32, start: f32, end: f32| -> Result<()> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(polar(rad, start)), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: point(polar(rad, end)),
                size: D2D_SIZE_F {
                    width: rad,
                    height: rad,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            target.DrawGeometry(&path, &faint, 0.75, None);
            Ok(())
        };
        let curve = |a, b, c, d| -> Result<()> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(a), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: point(b),
                point2: point(c),
                point3: point(d),
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            target.DrawGeometry(&path, &ink, 0.85, None);
            Ok(())
        };
        let triangle = |a, b, c| -> Result<()> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(a), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(point(b));
            sink.AddLine(point(c));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            target.FillGeometry(&path, &ink, None);
            Ok(())
        };
        match scene {
            SurfaceAtmosphere::Audio(mood) => {
                let level = match mood {
                    AudioMood::Muted => 0.0,
                    AudioMood::Quiet => 0.37,
                    AudioMood::Balanced => 0.67,
                    AudioMood::Loud => 1.0,
                };
                arc(9.2, 3.45, 5.97)?;
                for (x, height) in [
                    (-6.0, 4.0),
                    (-3.0, 8.0),
                    (0.0, 11.0),
                    (3.0, 7.0),
                    (6.0, 5.0),
                ] {
                    if mood == AudioMood::Muted {
                        line((x - 0.7, 1.0), (x + 0.7, 1.0));
                    } else {
                        target.FillRoundedRectangle(
                            &pill((x, 1.0), 1.55, height * level + 1.0),
                            &ink,
                        );
                    }
                }
                if mood == AudioMood::Muted {
                    line((-4.2, 5.0), (4.2, -4.0));
                }
            }
            SurfaceAtmosphere::Network(mood) => {
                for direction in [-1.0_f32, 1.0] {
                    let p = |x, y| (direction * x, direction * y);
                    curve(p(-8.0, -3.0), p(-3.0, 1.0), p(2.0, -7.0), p(8.0, -3.0))?;
                    line(p(8.0, -3.0), p(6.5, -6.0));
                    line(p(8.0, -3.0), p(4.9, -2.0));
                    if mood != NetworkMood::Offline {
                        dot(p(-3.0, -3.2), 0.85);
                    }
                    if matches!(mood, NetworkMood::Active | NetworkMood::HighThroughput) {
                        dot(p(2.0, -4.2), 0.85);
                    }
                    if mood == NetworkMood::HighThroughput {
                        ring(p(-3.0, -3.2), 1.8, 1.8);
                    }
                }
            }
            SurfaceAtmosphere::Storage(mood) => {
                for start in [0.12, TAU / 3.0 + 0.12, TAU * 2.0 / 3.0 + 0.12] {
                    arc(8.0, start, start + 1.78)?;
                }
                ring((0.0, 0.0), 5.6, 5.6);
                ring((0.0, 0.0), 3.3, 3.3);
                dot((0.0, 0.0), 1.1);
                let reach = match mood {
                    StorageMood::Healthy => 5.6,
                    StorageMood::Filling => 4.2,
                    StorageMood::Critical => 2.6,
                };
                let head = polar(reach, -0.44);
                line((8.8, 5.4), head);
                dot(head, 1.15);
            }
            SurfaceAtmosphere::Focus(mood) => {
                if mood == FocusMood::Break {
                    curve((0.0, 5.5), (-8.0, 5.0), (-8.5, -1.0), (-8.0, -4.5))?;
                    curve((0.0, 5.5), (8.0, 5.0), (8.5, -1.0), (8.0, -4.5))?;
                    curve((0.0, 5.5), (-5.5, 0.0), (-3.5, -5.0), (0.0, -7.0))?;
                    curve((0.0, 5.5), (5.5, 0.0), (3.5, -5.0), (0.0, -7.0))?;
                } else {
                    ring((0.0, 0.0), 8.0, 6.4);
                    ring((0.0, 0.0), 5.2, 4.4);
                    if mood == FocusMood::Focusing {
                        for a in [0.0, PI / 2.0, PI, 1.5 * PI] {
                            line(polar(2.4, a), polar(4.4, a));
                        }
                    }
                }
                dot((0.0, 0.0), 1.2);
            }
            SurfaceAtmosphere::Stopwatch(mood) => {
                ring((0.0, 0.0), 7.0, 7.0);
                line((0.0, -7.0), (0.0, -9.0));
                line((-1.7, -9.0), (1.7, -9.0));
                for i in 0..12 {
                    let angle = TAU * i as f32 / 12.0;
                    line(
                        polar(if i % 3 == 0 { 5.0 } else { 5.8 }, angle),
                        polar(6.4, angle),
                    );
                }
                let angle = match mood {
                    TimerMood::Idle => -PI / 2.0,
                    TimerMood::Running => -PI / 4.0,
                    TimerMood::Paused => 0.24,
                };
                line(polar(-1.8, angle), polar(4.6, angle));
                line((0.0, 0.0), (-2.3, 1.7));
                dot((0.0, 0.0), 0.85);
            }
            SurfaceAtmosphere::Countdown(mood) => {
                for sign in [-1.0, 1.0] {
                    line((-6.4, 7.7 * sign), (6.4, 7.7 * sign));
                    line((-5.3, 7.6 * sign), (0.0, 0.0));
                    line((5.3, 7.6 * sign), (0.0, 0.0));
                }
                let upper = progress.clamp(0.0, 1.0).sqrt();
                let lower = 1.0 - progress.clamp(0.0, 1.0);
                if upper > 0.0 {
                    triangle(
                        (-4.0 * upper, -5.9 * upper),
                        (4.0 * upper, -5.9 * upper),
                        (0.0, 0.0),
                    )?;
                }
                if lower > 0.0 {
                    triangle((-4.1, 6.8), (4.1, 6.8), (0.0, 6.8 - 5.3 * lower))?;
                }
                if matches!(mood, CountdownMood::Running | CountdownMood::FinalMinute) {
                    dot((0.0, 1.7), 0.75);
                }
                if matches!(mood, CountdownMood::FinalMinute | CountdownMood::Finished) {
                    line((6.4, -0.5), (9.0, -0.5));
                    line((7.7, -1.8), (7.7, 0.8));
                }
            }
            SurfaceAtmosphere::DayProgress(phase) => {
                let angle = PI + PI * progress.clamp(0.0, 1.0);
                let (x, dy) = polar(7.4, angle);
                let y = dy + 4.0;
                curve((-7.4, 4.0), (-7.4, -5.9), (7.4, -5.9), (7.4, 4.0))?;
                line((-9.0, 4.0), (9.0, 4.0));
                if phase == DayArcPhase::Night {
                    curve(
                        (x + 0.4, y + 2.0),
                        (x - 3.6, y + 1.7),
                        (x - 2.0, y - 3.1),
                        (x + 0.4, y - 2.0),
                    )?;
                    curve(
                        (x + 0.4, y - 2.0),
                        (x - 1.0, y - 0.4),
                        (x - 1.0, y + 1.3),
                        (x + 0.4, y + 2.0),
                    )?;
                } else {
                    dot((x, y), 1.65);
                    ring((x, y), 2.55, 2.55);
                }
            }
            SurfaceAtmosphere::ControlCenter { night_light, focus } => {
                for (x, y, enabled) in [(-2.0, -3.3, night_light), (2.0, 3.3, focus)] {
                    let capsule = pill((x, y), 12.3, 5.2);
                    target.FillRoundedRectangle(&raw const capsule, &faint);
                    target.DrawRoundedRectangle(&raw const capsule, &ink, 0.55, None);
                    let thumb = (x + if enabled { 3.4 } else { -3.4 }, y);
                    ring(thumb, 2.3, 2.3);
                    dot(thumb, 1.55);
                }
            }
            SurfaceAtmosphere::Battery(mood) => {
                let body = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx - 7.5,
                        top: cy - 4.2,
                        right: cx + 5.8,
                        bottom: cy + 4.2,
                    },
                    radiusX: 1.8,
                    radiusY: 1.8,
                };
                target.DrawRoundedRectangle(&raw const body, &ink, 0.85, None);
                let cap = pill((7.2, 0.0), 1.6, 3.6);
                target.FillRoundedRectangle(&raw const cap, &ink);
                let bars = match mood {
                    BatteryMood::Critical => 1,
                    BatteryMood::Low => 2,
                    BatteryMood::PowerSaver => 3,
                    BatteryMood::Healthy | BatteryMood::Charging => 4,
                };
                for idx in 0..bars {
                    let bx = -5.2 + (idx as f32) * 2.8;
                    let bar = pill((bx, 0.0), 1.8, 5.2);
                    target.FillRoundedRectangle(&raw const bar, &faint);
                }
                if mood == BatteryMood::Charging {
                    line((0.5, -5.6), (-1.4, 0.2));
                    line((-1.4, 0.2), (1.2, 0.2));
                    line((1.2, 0.2), (-0.7, 5.6));
                }
            }
            SurfaceAtmosphere::Bluetooth(mood) => {
                // Classic geometric Bluetooth rune + RF arcs.
                line((0.0, -6.5), (0.0, 6.5));
                line((0.0, -6.5), (3.8, -3.0));
                line((3.8, -3.0), (-3.2, 3.0));
                line((-3.2, -3.0), (3.8, 3.0));
                line((3.8, 3.0), (0.0, 6.5));
                if mood != BluetoothMood::Idle {
                    arc(7.4, -0.65, 0.65)?;
                    arc(7.4, PI - 0.65, PI + 0.65)?;
                }
                if mood == BluetoothMood::LowDevice {
                    dot((6.8, -5.2), 1.3);
                }
            }
            SurfaceAtmosphere::Thermal(load) => {
                arc(7.8, PI * 0.82, PI * 2.18)?;
                ring((0.0, 1.5), 4.6, 4.6);
                let angle = match load {
                    ThermalLoad::Cool => PI * 1.15,
                    ThermalLoad::Active => -PI * 0.45,
                    ThermalLoad::Hot => -PI * 0.15,
                };
                line((0.0, 1.5), polar(6.2, angle));
                dot((0.0, 1.5), 1.25);
                if load == ThermalLoad::Hot {
                    ring((0.0, 1.5), 8.6, 8.6);
                }
            }
            SurfaceAtmosphere::Brightness(mood) => {
                if mood == BrightnessMood::NightWarm {
                    curve((1.5, -5.2), (-5.5, -4.5), (-5.5, 4.5), (1.5, 5.2))?;
                    curve((1.5, 5.2), (-1.8, 2.2), (-1.8, -2.2), (1.5, -5.2))?;
                    dot((5.2, -3.2), 1.0);
                } else {
                    let core = match mood {
                        BrightnessMood::Dim => 2.2,
                        BrightnessMood::Balanced => 3.0,
                        BrightnessMood::Bright => 3.6,
                        BrightnessMood::NightWarm => 2.5,
                    };
                    let ray_len = match mood {
                        BrightnessMood::Dim => 2.0,
                        BrightnessMood::Balanced => 3.0,
                        BrightnessMood::Bright => 4.2,
                        BrightnessMood::NightWarm => 2.0,
                    };
                    dot((0.0, 0.0), core);
                    ring((0.0, 0.0), core + 1.4, core + 1.4);
                    for i in 0..8 {
                        let a = TAU * (i as f32) / 8.0;
                        line(polar(core + 2.2, a), polar(core + 2.2 + ray_len, a));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
