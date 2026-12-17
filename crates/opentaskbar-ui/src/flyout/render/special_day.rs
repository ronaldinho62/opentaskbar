//! Header motifs of religious special days: a crescent with stars for the kandils,
//! a mosque for the bayrams, a lantern for the start of Ramadan and an
//! eight-pointed star for the Hijri days. Drawn once in the flyout's top corner,
//! in the day's accent colour, over a soft glow.

use crate::atmosphere::SpecialDayMotif;
use crate::flyout::*;
use opentaskbar_design::Rgb;
use opentaskbar_widgets::media_ambient::AmbientPalette;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_COMBINE_MODE_EXCLUDE, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, ID2D1Brush, ID2D1Factory1, ID2D1PathGeometry,
    ID2D1RenderTarget,
};
use windows_numerics::{Matrix3x2, Vector2};

/// Motif size in DIPs (it spans about ±30 around its centre).
const MOTIF_DIPS: f32 = 30.0;

fn v(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn color(rgb: Rgb, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(rgb.0) / 255.0,
        g: f32::from(rgb.1) / 255.0,
        b: f32::from(rgb.2) / 255.0,
        a: alpha,
    }
}

/// A closed, filled polygon.
unsafe fn polygon(
    factory: &ID2D1Factory1,
    points: &[Vector2],
) -> windows::core::Result<ID2D1PathGeometry> {
    // SAFETY: the geometry and its sink are created and closed here.
    unsafe {
        let geometry: ID2D1PathGeometry = factory.CreatePathGeometry()?.into();
        let sink = geometry.Open()?;
        sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
        for point in &points[1..] {
            sink.AddLine(*point);
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(geometry)
    }
}

/// A four-pointed sparkle of radius `r`.
fn sparkle(cx: f32, cy: f32, r: f32) -> Vec<Vector2> {
    let i = r * 0.26;
    vec![
        v(cx, cy - r),
        v(cx + i, cy - i),
        v(cx + r, cy),
        v(cx + i, cy + i),
        v(cx, cy + r),
        v(cx - i, cy + i),
        v(cx - r, cy),
        v(cx - i, cy - i),
    ]
}

/// A crescent of radius `r` opening to the upper right.
unsafe fn crescent(
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    r: f32,
) -> windows::core::Result<ID2D1PathGeometry> {
    // SAFETY: the geometries and the sink are created and closed here.
    unsafe {
        let outer = factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
            point: v(cx, cy),
            radiusX: r,
            radiusY: r,
        })?;
        let cutout = factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
            point: v(cx + r * 0.42, cy - r * 0.26),
            radiusX: r * 0.84,
            radiusY: r * 0.84,
        })?;
        let geometry: ID2D1PathGeometry = factory.CreatePathGeometry()?.into();
        let sink = geometry.Open()?;
        outer.CombineWithGeometry(&cutout, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)?;
        sink.Close()?;
        Ok(geometry)
    }
}

