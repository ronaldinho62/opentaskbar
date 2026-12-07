//! Keep Awake espresso motif: a hand-built porcelain cup, saucer and crema with
//! mood-specific accents (dormant crescent, rising steam ribbons, countdown bezel,
//! infinity emblem). Drawn once into cached chip / flyout surfaces; never animated.

use crate::dock::dcomp::*;
use crate::widgets::CaffeineMood;
use crate::widgets::media_ambient::AmbientPalette;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
};
use windows::Win32::Graphics::Direct2D::{ID2D1Brush, ID2D1RenderTarget};

type Stop = (f32, Rgb, f32);

/// Draws the espresso motif centered on `(cx, cy)` inside the shared ~22 DIP motif box.
///
/// # Safety
/// `dc` must be a live render target between `BeginDraw` and `EndDraw`, and `factory`
/// must be the factory that created it.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_caffeine_motif(
    factory: &ID2D1Factory1,
    dc: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    mood: CaffeineMood,
    pal: AmbientPalette,
    is_dark: bool,
    halo_alpha: f32,
) -> Result<()> {
    let pt = |x: f32, y: f32| Vector2 { X: x, Y: y };
    let accent = pal.accent;
    let active = mood.is_active();
    // SAFETY: every brush, geometry and stroke style below is created from and used on the
    // caller's live render target; nothing outlives this call.
    unsafe {
        let stop_collection = |stops: &[Stop]| {
            let stops: Vec<D2D1_GRADIENT_STOP> = stops
                .iter()
                .map(|&(position, rgb, alpha)| D2D1_GRADIENT_STOP {
                    position,
                    color: color_rgba(rgb.0, rgb.1, rgb.2, alpha),
                })
                .collect();
            dc.CreateGradientStopCollection(
                &stops,
                windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )
        };
        let linear = |stops: &[Stop], from: Vector2, to: Vector2| -> Result<ID2D1Brush> {
            let collection = stop_collection(stops)?;
            Ok(dc
                .CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: from,
                        endPoint: to,
                    },
                    None,
                    &collection,
                )?
                .into())
        };
        let radial = |stops: &[Stop], center: Vector2, rx: f32, ry: f32| -> Result<ID2D1Brush> {
            let collection = stop_collection(stops)?;
            Ok(dc
                .CreateRadialGradientBrush(
                    &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        center,
                        gradientOriginOffset: pt(0.0, 0.0),
                        radiusX: rx,
                        radiusY: ry,
                    },
                    None,
                    &collection,
                )?
                .into())
        };
        let solid = |rgb: Rgb, alpha: f32| -> Result<ID2D1Brush> {
            Ok(dc
                .CreateSolidColorBrush(&color_rgba(rgb.0, rgb.1, rgb.2, alpha), None)?
                .into())
        };
        let ellipse = |x: f32, y: f32, rx: f32, ry: f32| D2D1_ELLIPSE {
            point: pt(x, y),
            radiusX: rx,
            radiusY: ry,
        };
        let round: ID2D1StrokeStyle = factory
            .CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    ..Default::default()
                },
                None,
            )?
            .into();

        // Cup geometry: a tapered vessel slightly left of center to balance the handle.
        let x0 = cx - 1.4;
        let rim_y = cy - 2.2;
        let base_y = cy + 4.6;
        let half_top = 4.9;
        let half_base = 3.3;

        // Porcelain, rim light and liquid tones per theme family.
        let porcelain_hi: Rgb = if is_dark {
            (0xfb, 0xf8, 0xf3)
        } else {
            (0xff, 0xff, 0xff)
        };
        let porcelain_lo: Rgb = if is_dark {
            (0xcf, 0xc5, 0xb8)
        } else {
            (0xe7, 0xe1, 0xd8)
        };
        let body_alpha = match (active, is_dark) {
            (true, true) => 0.82,
            (false, true) => 0.46,
            (true, false) => 0.96,
            (false, false) => 0.86,
        };
        let outline_alpha = if is_dark { 0.55 } else { 0.85 };

        // 1. Warm crema bloom behind an active cup (the halo itself is drawn by the caller).
        if active {
            let bloom_alpha = (halo_alpha * 2.0).min(if is_dark { 0.55 } else { 0.42 });
            let bloom = radial(
                &[
                    (0.0, accent, bloom_alpha),
                    (0.6, accent, bloom_alpha * 0.35),
                    (1.0, accent, 0.0),
                ],
                pt(x0, rim_y + 1.2),
                9.6,
                8.4,
            )?;
            dc.FillEllipse(&ellipse(x0, rim_y + 1.2, 9.6, 8.4), &bloom);
        }

        // 2. Mood accent ring: countdown bezel (timed) or a closed copper halo ring.
        let ring_r = 10.1;
        match mood {
            CaffeineMood::ActiveTimed => {
                let start = -std::f32::consts::FRAC_PI_2;
                let end = start + std::f32::consts::TAU * (300.0 / 360.0);
                let bezel = factory.CreatePathGeometry()?;
                let sink = bezel.Open()?;
                sink.BeginFigure(
                    pt(cx + start.cos() * ring_r, cy + start.sin() * ring_r),
                    D2D1_FIGURE_BEGIN_HOLLOW,
                );
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: pt(cx + end.cos() * ring_r, cy + end.sin() * ring_r),
                    size: D2D_SIZE_F {
                        width: ring_r,
                        height: ring_r,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_LARGE,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                sink.Close()?;
                let bezel_brush = solid(accent, if is_dark { 0.5 } else { 0.62 })?;
                dc.DrawGeometry(&bezel, &bezel_brush, 0.75, Some(&round));
                // Glowing head where the remaining time "burns down".
                let head = pt(cx + end.cos() * ring_r, cy + end.sin() * ring_r);
                let head_glow = radial(&[(0.0, accent, 0.7), (1.0, accent, 0.0)], head, 2.2, 2.2)?;
                dc.FillEllipse(&ellipse(head.X, head.Y, 2.2, 2.2), &head_glow);
                let head_core = solid(porcelain_hi, if is_dark { 0.95 } else { 0.9 })?;
                dc.FillEllipse(&ellipse(head.X, head.Y, 0.75, 0.75), &head_core);
            }
            CaffeineMood::ActiveIndefinite => {
                let ring = solid(accent, if is_dark { 0.42 } else { 0.55 })?;
                dc.DrawEllipse(&ellipse(cx, cy, ring_r, ring_r), &ring, 0.7, None);
            }
            CaffeineMood::Off => {}
        }

        // 3. Saucer: a thin elegant plate with a soft top sheen.
        let saucer_y = base_y + 1.25;
        let saucer_fill = linear(
            &[
                (0.0, porcelain_hi, body_alpha * 0.95),
                (1.0, porcelain_lo, body_alpha * 0.8),
            ],
            pt(0.0, saucer_y - 1.4),
            pt(0.0, saucer_y + 1.4),
        )?;
        let saucer = ellipse(x0 + 0.7, saucer_y, 7.6, 1.35);
        dc.FillEllipse(&raw const saucer, &saucer_fill);
        let outline = solid(accent, outline_alpha)?;
        dc.DrawEllipse(&raw const saucer, &outline, 0.55, None);

        // 4. Handle: curved D-handle stroked as a porcelain loop with an accent edge.
        let handle = factory.CreatePathGeometry()?;
        let sink = handle.Open()?;
        sink.BeginFigure(
            pt(x0 + half_top - 0.5, rim_y + 0.9),
            D2D1_FIGURE_BEGIN_HOLLOW,
        );
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x0 + half_top + 3.6, rim_y + 0.1),
            point2: pt(x0 + half_top + 3.3, rim_y + 5.3),
            point3: pt(x0 + half_base + 0.9, base_y - 1.4),
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        dc.DrawGeometry(&handle, &outline, 1.9, Some(&round));
        let handle_body = solid(porcelain_hi, body_alpha)?;
        dc.DrawGeometry(&handle, &handle_body, 1.05, Some(&round));

        // 5. Tapered vessel with left-lit porcelain shading.
        let cup = factory.CreatePathGeometry()?;
        let sink = cup.Open()?;
        sink.BeginFigure(pt(x0 - half_top, rim_y), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(pt(x0 + half_top, rim_y));
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x0 + half_top, rim_y + 3.4),
            point2: pt(x0 + half_base + 1.2, base_y),
            point3: pt(x0 + half_base, base_y),
        });
        sink.AddLine(pt(x0 - half_base, base_y));
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x0 - half_base - 1.2, base_y),
            point2: pt(x0 - half_top, rim_y + 3.4),
            point3: pt(x0 - half_top, rim_y),
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        let cup_fill = linear(
            &[
                (0.0, porcelain_hi, body_alpha),
                (0.55, porcelain_hi, body_alpha * 0.92),
                (1.0, porcelain_lo, body_alpha),
            ],
            pt(x0 - half_top, 0.0),
            pt(x0 + half_top, 0.0),
        )?;
        dc.FillGeometry(&cup, &cup_fill, None);
        dc.DrawGeometry(&cup, &outline, 0.6, Some(&round));

        // 6. Crema surface: golden and lit while brewing, a dark unlit pool while resting.
        let crema_rx = half_top - 0.35;
        let crema = ellipse(x0, rim_y, crema_rx, 0.95);
        let crema_fill = if active {
            radial(
                &[
                    (0.0, (0xff, 0xe7, 0xb0), 0.98),
                    (0.55, accent, 0.95),
                    (1.0, (0x5b, 0x2a, 0x0c), 0.95),
                ],
                pt(x0 - 0.8, rim_y - 0.2),
                crema_rx,
                1.0,
            )?
        } else if is_dark {
            solid((0x2a, 0x1d, 0x16), 0.7)?
        } else {
            solid((0x6b, 0x4f, 0x3a), 0.55)?
        };
        dc.FillEllipse(&raw const crema, &crema_fill);
        let rim = solid(porcelain_hi, if is_dark { 0.75 } else { 0.95 })?;
        dc.DrawEllipse(&raw const crema, &rim, 0.45, None);

        // 7. Mood accents above the cup.
        match mood {
            CaffeineMood::Off => {
                draw_chip_crescent(factory, dc, cx + 6.3, cy - 6.4, 2.4, accent, 0.62)?;
                let star = solid(porcelain_hi, if is_dark { 0.55 } else { 0.0 })?;
                dc.FillEllipse(&ellipse(cx + 2.9, cy - 8.7, 0.55, 0.55), &star);
            }
            CaffeineMood::ActiveTimed | CaffeineMood::ActiveIndefinite => {
                let indefinite = mood == CaffeineMood::ActiveIndefinite;
                let rise = if indefinite { 9.0 } else { 8.0 };
                let steam_rgb: Rgb = if is_dark { (0xff, 0xf3, 0xe0) } else { accent };
                let steam_alpha = if is_dark { 0.85 } else { 0.72 };
                let steam_brush = linear(
                    &[
                        (0.0, steam_rgb, steam_alpha),
                        (0.6, steam_rgb, steam_alpha * 0.45),
                        (1.0, steam_rgb, 0.0),
                    ],
                    pt(0.0, rim_y - 1.0),
                    pt(0.0, rim_y - rise - 0.8),
                )?;
                let glow_brush = linear(
                    &[(0.0, accent, 0.32), (1.0, accent, 0.0)],
                    pt(0.0, rim_y - 1.0),
                    pt(0.0, rim_y - rise),
                )?;
                for (i, dx) in [-2.4_f32, 0.0, 2.4].into_iter().enumerate() {
                    // Alternate the S-curve phase so the three ribbons drift apart.
                    let s = if i % 2 == 0 { 1.0 } else { -1.0 };
                    let top = rim_y - rise - if i == 1 { 0.9 } else { 0.0 };
                    let ribbon = factory.CreatePathGeometry()?;
                    let sink = ribbon.Open()?;
                    sink.BeginFigure(pt(x0 + dx, rim_y - 1.1), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(x0 + dx + 1.8 * s, rim_y - 3.2),
                        point2: pt(x0 + dx - 1.8 * s, rim_y - 5.6),
                        point3: pt(x0 + dx + 0.5 * s, top),
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    sink.Close()?;
                    if indefinite {
                        dc.DrawGeometry(&ribbon, &glow_brush, 2.0, Some(&round));
                    }
                    dc.DrawGeometry(&ribbon, &steam_brush, 0.8, Some(&round));
                }
                if indefinite {
                    draw_infinity_emblem(
                        factory,
                        dc,
                        (cx + 6.4, cy - 6.6),
                        accent,
                        porcelain_hi,
                        is_dark,
                        &round,
                    )?;
                }
            }
        }
        Ok(())
    }
}

