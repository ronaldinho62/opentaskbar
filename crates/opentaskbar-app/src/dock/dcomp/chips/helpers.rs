// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::borrow_as_ptr, clippy::undocumented_unsafe_blocks)]
use crate::dock::dcomp::*;

#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_chip_icon(
    engine: &DcompEngine,
    factory: &ID2D1Factory1,
    dc: &ID2D1DeviceContext,
    icon: &WidgetIcon,
    cx: f32,
    cy: f32,
    size_dips: f32,
    color: Rgb,
) -> Result<()> {
    let half = size_dips * 0.6;
    let dest = D2D_RECT_F {
        left: cx - half,
        top: cy - half,
        right: cx + half,
        bottom: cy + half,
    };
    unsafe {
        match icon {
            WidgetIcon::Glyph(code) => {
                let glyph = char::from_u32(u32::from(*code)).unwrap_or('?').to_string();
                draw_fluent_str_d2d(engine, dc, &glyph, dest, size_dips, color, 0.96)
            }
            WidgetIcon::PathData(data) => {
                design::brand_paths::draw_path_data_logo(factory, dc, data, dest, color, 0.96)
            }
            WidgetIcon::Lucide { name, scale, style } => {
                let path =
                    design::icons::lucide(name).ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
                match style {
                    LucideStyle::Outline => design::brand_paths::draw_path_data_stroke(
                        factory,
                        dc,
                        path,
                        dest,
                        color,
                        &engine.round_stroke,
                        scale.factor(),
                    ),
                    LucideStyle::Fill => design::brand_paths::draw_path_data_fill_scaled(
                        factory,
                        dc,
                        path,
                        dest,
                        color,
                        1.0,
                        scale.factor(),
                    ),
                }
            }
            WidgetIcon::Asset(path) => {
                if let Some(decoded) = crate::widgets::widget_icons::load_bgra(path) {
                    let (w, h, pixels) = &*decoded;
                    let props = D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        ..Default::default()
                    };
                    let Some(pitch) = bgra_upload_pitch(*w, *h, pixels.len()) else {
                        // Malformed dimensions could overflow the pitch or read
                        // past the buffer; fall back to the glyph instead.
                        return draw_fluent_str_d2d(
                            engine, dc, "\u{E81E}", dest, size_dips, color, 0.96,
                        );
                    };
                    let bitmap = dc.CreateBitmap(
                        D2D_SIZE_U {
                            width: *w,
                            height: *h,
                        },
                        Some(pixels.as_ptr().cast()),
                        pitch,
                        &props,
                    )?;
                    dc.DrawBitmap(
                        &bitmap,
                        Some(&dest),
                        1.0,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                    Ok(())
                } else {
                    // A missing or malformed asset must never blank the chip.
                    draw_fluent_str_d2d(
                        engine,
                        dc,
                        icons::glyph_for_icon(AppIcon::Layers),
                        dest,
                        size_dips,
                        color,
                        0.96,
                    )
                }
            }
        }
    }
}

/// Antialiased crescent moon built from two combined ellipse geometries, used as the
/// leading Prayer chip glyph and inside the trailing micro-celestial motif.
pub unsafe fn draw_chip_crescent(
    factory: &ID2D1Factory1,
    dc: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    radius: f32,
    color: Rgb,
    alpha: f32,
) -> Result<()> {
    unsafe {
        let outer = factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
            point: Vector2 { X: cx, Y: cy },
            radiusX: radius,
            radiusY: radius,
        })?;
        let cutout = factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
            point: Vector2 {
                X: cx + radius * 0.44,
                Y: cy - radius * 0.24,
            },
            radiusX: radius * 0.86,
            radiusY: radius * 0.86,
        })?;
        let crescent: ID2D1PathGeometry = factory.CreatePathGeometry()?.into();
        let sink = crescent.Open()?;
        outer.CombineWithGeometry(&cutout, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)?;
        sink.Close()?;
        let brush =
            dc.CreateSolidColorBrush(&color_rgba(color.0, color.1, color.2, alpha), None)?;
        dc.FillGeometry(&crescent, &brush, None);
        Ok(())
    }
}