/// Paints `motif` centred at `(x, y)` (pixels), `dpi` pixels per DIP.
///
/// # Safety
/// `target` must be bound for drawing (inside `BeginDraw`/`EndDraw`).
pub(super) unsafe fn paint_special_day_motif(
    factory: &ID2D1Factory1,
    target: &ID2D1RenderTarget,
    (x, y): (f32, f32),
    dpi: f32,
    motif: SpecialDayMotif,
    sky: AmbientPalette,
) -> windows::core::Result<()> {
    let accent = sky.accent;
    // SAFETY: the target is bound; its transform is restored before returning.
    unsafe {
        let mut previous = Matrix3x2::default();
        target.GetTransform(&mut previous);
        target.SetTransform(&Matrix3x2 {
            M11: dpi,
            M22: dpi,
            M31: x,
            M32: y,
            ..Default::default()
        });
        let result = (|| -> windows::core::Result<()> {
            // Soft glow behind the motif.
            let stops = target.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: color(accent, 0.30),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: color(accent, 0.0),
                    },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let glow = target.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: v(0.0, 0.0),
                    gradientOriginOffset: v(0.0, 0.0),
                    radiusX: MOTIF_DIPS * 1.25,
                    radiusY: MOTIF_DIPS * 1.25,
                },
                None,
                &stops,
            )?;
            target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: v(0.0, 0.0),
                    radiusX: MOTIF_DIPS * 1.25,
                    radiusY: MOTIF_DIPS * 1.25,
                },
                &glow,
            );
            let solid = target.CreateSolidColorBrush(&color(accent, 0.95), None)?;
            let soft = target.CreateSolidColorBrush(&color(accent, 0.30), None)?;
            let fill = |geometry: &ID2D1PathGeometry, brush: &ID2D1Brush| {
                target.FillGeometry(geometry, brush, None);
            };
            match motif {
                SpecialDayMotif::Kandil => {
                    fill(&crescent(factory, -4.0, 3.0, 19.0)?, &solid.clone().into());
                    for (cx, cy, r) in [
                        (17.0, -15.0, 6.0),
                        (23.0, 5.0, 3.5),
                        (6.0, -24.0, 3.0),
                        (-21.0, -20.0, 2.5),
                    ] {
                        fill(
                            &polygon(factory, &sparkle(cx, cy, r))?,
                            &solid.clone().into(),
                        );
                    }
                }
                SpecialDayMotif::Bayram => {
                    // Base, onion dome with its finial crescent, and two minarets.
                    fill(
                        &polygon(
                            factory,
                            &[v(-17.0, 6.0), v(17.0, 6.0), v(17.0, 19.0), v(-17.0, 19.0)],
                        )?,
                        &solid.clone().into(),
                    );
                    let dome: ID2D1PathGeometry = factory.CreatePathGeometry()?.into();
                    let sink = dome.Open()?;
                    sink.BeginFigure(v(-13.0, 7.0), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: v(-14.0, -5.0),
                        point2: v(-4.0, -7.0),
                        point3: v(0.0, -15.0),
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: v(4.0, -7.0),
                        point2: v(14.0, -5.0),
                        point3: v(13.0, 7.0),
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink.Close()?;
                    fill(&dome, &solid.clone().into());
                    fill(&crescent(factory, 0.0, -20.0, 3.4)?, &solid.clone().into());
                    for side in [-1.0_f32, 1.0] {
                        let (l, r) = if side < 0.0 {
                            (-27.0, -22.0)
                        } else {
                            (22.0, 27.0)
                        };
                        fill(
                            &polygon(
                                factory,
                                &[
                                    v(l, 19.0),
                                    v(l, -10.0),
                                    v((l + r) * 0.5, -21.0),
                                    v(r, -10.0),
                                    v(r, 19.0),
                                ],
                            )?,
                            &solid.clone().into(),
                        );
                    }
                    // Doorway, cut back to the sky.
                    let door: ID2D1PathGeometry = factory.CreatePathGeometry()?.into();
                    let sink = door.Open()?;
                    sink.BeginFigure(v(-3.5, 19.0), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(v(-3.5, 13.0));
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: v(3.5, 13.0),
                        size: D2D_SIZE_F {
                            width: 3.5,
                            height: 3.5,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    sink.AddLine(v(3.5, 19.0));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink.Close()?;
                    let sky_brush =
                        target.CreateSolidColorBrush(&color(sky.colors[1], 0.9), None)?;
                    fill(&door, &sky_brush.into());
                }
                SpecialDayMotif::Ramadan => {
                    // Hanger, cap, glass body with a warm flame, and the base knob.
                    target.DrawLine(v(0.0, -31.0), v(0.0, -23.0), &solid, 1.4, None);
                    fill(
                        &polygon(factory, &[v(-8.0, -14.0), v(0.0, -23.0), v(8.0, -14.0)])?,
                        &solid.clone().into(),
                    );
                    let body = polygon(
                        factory,
                        &[
                            v(-10.0, -14.0),
                            v(10.0, -14.0),
                            v(12.0, 5.0),
                            v(6.0, 15.0),
                            v(-6.0, 15.0),
                            v(-12.0, 5.0),
                        ],
                    )?;
                    fill(&body, &soft.clone().into());
                    target.DrawGeometry(&body, &solid, 1.6, None);
                    for bx in [-4.0_f32, 4.0] {
                        target.DrawLine(v(bx, -13.0), v(bx * 1.25, 14.0), &soft, 1.0, None);
                    }
                    let flame =
                        target.CreateSolidColorBrush(&color((0xff, 0xe4, 0x9a), 0.95), None)?;
                    target.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: v(0.0, 1.0),
                            radiusX: 4.5,
                            radiusY: 6.5,
                        },
                        &flame,
                    );
                    fill(
                        &polygon(
                            factory,
                            &[v(-3.5, 15.0), v(3.5, 15.0), v(2.0, 20.0), v(-2.0, 20.0)],
                        )?,
                        &solid.clone().into(),
                    );
                }
                SpecialDayMotif::Hijri => {
                    // Two overlapping squares (one turned 45°) and a centre disc.
                    let half = 15.0_f32;
                    let square = polygon(
                        factory,
                        &[
                            v(-half, -half),
                            v(half, -half),
                            v(half, half),
                            v(-half, half),
                        ],
                    )?;
                    let d = half * std::f32::consts::SQRT_2;
                    let diamond =
                        polygon(factory, &[v(0.0, -d), v(d, 0.0), v(0.0, d), v(-d, 0.0)])?;
                    for shape in [&square, &diamond] {
                        fill(shape, &soft.clone().into());
                        target.DrawGeometry(shape, &solid, 1.8, None);
                    }
                    target.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: v(0.0, 0.0),
                            radiusX: 6.0,
                            radiusY: 6.0,
                        },
                        &solid,
                    );
                }
            }
            Ok(())
        })();
        target.SetTransform(&previous);
        result
    }
}