/// Bernoulli lemniscate (`∞`) with a soft copper glow, woven into the halo ring.
unsafe fn draw_infinity_emblem(
    factory: &ID2D1Factory1,
    dc: &ID2D1RenderTarget,
    (ex, ey): (f32, f32),
    accent: Rgb,
    core: Rgb,
    is_dark: bool,
    round: &ID2D1StrokeStyle,
) -> Result<()> {
    const SAMPLES: u16 = 40;
    let a = 3.0_f32;
    // SAFETY: geometry and brushes are created from and drawn on the caller's live target.
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        for step in 0..=SAMPLES {
            let t = f32::from(step) / f32::from(SAMPLES) * std::f32::consts::TAU;
            let denom = 1.0 + t.sin() * t.sin();
            let p = Vector2 {
                X: ex + a * t.cos() / denom,
                Y: ey + a * t.sin() * t.cos() / denom,
            };
            if step == 0 {
                sink.BeginFigure(p, D2D1_FIGURE_BEGIN_HOLLOW);
            } else {
                sink.AddLine(p);
            }
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        let glow = dc.CreateSolidColorBrush(
            &color_rgba(
                accent.0,
                accent.1,
                accent.2,
                if is_dark { 0.38 } else { 0.28 },
            ),
            None,
        )?;
        dc.DrawGeometry(&path, &glow, 2.1, Some(round));
        let crisp = if is_dark { core } else { accent };
        let ink = dc.CreateSolidColorBrush(&color_rgba(crisp.0, crisp.1, crisp.2, 0.95), None)?;
        dc.DrawGeometry(&path, &ink, 0.85, Some(round));
        Ok(())
    }
}
