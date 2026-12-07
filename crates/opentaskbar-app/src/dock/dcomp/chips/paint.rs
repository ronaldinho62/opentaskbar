// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::borrow_as_ptr, clippy::undocumented_unsafe_blocks)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or)]
use crate::dock::dcomp::*;
use crate::dock::dynamic_island::SurfaceAtmosphere;
use crate::widgets::{
    STOPWATCH_TEXT_GAP_DIPS, STOPWATCH_TEXT_LEFT_DIPS, TIMED_CHIP_BUTTON_INSET_DIPS,
    TIMED_CHIP_BUTTON_MAX_DIPS, stats_column_layout, stats_row_layout, weather_show_range,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
};

impl DcompEngine {
    /// Renders one of the 1-to-1 reference dock widget modules at automatic `height_dips`
    /// derived from the live dock pill height, using Slate/Aurora tokens and Windows 11 Fluent icons.
    #[allow(clippy::too_many_arguments)]
    pub fn create_widget_chip_surface(
        &self,
        spec: &WidgetChipSpec,
        width_dips: f32,
        height_dips: f32,
        dpi: f32,
        is_dark: bool,
        interaction: WidgetInteraction,
        border_rgb: Option<Rgb>,
        border_width_dips: f32,
        chrome: ChipChrome,
    ) -> Result<IDCompositionSurface> {
        self.create_widget_chip_surface_with_chrome(
            spec,
            width_dips,
            height_dips,
            dpi,
            is_dark,
            interaction,
            border_rgb,
            border_width_dips,
            chrome,
        )
    }

    /// `create_widget_chip_surface` with an explicit chrome (`ChipChrome::Bare` for the
    /// Dynamic Island, where chips sit directly inside the capsule).
    #[allow(clippy::too_many_arguments)]
    pub fn create_widget_chip_surface_with_chrome(
        &self,
        spec: &WidgetChipSpec,
        width_dips: f32,
        height_dips: f32,
        dpi: f32,
        is_dark: bool,
        interaction: WidgetInteraction,
        border_rgb: Option<Rgb>,
        border_width_dips: f32,
        chrome: ChipChrome,
    ) -> Result<IDCompositionSurface> {
        self.paint_widget_chip_surface(
            spec,
            width_dips,
            height_dips,
            dpi,
            is_dark,
            interaction,
            border_rgb,
            border_width_dips,
            chrome,
            None,
        )
    }

    /// An AI usage chip part way between its summary and its full layout.
    /// `width_dips` is the current card width.
    #[allow(clippy::too_many_arguments)]
    pub fn create_collapsible_chip_surface(
        &self,
        spec: &WidgetChipSpec,
        width_dips: f32,
        height_dips: f32,
        dpi: f32,
        is_dark: bool,
        interaction: WidgetInteraction,
        border_rgb: Option<Rgb>,
        border_width_dips: f32,
        chrome: ChipChrome,
        collapse: ChipCollapse<'_>,
    ) -> Result<IDCompositionSurface> {
        self.paint_widget_chip_surface(
            spec,
            width_dips,
            height_dips,
            dpi,
            is_dark,
            interaction,
            border_rgb,
            border_width_dips,
            chrome,
            Some(collapse),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_widget_chip_surface(
        &self,
        spec: &WidgetChipSpec,
        width_dips: f32,
        height_dips: f32,
        dpi: f32,
        is_dark: bool,
        interaction: WidgetInteraction,
        border_rgb: Option<Rgb>,
        border_width_dips: f32,
        chrome: ChipChrome,
        collapse: Option<ChipCollapse<'_>>,
    ) -> Result<IDCompositionSurface> {
        let pal = design::active_palette_with_border(is_dark, border_rgb);
        let card_style = ChipCardStyle::resolve(chrome);
        // A frameless island chip never paints the per-widget card border.
        let border_rgb = if chrome == ChipChrome::Bare {
            None
        } else {
            border_rgb
        };
        let w_px = (width_dips * dpi).ceil().max(1.0) as u32;
        let h_px = (height_dips * dpi).ceil().max(1.0) as u32;
        let sky = spec.atmosphere();
        let has_sky_chrome = matches!(
            spec,
            WidgetChipSpec::Prayer { .. }
                | WidgetChipSpec::Clock { .. }
                | WidgetChipSpec::Weather { .. }
        );
        let system_colors = has_sky_chrome
            .then(crate::platform::win32::forced_window_colors)
            .flatten();
        let forced_colors = system_colors.is_some();
        let dark_sky = is_dark || card_style.surface.background == SurfaceBackground::TrueBlack;
        let atmosphere = sky
            .filter(|scene| {
                chrome != ChipChrome::Bare
                    && !forced_colors
                    && (matches!(scene, SurfaceAtmosphere::Prayer(_))
                        || card_style.surface.background != SurfaceBackground::None)
            })
            .map(|scene| (scene, scene.palette(dark_sky)));
        let surface_ink = system_colors
            .map(|(ink, _)| ink)
            .or_else(|| atmosphere.map(|_| SurfaceAtmosphere::ink(dark_sky)));
        let fg_p = color_rgba(
            pal.text_primary.0,
            pal.text_primary.1,
            pal.text_primary.2,
            0.98,
        );
        let fg_s = color_rgba(
            pal.text_secondary.0,
            pal.text_secondary.1,
            pal.text_secondary.2,
            0.90,
        );
        let opaque_ink = surface_ink.map(|(r, g, b)| color_rgba(r, g, b, 1.0));
        let fg_p = opaque_ink.unwrap_or(fg_p);
        let fg_s = opaque_ink.unwrap_or(fg_s);
        let track_c = if is_dark {
            color_rgba(0xff, 0xff, 0xff, 0.14)
        } else {
            color_rgba(0x18, 0x18, 0x1b, 0.14)
        };

        // Integer typography scale (`9, 10, 11, 12, 13, 15, 16, 18` DIP) for sharp pixel hinting.
        // Names are the real scaled size; legacy 12.5/11.5/10.5/9.5 aliases were removed.
        // Formats come from the engine cache; a redraw only AddRefs them.
        let fmt_18_b_l = self.cached_text_format(design::fonts::scaled_size(18.0), true, 1)?;
        let fmt_15_b_l = self.cached_text_format(design::fonts::scaled_size(15.0), true, 1)?;
        let fmt_14_b_c = self.cached_text_format(design::fonts::scaled_size(14.0), true, 0)?;
        let fmt_14_b_l = self.cached_text_format(design::fonts::scaled_size(14.0), true, 1)?;
        let fmt_13_b_c = self.cached_text_format(design::fonts::scaled_size(13.0), true, 0)?;
        let fmt_13_b_l = self.cached_text_format(design::fonts::scaled_size(13.0), true, 1)?;
        let fmt_12_b_l = self.cached_text_format(design::fonts::scaled_size(12.0), true, 1)?;
        let fmt_11_b_l = self.cached_text_format(design::fonts::scaled_size(11.0), true, 1)?;
        let fmt_11_b_c = self.cached_text_format(design::fonts::scaled_size(11.0), true, 0)?;
        let fmt_11_l = self.cached_text_format(design::fonts::scaled_size(11.0), false, 1)?;
        let fmt_11_b_r = self.cached_text_format(design::fonts::scaled_size(11.0), true, 2)?;
        let fmt_10_b_l = self.cached_text_format(design::fonts::scaled_size(10.0), true, 1)?;
        let fmt_10_l = self.cached_text_format(design::fonts::scaled_size(10.0), false, 1)?;
        let fmt_10_r = self.cached_text_format(design::fonts::scaled_size(10.0), false, 2)?;
        let fmt_10_c = self.cached_text_format(design::fonts::scaled_size(10.0), false, 0)?;
        let fmt_9_l = self.cached_text_format(design::fonts::scaled_size(9.0), false, 1)?;
        let fmt_8_b_c = self.cached_text_format(design::fonts::scaled_size(8.0), true, 0)?;

        let tnum_typo = self.tnum_typo.clone();
        let stroke = self.round_stroke.clone();

        let div_c = color_rgba(pal.border_rgb.0, pal.border_rgb.1, pal.border_rgb.2, 0.85);
        let surf_sel_c = if is_dark {
            color_rgba(0xff, 0xff, 0xff, 0.08)
        } else {
            color_rgba(0x00, 0x00, 0x00, 0.05)
        };

        self.draw_surface(w_px, h_px, |dc, _w, _h| unsafe {
            let p_brush = dc.CreateSolidColorBrush(&fg_p, None)?;
            let s_brush = dc.CreateSolidColorBrush(&fg_s, None)?;
            let tr_brush = dc.CreateSolidColorBrush(&track_c, None)?;
            let div_brush = dc.CreateSolidColorBrush(&div_c, None)?;
            let surf_sel_b = dc.CreateSolidColorBrush(&surf_sel_c, None)?;
            let _prev = set_dpi_transform(dc, dpi);

            let active_sub = match interaction {
                WidgetInteraction::Idle => None,
                WidgetInteraction::Hovered(s) | WidgetInteraction::Pressed(s) => s,
            };
            let cy = height_dips * 0.5;
            let draw_card = |border: Option<Rgb>| {
                draw_chip_card(
                    &card_style,
                    dc,
                    width_dips,
                    height_dips,
                    is_dark,
                    None,
                    interaction,
                    border,
                    border_width_dips,
                )
            };
            let draw_glyph = |glyph: &str, r: D2D_RECT_F, sz: f32, col: Rgb, a: f32| {
                let (col, alpha) = system_colors.map_or((col, a), |(ink, _)| (ink, 1.0));
                draw_fluent_str_d2d(self, dc, glyph, r, sz, col, alpha)
            };
            let draw_brand = |id: &str, r: D2D_RECT_F, col: Rgb| {
                design::brand_paths::draw_brand_logo(&self.d2d_factory, dc, id, r, col, 0.98)
            };
            let measure_text_w = |text: &str, fmt: &IDWriteTextFormat| -> f32 {
                if text.is_empty() {
                    return 0.0;
                }
                let wtxt: Vec<u16> = text.encode_utf16().collect();
                if let Ok(layout) = self
                    .dwrite_factory
                    .CreateTextLayout(&wtxt, fmt, 400.0, height_dips.max(16.0))
                {
                    let _ = layout.SetTypography(
                        &tnum_typo,
                        windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: wtxt.len() as u32,
                        },
                    );
                    let mut m = DWRITE_TEXT_METRICS::default();
                    if layout.GetMetrics(&mut m).is_ok() {
                        return m.widthIncludingTrailingWhitespace.ceil();
                    }
                }
                text.len() as f32 * 7.5
            };
            let draw_text =
                |text: &str,
                 fmt: &IDWriteTextFormat,
                 rect: D2D_RECT_F,
                 brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush| {
                    if text.is_empty() {
                        return;
                    }
                    let wtxt: Vec<u16> = text.encode_utf16().collect();
                    let max_w = (rect.right - rect.left).max(1.0);
                    let max_h = (rect.bottom - rect.top).max(1.0);
                    if let Ok(layout) = self
                        .dwrite_factory
                        .CreateTextLayout(&wtxt, fmt, max_w, max_h)
                    {
                        let trimming = DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        };
                        if let Ok(sign) = self.dwrite_factory.CreateEllipsisTrimmingSign(fmt) {
                            let _ = layout.SetTrimming(&trimming, Some(&sign));
                        }
                        let _ = layout.SetTypography(
                            &tnum_typo,
                            windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_RANGE {
                                startPosition: 0,
                                length: wtxt.len() as u32,
                            },
                        );
                        dc.DrawTextLayout(
                            Vector2 {
                                X: rect.left,
                                Y: rect.top,
                            },
                            &layout,
                            brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                };
            let draw_vdiv = |x: f32, h: f32| {
                let top = cy - h * 0.5;
                dc.FillRectangle(&rect(x, top, x + 1.0, top + h), &div_brush);
            };
            let draw_chip_ratio = |ratio: f32, color: Rgb| -> Result<()> {
                let w = width_dips - 16.0;
                if w <= 2.0 {
                    return Ok(());
                }
                draw_bar(
                    dc,
                    8.0,
                    height_dips - 5.0,
                    w,
                    2.5,
                    1.25,
                    ratio,
                    1.5,
                    &tr_brush,
                    color,
                    0.94,
                )
            };
            // `Simple` and `Custom` chips share the subtle accent-tinted icon well and 2-line layout.
            struct TwoLine<'a> {
                icon: &'a WidgetIcon,
                color: Rgb,
                primary: &'a str,
                secondary: &'a str,
                ratio: Option<f32>,
                primary_format: &'a IDWriteTextFormat,
                secondary_format: &'a IDWriteTextFormat,
            }
            let draw_two_line_chip = |chip: TwoLine<'_>| -> Result<()> {
                draw_card(border_rgb)?;
                let well_sz = 24.0_f32.min(height_dips - 10.0).max(18.0);
                let well_l = 8.0;
                let well_t = cy - well_sz * 0.5;
                let well_b = dc.CreateSolidColorBrush(
                    &color_rgba(
                        chip.color.0,
                        chip.color.1,
                        chip.color.2,
                        if is_dark { 0.16 } else { 0.12 },
                    ),
                    None,
                )?;
                dc.FillRoundedRectangle(
                    &rrect(well_l, well_t, well_l + well_sz, well_t + well_sz, 7.0),
                    &well_b,
                );
                draw_chip_icon(
                    self,
                    &self.d2d_factory,
                    dc,
                    chip.icon,
                    well_l + well_sz * 0.5,
                    cy,
                    13.5,
                    chip.color,
                )?;
                let tx = well_l + well_sz + 7.0;
                let mid = height_dips * 0.50;
                draw_text(
                    chip.primary,
                    chip.primary_format,
                    rect(tx, (mid - 13.5).max(2.0), width_dips - 8.0, mid + 1.0),
                    &p_brush,
                );
                draw_text(
                    chip.secondary,
                    chip.secondary_format,
                    rect(
                        tx,
                        mid - 0.5,
                        width_dips - 8.0,
                        (mid + 13.0).min(height_dips - 4.0),
                    ),
                    &s_brush,
                );
                if let Some(ratio) = chip.ratio {
                    draw_chip_ratio(ratio, chip.color)?;
                }
                Ok(())
            };

            // AI usage content without its card. `width_dips` is the layout width,
            // which exceeds the card's while a collapsible chip is opening.
            let draw_ai_body = |width_dips: f32| -> Result<()> {
                match spec {
                WidgetChipSpec::AiDual {
                    provider_id,
                    brand_color,
                    rows,
                    percent,
                    account_badge,
                    ..
                } => {
                    draw_brand(provider_id, rect(10.0, cy - 8.0, 26.0, cy + 8.0), brand_color.unwrap_or(pal.text_primary))?;
                    // Several Claude accounts: the shown one's initial sits on the logo's corner.
                    if let Some(initial) = account_badge {
                        let tone = brand_color.unwrap_or(pal.text_primary);
                        let badge_b = dc.CreateSolidColorBrush(&color_rgba(tone.0, tone.1, tone.2, 1.0), None)?;
                        let ring_b = dc.CreateSolidColorBrush(&color_rgba(0xff, 0xff, 0xff, 0.95), None)?;
                        let badge = rrect(19.0, cy + 1.0, 30.0, cy + 11.0, 3.0);
                        dc.FillRoundedRectangle(&badge, &badge_b);
                        draw_text(initial, &fmt_8_b_c, rect(19.0, cy + 1.0, 30.0, cy + 11.0), &ring_b);
                    }
                    draw_vdiv(32.0, 18.0);
                    let rx = 38.0;
                    let (lbl_r, bl, bw, reset_span) = {
                        // Reserve room for the longest measured localised label.
                        let label_font = design::fonts::scaled_size(10.0);
                        let label_w = rows
                            .iter()
                            .map(|(lbl, _, _, _)| {
                                crate::ui::menu::estimate_text_width_dips(lbl, label_font)
                            })
                            .fold(0.0_f32, f32::max)
                            + 2.0;
                        ai_dual_row_geometry_with_label(width_dips, label_w)
                    };
                    let muted_tr = dc.CreateSolidColorBrush(
                        &if is_dark {
                            color_rgba(0x7c, 0x86, 0x98, 0.35)
                        } else {
                            color_rgba(pal.text_secondary.0, pal.text_secondary.1, pal.text_secondary.2, 0.28)
                        },
                        None,
                    )?;
                    let n = rows.len().max(1);
                    let (row_h, row_gap) = (13.0_f32, 2.0_f32);
                    let start_y = cy - (n as f32 * row_h + (n.saturating_sub(1) as f32) * row_gap) * 0.5;
                    for (idx, (lbl, used, bar_col, reset_txt)) in rows.iter().enumerate() {
                        let y1 = start_y + idx as f32 * (row_h + row_gap);
                        let y2 = y1 + row_h;
                        draw_text(lbl, &fmt_10_b_l, rect(rx, y1, lbl_r, y2), &s_brush);
                        if bw >= 4.0 {
                            if let Some(used) = used {
                                draw_bar(dc, bl, (y1 + y2) * 0.5 - 2.0, bw, 4.0, 2.0, percent.bar_ratio(*used), 1.0, &muted_tr, *bar_col, 0.98)?;
                            } else {
                                draw_text("—", &fmt_10_l, rect(bl, y1, bl + bw, y2), &s_brush);
                            }
                        }
                        let mut reset_l_min = 0.0_f32;
                        // Only where the chip was widened for it, so the reset time keeps its room.
                        let pct_l = bl + bw + 4.0;
                        let pct_w = ai_dual_percent_dips();
                        let pct_fits = reset_span
                            .is_none_or(|(_, rr)| rr - (pct_l + pct_w) >= 34.0);
                        if pct_fits && let Some(value) = used.and_then(|used| percent.percent(used)) {
                            reset_l_min = pct_l + pct_w;
                            draw_text(&crate::widgets::format_percent(value), &fmt_10_l, rect(pct_l, y1, reset_l_min, y2), &s_brush);
                        }
                        if let Some((rl, rr)) = reset_span {
                            draw_text(reset_txt, &fmt_10_r, rect(rl.max(reset_l_min), y1, rr, y2), &p_brush);
                        }
                    }
                }
                WidgetChipSpec::AiOpenCode { columns } => {
                    let brand_col = crate::widgets::ai_provider_color_for_theme("aiusage_opencode", is_dark);
                    draw_brand("aiusage_opencode", rect(10.0, cy - 8.0, 26.0, cy + 8.0), brand_col)?;
                    draw_vdiv(32.0, 18.0);
                    let (start_x, col_gap) = (39.0, 7.0);
                    let col_w = ai_opencode_column_width(width_dips);
                    let top_y = cy - 28.0_f32.min(height_dips - 6.0) * 0.5;
                    for (ci, (lbl, pct_txt, used, bar_col, reset_txt)) in columns.iter().take(3).enumerate() {
                        let cx_l = start_x + ci as f32 * (col_w + col_gap);
                        let lbl_r = cx_l + col_w * 0.45;
                        let pct_l = (lbl_r + 1.0).min(cx_l + col_w);
                        draw_text(lbl, &fmt_10_l, rect(cx_l, top_y, lbl_r, top_y + 12.0), &s_brush);
                        draw_text(pct_txt, &fmt_11_b_r, rect(pct_l, top_y, cx_l + col_w, top_y + 12.0), &p_brush);
                        let by = top_y + 13.5;
                        if let Some(used) = used {
                            draw_bar(dc, cx_l, by, col_w, 3.0, 1.5, design::remaining_quota_ratio(*used), 1.0, &tr_brush, *bar_col, 0.98)?;
                        }
                        draw_text(reset_txt, &fmt_9_l, rect(cx_l, by + 4.0, cx_l + col_w, (by + 15.0).min(height_dips - 2.0)), &s_brush);
                    }
                }
                WidgetChipSpec::AiCopilot {
                    value_text,
                    meta_text,
                    used,
                    bar_color,
                } => {
                    let brand_col = crate::widgets::ai_provider_color_for_theme("aiusage_copilot", is_dark);
                    draw_brand("aiusage_copilot", rect(10.0, cy - 8.0, 26.0, cy + 8.0), brand_col)?;
                    draw_vdiv(32.0, 18.0);
                    let tx = 39.0;
                    if let Some(used) = used {
                        let (content_r, bw, reset_span) = ai_copilot_geometry(width_dips);
                        let mid = height_dips * 0.50;
                        draw_text(
                            value_text,
                            &fmt_11_b_l,
                            rect(tx, (mid - 12.5).max(2.0), content_r, mid + 1.0),
                            &p_brush,
                        );
                        draw_bar(
                            dc,
                            tx,
                            (mid + 3.5).min(height_dips - 6.0),
                            bw,
                            4.0,
                            2.0,
                            design::remaining_quota_ratio(*used),
                            1.0,
                            &tr_brush,
                            *bar_color,
                            0.98,
                        )?;
                        if let Some((rl, rr)) = reset_span
                            && !meta_text.is_empty()
                        {
                            draw_text(
                                meta_text,
                                &fmt_10_r,
                                rect(rl, 0.0, rr, height_dips),
                                &p_brush,
                            );
                        }
                    } else {
                        let status = if meta_text.is_empty() { value_text.as_str() } else { meta_text.as_str() };
                        let avail_w = (width_dips - tx - 8.0).max(24.0);
                        let status_fmt = if measure_text_w(status, &fmt_11_l) <= avail_w {
                            &fmt_11_l
                        } else if measure_text_w(status, &fmt_10_l) <= avail_w {
                            &fmt_10_l
                        } else {
                            &fmt_9_l
                        };
                        draw_text(status, status_fmt, rect(tx, 0.0, width_dips - 8.0, height_dips), &s_brush);
                    }
                }
                WidgetChipSpec::AiBalance {
                    credit_ratio,
                    provider_id,
                    name,
                    brand_color,
                    value_text,
                } => {
                    draw_brand(provider_id, rect(10.0, cy - 8.0, 26.0, cy + 8.0), *brand_color)?;
                    draw_vdiv(32.0, 18.0);
                    let tx = 39.0;
                    let mid = height_dips * 0.49;
                    draw_text(name, &fmt_10_b_l, rect(tx, (mid - 13.0).max(2.0), width_dips - 8.0, mid), &s_brush);
                    draw_text(value_text, &fmt_12_b_l, rect(tx, mid - 0.5, width_dips - 8.0, (mid + 14.0).min(height_dips - 4.0)), &p_brush);
                    if let Some(credit_ratio) = *credit_ratio
                    {
                        draw_chip_ratio(credit_ratio, *brand_color)?;
                    }
                }
                _ => {}
                }
                Ok(())
            };
            // Runs `draw` clipped to `left..right` at `opacity`.
            let in_layer = |left: f32,
                            right: f32,
                            opacity: f32,
                            draw: &dyn Fn() -> Result<()>|
             -> Result<()> {
                if opacity <= 0.0 || right <= left {
                    return Ok(());
                }
                let layer = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rect(left, 0.0, right, height_dips),
                    geometricMask: std::mem::ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: opacity.min(1.0),
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                dc.PushLayer(&layer, None);
                let drawn = draw();
                dc.PopLayer();
                drawn
            };

            // A collapsed media chip is its card and artwork; the sound wave is
            // made of compositor nodes and the rest of the chip is not drawn.
            let media_summary = collapse.is_some() && matches!(spec, WidgetChipSpec::Media { .. });
            if let Some(collapse) = collapse.filter(|_| !media_summary) {
                draw_card(border_rgb)?;
                let full = || draw_ai_body(collapse.full_width_dips);
                let summary = || -> Result<()> {
                    let tx = 39.0;
                    let right = width_dips - 6.0;
                    if collapse.caption.is_empty() {
                        draw_text(collapse.value, &fmt_12_b_l, rect(tx, 0.0, right, height_dips), &p_brush);
                    } else {
                        let mid = height_dips * 0.49;
                        draw_text(collapse.caption, &fmt_10_b_l, rect(tx, (mid - 13.0).max(2.0), right, mid), &s_brush);
                        draw_text(collapse.value, &fmt_12_b_l, rect(tx, mid - 0.5, right, (mid + 14.0).min(height_dips - 2.0)), &p_brush);
                    }
                    Ok(())
                };
                // Logo and divider sit at the same place in both states.
                let text_left = 33.0_f32;
                in_layer(0.0, text_left.min(width_dips), 1.0, &full)?;
                // The summary is gone by half way; the full rows fade in behind it.
                in_layer(text_left, width_dips - 2.0, (collapse.progress - 0.25) / 0.75, &full)?;
                in_layer(text_left, width_dips, 1.0 - collapse.progress * 2.0, &summary)?;
                return Ok(());
            }

            if has_sky_chrome && chrome != ChipChrome::Bare {
                draw_card(border_rgb)?;
                let radius = match chrome {
                    ChipChrome::FrostedPill => height_dips.min(width_dips) * 0.5,
                    ChipChrome::Glass => GLASS_CHIP_RADIUS_DIPS.min(height_dips * 0.5),
                    _ => card_style.radius(height_dips),
                };
                let bounds = rrect(1.0, 1.0, width_dips - 1.0, height_dips - 1.0, radius);
                if let Some((_, (r, g, b))) = system_colors {
                    let brush = dc.CreateSolidColorBrush(&color_rgba(r, g, b, 1.0), None)?;
                    dc.FillRoundedRectangle(&bounds, &brush);
                }
                if let Some((scene, sky)) = atmosphere {
                    let tint = if card_style.surface.background == SurfaceBackground::TrueBlack {
                        Some(((0, 0, 0), 1.0))
                    } else if matches!(scene, SurfaceAtmosphere::Prayer(_)) {
                        None
                    } else {
                        // Glass and frosted shell chrome can be translucent even when the
                        // widget requests a solid surface. Keep its ink readable on wallpaper.
                        match card_style.surface.background {
                            SurfaceBackground::Solid
                                if chrome == ChipChrome::Card
                                    && card_style.surface.opacity >= 1.0 =>
                            {
                                None
                            }
                            _ => Some((
                                SurfaceAtmosphere::glass_base(dark_sky),
                                SurfaceAtmosphere::GLASS_BASE_ALPHA,
                            )),
                        }
                    };
                    if let Some(((r, g, b), alpha)) = tint {
                        let brush = dc.CreateSolidColorBrush(&color_rgba(r, g, b, alpha), None)?;
                        dc.FillRoundedRectangle(&bounds, &brush);
                    }
                    draw_atmospheric_chip_backdrop(dc, (width_dips, height_dips), radius, sky, dark_sky, interaction, border_rgb)?;
                }
            } else if has_sky_chrome
                && !matches!(spec, WidgetChipSpec::Prayer { .. })
                && width_dips < 180.0
            {
                draw_card(None)?;
            }
            let reserve_motif = |content_end: f32| -> Result<f32> {
                if let Some((scene, sky)) = atmosphere
                    && chip_motif_fits(width_dips, content_end, chrome)
                    && height_dips >= 22.0
                {
                    dc.PushAxisAlignedClip(
                        &rect(0.0, 0.0, width_dips, height_dips),
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                    let motif = draw_atmosphere_motif(
                        &self.d2d_factory,
                        dc,
                        width_dips - 15.0,
                        cy,
                        scene,
                        sky,
                        dark_sky,
                        0.22,
                    );
                    dc.PopAxisAlignedClip();
                    motif?;
                    Ok(width_dips - 28.0)
                } else {
                    Ok(width_dips)
                }
            };
            match spec {
                WidgetChipSpec::Clock {
                    time,
                    date,
                    weekday,
                    ..
                } => {
                    let is_island_bare = chrome == ChipChrome::Bare && width_dips >= 180.0;

                    let show_wd = !crate::widgets::clock_weekday_is_redundant(date, weekday);
                    // Layout is measured on the time with every digit as '0', so a
                    // ticking seconds clock keeps one width: otherwise narrow digits
                    // ("11") made room for the sky motif and wide ones took it away,
                    // and the motif blinked in and out from one second to the next.
                    let steady_time: String = time
                        .chars()
                        .map(|c| if c.is_ascii_digit() { '0' } else { c })
                        .collect();
                    let clock_glyph = icons::named_glyph("Clock").unwrap_or("\u{E823}");
                    if is_island_bare {
                        // Minimized Dynamic Island single-row layout: bold time on the left,
                        // right-aligned date on the opposite end so the 440 DIP capsule stays
                        // balanced and leaves clear vertical room above the page dots.
                        draw_glyph(
                            clock_glyph,
                            rect(6.0, cy - 7.5, 21.0, cy + 7.5),
                            13.5,
                            pal.text_secondary,
                            0.78,
                        )?;
                        let time_r = if date.is_empty() {
                            width_dips - 6.0
                        } else {
                            (width_dips * 0.52).max(96.0)
                        };
                        draw_text(
                            time,
                            &fmt_15_b_l,
                            rect(26.0, 0.0, time_r, height_dips),
                            &p_brush,
                        );
                        if !date.is_empty() {
                            let fmt_date_r = self.cached_text_format(
                                design::fonts::scaled_size(11.5),
                                false,
                                2,
                            )?;
                            let date_label = if show_wd && !weekday.is_empty() {
                                format!("{weekday}, {date}")
                            } else {
                                date.clone()
                            };
                            draw_text(
                                &date_label,
                                &fmt_date_r,
                                rect((width_dips * 0.45).max(80.0), 0.0, width_dips - 6.0, height_dips),
                                &s_brush,
                            );
                        }
                    } else {
                    let clock_icon_col = surface_ink.unwrap_or(pal.text_secondary);
                    let below = crate::widgets::chip_clock_below()
                        || (!date.is_empty() && width_dips < 126.0);
                    if date.is_empty() {
                        // Hidden date style: centered clock icon + crisp tabular time.
                        let time_w = measure_text_w(&steady_time, &fmt_15_b_l);
                        let width_dips = reserve_motif(26.0 + time_w)?;
                        let start_x = ((width_dips - (18.0 + time_w)) * 0.5).max(8.0);
                        draw_glyph(
                            clock_glyph,
                            rect(start_x, cy - 8.0, start_x + 15.0, cy + 8.0),
                            14.0,
                            clock_icon_col,
                            0.90,
                        )?;
                        draw_text(
                            time,
                            &fmt_15_b_l,
                            rect(start_x + 18.0, 0.0, width_dips - 6.0, height_dips),
                            &p_brush,
                        );
                    } else if below {
                        // Stacked Below layout (explicit setting or narrow compact chip).
                        let mid = height_dips * 0.54;
                        let sub_line = if show_wd {
                            format!("{date} · {weekday}")
                        } else {
                            date.clone()
                        };
                        let show_icon = width_dips >= 106.0;
                        let text_width = measure_text_w(&steady_time, &fmt_14_b_l)
                            .max(measure_text_w(&sub_line, &fmt_10_l));
                        let width_dips = reserve_motif(29.0 + text_width)?;
                        let (l, r, t_fmt, s_fmt) = if show_icon {
                            draw_glyph(
                                clock_glyph,
                                rect(9.0, cy - 8.0, 24.0, cy + 8.0),
                                14.0,
                                clock_icon_col,
                                0.88,
                            )?;
                            (29.0, width_dips - 8.0, &fmt_14_b_l, &fmt_10_l)
                        } else {
                            (6.0, width_dips - 6.0, &fmt_14_b_c, &fmt_10_c)
                        };
                        draw_text(time, t_fmt, rect(l, (mid - 15.5).max(2.0), r, mid + 1.0), &p_brush);
                        draw_text(
                            &sub_line,
                            s_fmt,
                            rect(l, mid - 0.5, r, (mid + 13.0).min(height_dips - 2.0)),
                            &s_brush,
                        );
                    } else {
                        // Beside layout: dynamically measured time column + 1px divider + date/weekday.
                        draw_glyph(
                            clock_glyph,
                            rect(9.0, cy - 8.0, 24.0, cy + 8.0),
                            14.0,
                            clock_icon_col,
                            0.90,
                        )?;
                        let time_fmt = if time.len() > 6 && width_dips < 168.0 {
                            &fmt_13_b_l
                        } else {
                            &fmt_15_b_l
                        };
                        let measured = measure_text_w(&steady_time, time_fmt)
                            .clamp(40.0, (width_dips - 86.0).max(46.0));
                        let time_r = 28.0 + measured + 2.0;
                        draw_text(time, time_fmt, rect(28.0, 0.0, time_r, height_dips), &p_brush);
                        let div_x = time_r + 5.0;
                        draw_vdiv(div_x, 18.0);
                        let dx = div_x + 7.0;
                        let weekday_width = if show_wd { measure_text_w(weekday, &fmt_10_l) } else { 0.0 };
                        let label_w = measure_text_w(date, &fmt_11_b_l).max(weekday_width);
                        let width_dips = reserve_motif(dx + label_w)?;
                        let mid = height_dips * 0.51;
                        if show_wd {
                            draw_text(
                                date,
                                &fmt_11_b_l,
                                rect(dx, (mid - 13.5).max(2.0), width_dips - 8.0, mid + 1.0),
                                &p_brush,
                            );
                            draw_text(
                                weekday,
                                &fmt_10_l,
                                rect(
                                    dx,
                                    mid - 0.5,
                                    width_dips - 8.0,
                                    (mid + 13.0).min(height_dips - 2.0),
                                ),
                                &s_brush,
                            );
                        } else {
                            draw_text(
                                date,
                                &fmt_11_b_l,
                                rect(dx, 0.0, width_dips - 8.0, height_dips),
                                &p_brush,
                            );
                        }
                    }
                    }
                }
                WidgetChipSpec::Weather {
                    available,
                    icon_color,
                    kind,
                    temp,
                    place,
                    condition,
                    today_range,
                    ..
                } => {
                    if !*available {
                        let txt_w = measure_text_w(condition, &fmt_11_l);
                        let total = (18.0 + txt_w).min(width_dips - 16.0);
                        let sx = ((width_dips - total) * 0.5).max(8.0);
                        draw_glyph(
                            "\u{E753}",
                            rect(sx, cy - 8.0, sx + 15.0, cy + 8.0),
                            14.0,
                            pal.text_secondary,
                            0.75,
                        )?;
                        draw_text(
                            condition,
                            &fmt_11_l,
                            rect(sx + 19.0, 0.0, width_dips - 8.0, height_dips),
                            &s_brush,
                        );
                    } else {
                        // 5-state semantic tinted icon well + crisp temp + Place/Condition + optional Hi/Lo.
                        let glyph = match kind {
                            crate::widgets::WeatherKind::Storm => "\u{E945}",
                            crate::widgets::WeatherKind::Snow => "\u{E9CA}",
                            crate::widgets::WeatherKind::Rain => "\u{EB42}",
                            crate::widgets::WeatherKind::Cloudy => "\u{E753}",
                            crate::widgets::WeatherKind::Clear if sky.is_some_and(SurfaceAtmosphere::is_clear_night) && chrome != ChipChrome::Bare => "\u{E708}",
                            crate::widgets::WeatherKind::Clear => "\u{E706}",
                        };
                        if chrome == ChipChrome::Bare && width_dips >= 180.0 {
                            // Minimized Dynamic Island single-row layout: colored icon + bold temp
                            // + single-line city/condition on the left, Hi/Lo range right-aligned.
                            draw_glyph(
                                glyph,
                                rect(6.0, cy - 9.0, 24.0, cy + 9.0),
                                16.0,
                                *icon_color,
                                0.98,
                            )?;
                            let temp_l = 28.0;
                            let temp_w = measure_text_w(temp, &fmt_15_b_l).clamp(28.0, 56.0);
                            draw_text(
                                temp,
                                &fmt_15_b_l,
                                rect(temp_l, 0.0, temp_l + temp_w + 2.0, height_dips),
                                &p_brush,
                            );
                            let range_str = today_range.as_deref().map(|range| {
                                let mut parts = range.split('/');
                                let hi = parts.next().map(str::trim).unwrap_or("");
                                let lo = parts.next().map(str::trim).unwrap_or("");
                                if !hi.is_empty() && !lo.is_empty() {
                                    format!("↑{hi}  ↓{lo}")
                                } else {
                                    range.to_owned()
                                }
                            });
                            let range_w = range_str
                                .as_deref()
                                .map(|s| measure_text_w(s, &fmt_11_b_r).clamp(44.0, 96.0))
                                .unwrap_or(0.0);
                            let info_l = temp_l + temp_w + 8.0;
                            let info_r = if range_w > 0.0 {
                                (width_dips - range_w - 14.0).max(info_l + 24.0)
                            } else {
                                width_dips - 6.0
                            };
                            let summary = if place.is_empty() {
                                condition.clone()
                            } else if condition.is_empty() {
                                place.clone()
                            } else {
                                format!("{place} · {condition}")
                            };
                            draw_text(
                                &summary,
                                &fmt_11_l,
                                rect(info_l, 0.0, info_r, height_dips),
                                &s_brush,
                            );
                            if let Some(ref rtxt) = range_str {
                                draw_text(
                                    rtxt,
                                    &fmt_11_b_r,
                                    rect(
                                        (width_dips - range_w - 8.0).max(info_r + 4.0),
                                        0.0,
                                        width_dips - 6.0,
                                        height_dips,
                                    ),
                                    &s_brush,
                                );
                            }
                        } else {
                        let weather_col = if dark_sky != is_dark {
                            crate::widgets::weather_icon_color(*kind, dark_sky)
                        } else {
                            *icon_color
                        };
                        let well_sz = 26.0_f32.min(height_dips - 8.0).max(20.0);
                        let well_l = 8.0;
                        let well_t = cy - well_sz * 0.5;
                        let well_rect = rect(well_l, well_t, well_l + well_sz, well_t + well_sz);
                        let well_b = dc.CreateSolidColorBrush(
                            &color_rgba(
                                weather_col.0,
                                weather_col.1,
                                weather_col.2,
                                if dark_sky { 0.18 } else { 0.13 },
                            ),
                            None,
                        )?;
                        dc.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: well_rect,
                                radiusX: 7.0,
                                radiusY: 7.0,
                            },
                            &well_b,
                        );
                        draw_glyph(glyph, well_rect, 15.0, weather_col, 0.98)?;
                        let temp_fmt = if weather_show_range(width_dips) {
                            &fmt_18_b_l
                        } else {
                            &fmt_15_b_l
                        };
                        let temp_l = well_l + well_sz + 6.0;
                        let temp_w = measure_text_w(temp, temp_fmt).clamp(32.0, 50.0);
                        draw_text(
                            temp,
                            temp_fmt,
                            rect(temp_l, 0.0, temp_l + temp_w + 2.0, height_dips),
                            &p_brush,
                        );
                        let px = temp_l + temp_w + 5.0;
                        let show_range = today_range.is_some() && weather_show_range(width_dips);
                        let label_w = measure_text_w(place, &fmt_11_b_l).max(measure_text_w(condition, &fmt_10_l));
                        let width_dips = reserve_motif(px + label_w + if show_range { 58.0 } else { 0.0 })?;
                        let pr = if show_range {
                            width_dips - 58.0
                        } else {
                            width_dips - 8.0
                        };
                        let mid = height_dips * 0.50;
                        if pr > px + 18.0 {
                            draw_text(
                                place,
                                &fmt_11_b_l,
                                rect(px, (mid - 13.5).max(2.0), pr, mid + 1.0),
                                &p_brush,
                            );
                            draw_text(
                                condition,
                                &fmt_10_l,
                                rect(px, mid - 0.5, pr, (mid + 13.0).min(height_dips - 2.0)),
                                &s_brush,
                            );
                        }
                        if show_range && let Some(range) = today_range {
                            let sep_x = width_dips - 54.0;
                            draw_vdiv(sep_x, 18.0);
                            let mut parts = range.split('/');
                            let hi = parts.next().map(str::trim).unwrap_or("");
                            let lo = parts.next().map(str::trim).unwrap_or("");
                            if !hi.is_empty() && !lo.is_empty() {
                                draw_text(
                                    &format!("↑{hi}"),
                                    &fmt_10_b_l,
                                    rect(sep_x + 6.0, (mid - 13.0).max(2.0), width_dips - 6.0, mid + 0.5),
                                    &p_brush,
                                );
                                draw_text(
                                    &format!("↓{lo}"),
                                    &fmt_10_l,
                                    rect(
                                        sep_x + 6.0,
                                        mid - 0.5,
                                        width_dips - 6.0,
                                        (mid + 13.0).min(height_dips - 2.0),
                                    ),
                                    &s_brush,
                                );
                            } else {
                                draw_text(
                                    range,
                                    &fmt_10_b_l,
                                    rect(sep_x + 6.0, 0.0, width_dips - 6.0, height_dips),
                                    &p_brush,
                                );
                            }
                        }
                        }
                    }
                }
                WidgetChipSpec::DayProgress {
                    ratio,
                    percent,
                    unit,
                } => {
                    draw_card(border_rgb)?;
                    // Dawn (amber) -> Day (sky blue) -> Dusk (violet) semantic ring + 2-line stack.
                    let clamped = ratio.clamp(0.0, 1.0);
                    let ring_col = if clamped < 0.30 {
                        if is_dark { (0xf5, 0x9e, 0x0b) } else { (0xd9, 0x77, 0x06) }
                    } else if clamped < 0.75 {
                        pal.widget_blue
                    } else if is_dark {
                        (0xa7, 0x8b, 0xfa)
                    } else {
                        (0x7c, 0x3a, 0xed)
                    };
                    draw_arc_ring(
                        &self.d2d_factory,
                        dc,
                        20.0,
                        cy,
                        9.5_f32.min(height_dips * 0.30),
                        clamped,
                        2.8,
                        &tr_brush,
                        ring_col,
                        1.0,
                        &stroke,
                    )?;
                    let mid = height_dips * 0.50;
                    draw_text(
                        percent,
                        &fmt_12_b_l,
                        rect(36.0, (mid - 13.5).max(2.0), width_dips - 8.0, mid + 1.0),
                        &p_brush,
                    );
                    draw_text(
                        unit,
                        &fmt_10_l,
                        rect(36.0, mid - 0.5, width_dips - 8.0, (mid + 12.5).min(height_dips - 2.0)),
                        &s_brush,
                    );
                }
                WidgetChipSpec::Timed {
                    is_focus,
                    running,
                    text,
                } => {
                    draw_card(border_rgb)?;
                    let is_stopwatch = !*is_focus && text.contains('.');
                    let is_countdown = !*is_focus && !is_stopwatch;
                    let btn_sz = TIMED_CHIP_BUTTON_MAX_DIPS.min(height_dips - 8.0).max(20.0);
                    let btn_l = width_dips - btn_sz - TIMED_CHIP_BUTTON_INSET_DIPS;
                    let btn_t = cy - btn_sz * 0.5;
                    let (btn_tint, btn_active_fg) = if *is_focus {
                        let (is_break, ratio) = crate::widgets::chip_focus_hint();
                        let ring_col = if is_break {
                            if is_dark { (0x34, 0xd3, 0x99) } else { (0x05, 0x96, 0x69) }
                        } else if is_dark {
                            (0x8b, 0x5c, 0xf6)
                        } else {
                            (0x7c, 0x3a, 0xed)
                        };
                        let glyph = if is_break { "\u{E708}" } else { "\u{E7C8}" };
                        // 20px circular progress ring enclosing Focus/Break glyph.
                        let rx = 19.0;
                        draw_arc_ring(
                            &self.d2d_factory,
                            dc,
                            rx,
                            cy,
                            9.0_f32.min(height_dips * 0.29),
                            ratio,
                            2.2,
                            &tr_brush,
                            ring_col,
                            0.96,
                            &stroke,
                        )?;
                        draw_glyph(
                            glyph,
                            rect(rx - 6.0, cy - 6.0, rx + 6.0, cy + 6.0),
                            10.0,
                            if *running { ring_col } else { pal.text_secondary },
                            0.96,
                        )?;
                        let time_fmt = if text.len() > 5 { &fmt_11_b_l } else { &fmt_13_b_l };
                        draw_text(text, time_fmt, rect(34.0, 0.0, btn_l - 4.0, height_dips), &p_brush);
                        (ring_col, ring_col)
                    } else if is_stopwatch {
                        let em = if is_dark { (0x34, 0xd3, 0x99) } else { (0x05, 0x96, 0x69) };
                        draw_glyph(
                            "\u{E916}",
                            rect(8.0, cy - 8.0, 24.0, cy + 8.0),
                            14.5,
                            if *running { em } else { pal.text_secondary },
                            0.95,
                        )?;
                        if *running {
                            let dot_b =
                                dc.CreateSolidColorBrush(&color_rgba(em.0, em.1, em.2, 0.96), None)?;
                            dc.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2 { X: 25.0, Y: cy - 6.0 },
                                    radiusX: 2.3,
                                    radiusY: 2.3,
                                },
                                &dot_b,
                            );
                        }
                        let (mm_ss, cs) = text.split_once('.').unwrap_or((text, ""));
                        let left = STOPWATCH_TEXT_LEFT_DIPS;
                        let right = btn_l - STOPWATCH_TEXT_GAP_DIPS;
                        let available = right - left;
                        let main_w = measure_text_w(mm_ss, &fmt_13_b_l);
                        let suffix = format!(".{cs}");
                        if !cs.is_empty() && main_w + 2.0 + measure_text_w(&suffix, &fmt_10_l) <= available {
                            draw_text(
                                mm_ss,
                                &fmt_13_b_l,
                                rect(left, 0.0, left + main_w + 2.0, height_dips),
                                &p_brush,
                            );
                            draw_text(
                                &suffix,
                                &fmt_10_l,
                                rect(left + main_w, 2.0, right, height_dips),
                                &s_brush,
                            );
                        } else {
                            let time_fmt = if main_w + 1.0 <= available {
                                fmt_13_b_l.clone()
                            } else {
                                let compact_w = measure_text_w(mm_ss, &fmt_11_b_l);
                                if compact_w + 1.0 <= available {
                                    fmt_11_b_l.clone()
                                } else {
                                    // Large accessibility fonts still need to fit the seconds.
                                    let max_size = fmt_11_b_l.GetFontSize() * (available - 2.0) / compact_w;
                                    self.cached_text_format((max_size * 2.0).floor() * 0.5, true, 1)?
                                }
                            };
                            draw_text(mm_ss, &time_fmt, rect(left, 0.0, right, height_dips), &p_brush);
                        }
                        (em, em)
                    } else {
                        // Countdown: distinct timer glyph + dynamic font + 2.5px rounded bottom bar.
                        let cd_ratio = crate::widgets::chip_countdown_ratio();
                        let bar_col = if cd_ratio <= 0.10 {
                            pal.danger
                        } else if cd_ratio <= 0.25 {
                            pal.warning
                        } else {
                            pal.accent
                        };
                        draw_glyph(
                            "\u{EA8F}",
                            rect(9.0, cy - 8.5, 25.0, cy + 7.5),
                            14.5,
                            if *running { bar_col } else { pal.text_secondary },
                            0.95,
                        )?;
                        let time_fmt = if text.len() > 5 { &fmt_11_b_l } else { &fmt_13_b_l };
                        draw_text(text, time_fmt, rect(30.0, 0.0, btn_l - 4.0, height_dips - 2.0), &p_brush);
                        if is_countdown {
                            draw_chip_ratio(cd_ratio, bar_col)?;
                        }
                        (bar_col, bar_col)
                    };

                    let btn_rect = rect(btn_l, btn_t, btn_l + btn_sz, btn_t + btn_sz);
                    let btn_rr = D2D1_ROUNDED_RECT {
                        rect: btn_rect,
                        radiusX: 7.0,
                        radiusY: 7.0,
                    };
                    if *running {
                        let fill_b = dc.CreateSolidColorBrush(
                            &color_rgba(btn_tint.0, btn_tint.1, btn_tint.2, if is_dark { 0.22 } else { 0.16 }),
                            None,
                        )?;
                        let stroke_b = dc.CreateSolidColorBrush(
                            &color_rgba(btn_tint.0, btn_tint.1, btn_tint.2, if is_dark { 0.48 } else { 0.42 }),
                            None,
                        )?;
                        dc.FillRoundedRectangle(&btn_rr, &fill_b);
                        dc.DrawRoundedRectangle(&btn_rr, &stroke_b, 1.0, None);
                    } else if active_sub == Some(1) {
                        let hb = dc.CreateSolidColorBrush(
                            &if is_dark {
                                color_rgba(0xff, 0xff, 0xff, 0.14)
                            } else {
                                color_rgba(0x00, 0x00, 0x00, 0.10)
                            },
                            None,
                        )?;
                        dc.FillRoundedRectangle(&btn_rr, &hb);
                    }
                    draw_glyph(
                        if *running { "\u{E769}" } else { "\u{E768}" },
                        btn_rect,
                        11.0,
                        if *running { btn_active_fg } else { pal.text_primary },
                        0.96,
                    )?;
                }
                WidgetChipSpec::SystemStats { columns } => {
                    draw_card(border_rgb)?;
                    if columns.is_empty() {
                        draw_text("—", &fmt_11_b_c, rect(8.0, 0.0, width_dips - 8.0, height_dips), &s_brush);
                    } else {
                        let shown = columns.len().min(crate::widgets::STATS_MAX_COLUMNS);
                        let layout = stats_column_layout(width_dips, shown);
                        let row =
                            stats_row_layout(height_dips, design::fonts::scaled_size(1.0));
                        let label_fmt =
                            self.cached_text_format(row.label_size.max(1.0), false, 1)?;
                        let value_fmt =
                            self.cached_text_format(row.value_size.max(1.0), true, 1)?;
                        let warm_col = if is_dark { pal.warning } else { (0xb4, 0x53, 0x09) };
                        let warm_b = dc.CreateSolidColorBrush(
                            &color_rgba(warm_col.0, warm_col.1, warm_col.2, 0.98),
                            None,
                        )?;
                        let vdiv_h = (height_dips - 12.0).clamp(14.0, 20.0);
                        for (i, col) in columns.iter().take(shown).enumerate() {
                            let cx_l = layout.pad_x
                                + i as f32 * (layout.column_width + layout.gap);
                            if i > 0 {
                                draw_vdiv(cx_l - layout.gap * 0.5, vdiv_h);
                            }
                            draw_text(
                                &col.label,
                                &label_fmt,
                                rect(
                                    cx_l,
                                    row.label_top,
                                    cx_l + layout.column_width,
                                    row.label_bottom,
                                ),
                                &s_brush,
                            );
                            draw_text(
                                &col.value_text,
                                &value_fmt,
                                rect(
                                    cx_l,
                                    row.value_top,
                                    cx_l + layout.column_width,
                                    row.value_bottom,
                                ),
                                if col.warm_text { &warm_b } else { &p_brush },
                            );
                            draw_bar(
                                dc,
                                cx_l,
                                row.bar_y,
                                layout.column_width,
                                row.bar_h,
                                row.bar_h * 0.5,
                                col.ratio,
                                1.5,
                                &tr_brush,
                                col.bar_color,
                                0.96,
                            )?;
                        }
                    }
                }
                WidgetChipSpec::NetSpeed {
                    down,
                    up,
                    down_history,
                    up_history,
                    compact,
                } => {
                    draw_card(border_rgb)?;
                    // Vibrant emerald green for Download (top lane) and pink for Upload (bottom lane).
                    let down_col: (u8, u8, u8) = (0x22, 0xc5, 0x5e);
                    let up_col: (u8, u8, u8) = (0xec, 0x48, 0x99);
                    let rx = if !*compact {
                        let sx = 8.0_f32;
                        let sw = (width_dips * 0.30).clamp(32.0, 44.0);
                        let lane_gap = 2.5_f32;
                        let top_pad = 5.0_f32;
                        let lh = ((height_dips - top_pad * 2.0 - lane_gap) * 0.5).max(8.0);
                        let draw_lane = |samples: &[f32],
                                         ly: f32,
                                         col: (u8, u8, u8)|
                         -> Result<()> {
                            let lane_rr = rrect(sx, ly, sx + sw, ly + lh, 3.0);
                            let lane_bg = dc.CreateSolidColorBrush(
                                &if is_dark {
                                    color_rgba(0xff, 0xff, 0xff, 0.045)
                                } else {
                                    color_rgba(0x00, 0x00, 0x00, 0.04)
                                },
                                None,
                            )?;
                            dc.FillRoundedRectangle(&lane_rr, &lane_bg);

                            if samples.is_empty() {
                                return Ok(());
                            }

                            let pts: Vec<Vector2> = if samples.len() >= 2 {
                                let n = samples.len();
                                samples
                                    .iter()
                                    .enumerate()
                                    .map(|(i, &v)| Vector2 {
                                        X: sx + 1.5 + (i as f32 / (n - 1) as f32) * (sw - 3.0),
                                        Y: (ly + lh - 1.5) - v.clamp(0.0, 1.0) * (lh - 3.5),
                                    })
                                    .collect()
                            } else {
                                let y = (ly + lh - 1.5) - samples[0].clamp(0.0, 1.0) * (lh - 3.5);
                                vec![Vector2 { X: sx + 1.5, Y: y }, Vector2 { X: sx + sw - 1.5, Y: y }]
                            };
                            let build_path = |closed: bool| -> Result<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
                                let path = self.d2d_factory.CreatePathGeometry()?;
                                let sink = path.Open()?;
                                sink.BeginFigure(
                                    pts[0],
                                    if closed {
                                        windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED
                                    } else {
                                        D2D1_FIGURE_BEGIN_HOLLOW
                                    },
                                );
                                for pair in pts.windows(2) {
                                    let (p0, p1) = (pair[0], pair[1]);
                                    let mx = (p0.X + p1.X) * 0.5;
                                    sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                                        point1: Vector2 { X: mx, Y: p0.Y },
                                        point2: Vector2 { X: mx, Y: p1.Y },
                                        point3: p1,
                                    });
                                }
                                if closed {
                                    let tip = *pts.last().unwrap_or(&pts[0]);
                                    sink.AddLine(Vector2 { X: tip.X, Y: ly + lh - 1.5 });
                                    sink.AddLine(Vector2 { X: pts[0].X, Y: ly + lh - 1.5 });
                                    sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
                                } else {
                                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                                }
                                sink.Close()?;
                                Ok(path.into())
                            };

                            let area = build_path(true)?;
                            let area_b = linear_grad_brush(
                                dc,
                                (sx, ly),
                                (sx, ly + lh),
                                &[
                                    (0.0, color_rgba(col.0, col.1, col.2, 0.34)),
                                    (1.0, color_rgba(col.0, col.1, col.2, 0.03)),
                                ],
                            )?;
                            dc.FillGeometry(&area, &area_b, None);

                            let line = build_path(false)?;
                            let line_b = dc.CreateSolidColorBrush(
                                &color_rgba(col.0, col.1, col.2, 0.98),
                                None,
                            )?;
                            dc.DrawGeometry(&line, &line_b, 1.35, Some(&stroke));
                            if let Some(&tip) = pts.last() {
                                dc.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: tip,
                                        radiusX: 1.4,
                                        radiusY: 1.4,
                                    },
                                    &line_b,
                                );
                            }
                            Ok(())
                        };

                        draw_lane(down_history, top_pad, down_col)?;
                        draw_lane(up_history, top_pad + lh + lane_gap, up_col)?;
                        draw_vdiv(sx + sw + 5.5, (height_dips - 12.0).max(16.0));
                        sx + sw + 11.5
                    } else {
                        10.0
                    };

                    let mid = height_dips * 0.5;
                    let unit_x = (width_dips - 34.0).max(rx + 36.0);
                    for (glyph, col, text, y_top, y_bot, num_top, num_bot) in [
                        ("\u{E74B}", down_col, down.as_str(), (mid - 14.0).max(2.0), mid, (mid - 15.0).max(2.0), mid + 1.0),
                        ("\u{E74A}", up_col, up.as_str(), mid, (mid + 14.0).min(height_dips - 2.0), mid - 1.0, (mid + 15.0).min(height_dips - 2.0)),
                    ] {
                        let (num, unit) = text.rsplit_once(' ').unwrap_or((text, ""));
                        draw_glyph(glyph, rect(rx, y_top, rx + 11.0, y_bot), 9.5, col, 0.98)?;
                        draw_text(num, &fmt_11_b_l, rect(rx + 12.5, num_top, unit_x - 2.0, num_bot), &p_brush);
                        draw_text(unit, &fmt_10_l, rect(unit_x, y_top, width_dips - 5.0, num_bot.min(y_bot + 1.0)), &s_brush);
                    }
                }
                WidgetChipSpec::BatteryLiquid {
                    present,
                    percent,
                    charging,
                    wave_phase,
                } => {
                    // Exact reference BatteryWidget.cs horizontal liquid-fill card with scrolling sinusoidal
                    // meniscus wave + -22deg skewed left-to-right charging sheen!
                    if !*present {
                        draw_card(border_rgb)?;
                        let sx = ((width_dips - 36.0) * 0.5).max(8.0);
                        draw_glyph("\u{E83E}", rect(sx, cy - 8.0, sx + 15.0, cy + 8.0), 14.0, pal.text_secondary, 0.90)?;
                        draw_text("AC", &fmt_12_b_l, rect(sx + 18.0, 0.0, width_dips - 6.0, height_dips), &s_brush);
                    } else {
                        let effective_border = if border_rgb.is_none() && *percent <= 25 {
                            Some(pal.danger)
                        } else {
                            border_rgb
                        };
                        draw_card(effective_border)?;

                        let (bx, by) = (4.0_f32, 4.0_f32);
                        let bw = (width_dips - 12.5).max(12.0);
                        let bh = (height_dips - 8.0).max(12.0);
                        let br = (bh * 0.28).min(8.5);
                        let chamber_rr = rrect(bx, by, bx + bw, by + bh, br);
                        let chamber_bg = dc.CreateSolidColorBrush(
                            &if is_dark {
                                color_rgba(0x00, 0x00, 0x00, 0.28)
                            } else {
                                color_rgba(0x18, 0x18, 0x1b, 0.085)
                            },
                            None,
                        )?;
                        dc.FillRoundedRectangle(&chamber_rr, &chamber_bg);

                        // Aurora-aligned palette: (left_col, right_col, glow_col, back_wave_col)
                        let (left_c, right_c, glow_c, back_c) = if *percent <= 25 {
                            ((0xc2_u8, 0x30_u8, 0x42_u8), (0xec, 0x5e, 0x6c), (0xf8, 0x71, 0x71), (0xf4, 0x80, 0x8a))
                        } else if *percent <= 50 {
                            ((0xc0_u8, 0x7e_u8, 0x22_u8), (0xf2, 0xb8, 0x4e), (0xfb, 0xbf, 0x24), (0xf5, 0xc8, 0x70))
                        } else {
                            ((0x1d_u8, 0x94_u8, 0x86_u8), (0x44, 0xd6, 0xb8), (0x2d, 0xd4, 0xbf), (0x60, 0xe2, 0xc8))
                        };

                        // Subtle right-side micro battery terminal nub.
                        let nub_h = (bh * 0.36).round().max(6.0);
                        let nub_y = by + (bh - nub_h) * 0.5;
                        let nub_col = if *percent >= 98 {
                            color_rgba(right_c.0, right_c.1, right_c.2, 0.95)
                        } else if is_dark {
                            color_rgba(0xff, 0xff, 0xff, 0.24)
                        } else {
                            color_rgba(0x18, 0x18, 0x1b, 0.22)
                        };
                        let nub_b = dc.CreateSolidColorBrush(&nub_col, None)?;
                        dc.FillRoundedRectangle(&rrect(bx + bw + 1.6, nub_y, bx + bw + 4.0, nub_y + nub_h, 1.2), &nub_b);

                        // Clip liquid fill, meniscus glow, bubbles, and sheen strictly to the chamber.
                        let edge_x = bx + bw * battery_fill_fraction(*percent);
                        let amp = if *percent <= 4 { 0.0 } else { 2.8_f32.min((edge_x - bx) * 0.30) };

                        let chamber_mask: windows::Win32::Graphics::Direct2D::ID2D1Geometry = self
                            .d2d_factory
                            .CreateRoundedRectangleGeometry(&chamber_rr)?
                            .into();
                        let layer_params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
                            contentBounds: chamber_rr.rect,
                            geometricMask: std::mem::ManuallyDrop::new(Some(chamber_mask)),
                            maskAntialiasMode: windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: 1.0,
                            opacityBrush: std::mem::ManuallyDrop::new(None),
                            layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS1_NONE,
                        };
                        let _layer = DrawingLayer::push(dc, layer_params);

                        // 1. Soft ambient glow halo along the meniscus into the empty side.
                        if *percent > 4 && *percent < 98 {
                            let glow_b = linear_grad_brush(
                                dc,
                                (edge_x - 10.0, by),
                                (edge_x + 12.0, by),
                                &[
                                    (0.0, color_rgba(glow_c.0, glow_c.1, glow_c.2, 0.0)),
                                    (0.5, color_rgba(glow_c.0, glow_c.1, glow_c.2, 0.44)),
                                    (1.0, color_rgba(glow_c.0, glow_c.1, glow_c.2, 0.0)),
                                ],
                            )?;
                            dc.FillRectangle(&rect(edge_x - 10.0, by, edge_x + 12.0, by + bh), &glow_b);
                        }

                        let build_wave = |ex: f32, wave_amp: f32, phase: f32, filled: bool| -> Result<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
                            let half = bh * 0.5;
                            let y0 = by - phase.rem_euclid(1.0) * bh;
                            let path = self.d2d_factory.CreatePathGeometry()?;
                            let sink = path.Open()?;
                            if filled {
                                sink.BeginFigure(Vector2 { X: bx, Y: y0 }, windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED);
                                sink.AddLine(Vector2 { X: ex, Y: y0 });
                            } else {
                                sink.BeginFigure(Vector2 { X: ex, Y: y0 }, D2D1_FIGURE_BEGIN_HOLLOW);
                            }
                            for period in 0..2 {
                                let base_y = y0 + period as f32 * bh;
                                for (sign, seg_y) in [(1.0_f32, base_y), (-1.0_f32, base_y + half)] {
                                    sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                                        point1: Vector2 { X: ex + sign * wave_amp, Y: seg_y + half * 0.36 },
                                        point2: Vector2 { X: ex + sign * wave_amp, Y: seg_y + half * 0.64 },
                                        point3: Vector2 { X: ex, Y: seg_y + half },
                                    });
                                }
                            }
                            if filled {
                                sink.AddLine(Vector2 { X: bx, Y: y0 + bh * 2.0 });
                                sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
                            } else {
                                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                            }
                            sink.Close()?;
                            Ok(path.into())
                        };

                        // 2. Secondary out-of-phase depth wave while charging below 100%.
                        if *charging && *percent > 4 && *percent < 100 {
                            let back_geom: windows::Win32::Graphics::Direct2D::ID2D1Geometry =
                                build_wave((edge_x + 2.2).min(bx + bw), amp * 0.85, *wave_phase + 0.45, true)?.into();
                            let back_b = dc.CreateSolidColorBrush(&color_rgba(back_c.0, back_c.1, back_c.2, 0.34), None)?;
                            dc.FillGeometry(&back_geom, &back_b, None);
                        }

                        if *percent > 0 {
                            // 3. Primary liquid fill with horizontal brightening toward the active edge.
                            let liq_b = linear_grad_brush(
                                dc,
                                (bx, by),
                                (edge_x.max(bx + 1.0), by + bh * 0.5),
                                &[
                                    (0.0, color_rgba(left_c.0, left_c.1, left_c.2, 0.96)),
                                    (1.0, color_rgba(right_c.0, right_c.1, right_c.2, 0.98)),
                                ],
                            )?;
                            let liquid_geom: windows::Win32::Graphics::Direct2D::ID2D1Geometry =
                                if *charging && *percent > 4 && *percent < 100 {
                                    build_wave(edge_x, amp, *wave_phase, true)?.into()
                                } else {
                                    self.d2d_factory
                                        .CreateRectangleGeometry(&rect(bx, by, edge_x, by + bh))?
                                        .into()
                                };
                            dc.FillGeometry(&liquid_geom, &liq_b, None);

                            // 4. Top glass gloss inside the liquid fill.
                            let gloss_b = linear_grad_brush(
                                dc,
                                (bx, by),
                                (bx, by + bh * 0.46),
                                &[
                                    (0.0, color_rgba(0xff, 0xff, 0xff, 0.22)),
                                    (1.0, color_rgba(0xff, 0xff, 0xff, 0.0)),
                                ],
                            )?;
                            dc.FillGeometry(&liquid_geom, &gloss_b, None);

                            // 5. Charging micro-particles + -22deg skewed sheen clipped to liquid fill.
                            if *charging {
                                if edge_x - bx > 18.0 {
                                    let span = (edge_x - bx - 8.0).max(4.0);
                                    for i in 0..3 {
                                        let p = (*wave_phase + i as f32 * 0.33).rem_euclid(1.0);
                                        let px = bx + 4.0 + p * span;
                                        let py = by
                                            + bh * (0.28 + i as f32 * 0.22)
                                            + (p * std::f32::consts::TAU + i as f32).sin() * 2.0;
                                        let alpha = (p * std::f32::consts::PI).sin() * 0.36;
                                        if alpha > 0.02 {
                                            let pb = dc.CreateSolidColorBrush(&color_rgba(0xff, 0xff, 0xff, alpha), None)?;
                                            dc.FillEllipse(
                                                &D2D1_ELLIPSE { point: Vector2 { X: px, Y: py }, radiusX: 1.35, radiusY: 1.35 },
                                                &pb,
                                            );
                                        }
                                    }
                                }
                                let sheen_w = 48.0_f32;
                                let t = (wave_phase / 0.875).clamp(0.0, 1.0);
                                let eased = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
                                let start_x = bx - sheen_w - 20.0;
                                let sx = start_x + (edge_x + 20.0 - start_x) * eased;
                                let sheen_b = linear_grad_brush(
                                    dc,
                                    (sx, by),
                                    (sx + sheen_w, by + bh * 0.42),
                                    &[
                                        (0.0, color_rgba(0xff, 0xff, 0xff, 0.0)),
                                        (0.35, color_rgba(0xff, 0xff, 0xff, 0.10)),
                                        (0.50, color_rgba(0xff, 0xff, 0xff, 0.24)),
                                        (0.65, color_rgba(0xff, 0xff, 0xff, 0.10)),
                                        (1.0, color_rgba(0xff, 0xff, 0xff, 0.0)),
                                    ],
                                )?;
                                dc.FillGeometry(&liquid_geom, &sheen_b, None);
                            }

                            // 6. Crisp meniscus highlight line along the liquid edge.
                            if *percent > 4 && *percent < 99 {
                                let edge_b = dc.CreateSolidColorBrush(&color_rgba(0xff, 0xff, 0xff, 0.44), None)?;
                                if *charging {
                                    let edge_geom: windows::Win32::Graphics::Direct2D::ID2D1Geometry =
                                        build_wave(edge_x, amp, *wave_phase, false)?.into();
                                    dc.DrawGeometry(&edge_geom, &edge_b, 1.1, Some(&stroke));
                                } else {
                                    dc.DrawLine(
                                        Vector2 { X: edge_x - 0.5, Y: by },
                                        Vector2 { X: edge_x - 0.5, Y: by + bh },
                                        &edge_b,
                                        1.1,
                                        None,
                                    );
                                }
                            }

                        }
                        drop(_layer);

                        // Recessed inner hairline stroke around the capsule chamber.
                        let chamber_rim_b = dc.CreateSolidColorBrush(
                            &if is_dark {
                                color_rgba(0xff, 0xff, 0xff, 0.12)
                            } else {
                                color_rgba(0x18, 0x18, 0x1b, 0.10)
                            },
                            None,
                        )?;
                        dc.DrawRoundedRectangle(
                            &rrect(bx + 0.5, by + 0.5, bx + bw - 0.5, by + bh - 0.5, (br - 0.5).max(1.0)),
                            &chamber_rim_b,
                            0.85,
                            None,
                        );
                        draw_chip_overlay(dc, width_dips, height_dips, is_dark, interaction)?;

                        let mid_light_meniscus = !is_dark && (35..=70).contains(percent);
                        let use_dark_ink = !is_dark && *percent < 35;
                        let fg_rgb = if use_dark_ink { pal.text_primary } else { (0xff, 0xff, 0xff) };
                        let fg_a = if use_dark_ink { 0.94 } else { 0.98 };
                        let fg_b = dc.CreateSolidColorBrush(&color_rgba(fg_rgb.0, fg_rgb.1, fg_rgb.2, fg_a), None)?;
                        let sh_b = dc.CreateSolidColorBrush(&color_rgba(0, 0, 0, 0.32), None)?;

                        let label = crate::widgets::format_percent(*percent);
                        let chamber_cx = bx + bw * 0.5;
                        if mid_light_meniscus {
                            let pill_w = (measure_text_w(&label, &fmt_13_b_l) + if *charging { 20.0 } else { 12.0 })
                                .min(bw - 4.0);
                            let pill_h = 18.0_f32.min(bh - 4.0);
                            let pill_b = dc.CreateSolidColorBrush(&color_rgba(0x0f, 0x17, 0x2a, 0.34), None)?;
                            dc.FillRoundedRectangle(
                                &rrect(chamber_cx - pill_w * 0.5, cy - pill_h * 0.5, chamber_cx + pill_w * 0.5, cy + pill_h * 0.5, 6.0),
                                &pill_b,
                            );
                        }
                        if *charging {
                            let bolt_w = 12.0;
                            let start_x = chamber_cx - (bolt_w + measure_text_w(&label, &fmt_13_b_l).max(22.0)) * 0.5;
                            if !use_dark_ink {
                                draw_glyph("\u{E945}", rect(start_x, cy - 5.0, start_x + 11.5, cy + 7.0), 11.0, (0, 0, 0), 0.32)?;
                                draw_text(&label, &fmt_13_b_l, rect(start_x + bolt_w, 1.0, bx + bw - 2.0, height_dips + 1.0), &sh_b);
                            }
                            draw_glyph("\u{E945}", rect(start_x, cy - 6.0, start_x + 11.5, cy + 6.0), 11.0, fg_rgb, fg_a)?;
                            draw_text(&label, &fmt_13_b_l, rect(start_x + bolt_w, 0.0, bx + bw - 2.0, height_dips), &fg_b);
                        } else {
                            if !use_dark_ink {
                                draw_text(&label, &fmt_13_b_c, rect(bx, 1.0, bx + bw, height_dips + 1.0), &sh_b);
                            }
                            draw_text(&label, &fmt_13_b_c, rect(bx, 0.0, bx + bw, height_dips), &fg_b);
                        }
                    }
                }
                WidgetChipSpec::Bluetooth { devices } => {
                    draw_card(border_rgb)?;
                    if devices.is_empty() {
                        let sx = ((width_dips - 30.0) * 0.5).max(8.0);
                        draw_glyph("\u{E702}", rect(sx, cy - 7.5, sx + 14.0, cy + 7.5), 13.5, pal.text_secondary, 0.72)?;
                        draw_text("—", &fmt_11_b_l, rect(sx + 16.0, 0.0, width_dips - 6.0, height_dips), &s_brush);
                    } else {
                        let count = devices.len();
                        let em = if is_dark { (0x34, 0xd3, 0x99) } else { (0x05, 0x96, 0x69) };
                        let bar_y = (height_dips - 6.0).max(height_dips * 0.78);
                        for (i, (kind, pct, low, charging)) in
                            devices.iter().take(crate::widgets::BLUETOOTH_MAX_TILES).enumerate()
                        {
                            let (tx, tile_w) = crate::widgets::bluetooth_tile_span(width_dips, count, i);
                            if i > 0 {
                                draw_vdiv(tx - 1.5, 18.0);
                            }
                            let bar_col = if *low { pal.warning } else if *charging { em } else { pal.accent };
                            draw_glyph(
                                kind.fluent_glyph(),
                                rect(tx + 3.0, cy - 9.0, tx + 18.0, cy + 6.0),
                                13.5,
                                if *low { pal.warning } else { pal.text_secondary },
                                0.94,
                            )?;
                            let val_col = if *low { pal.warning } else if *charging { em } else { pal.text_primary };
                            let vb = dc.CreateSolidColorBrush(&color_rgba(val_col.0, val_col.1, val_col.2, 0.98), None)?;
                            let pct_str = crate::widgets::format_percent(*pct);
                            let pct_r = if *charging && tile_w >= 58.0 { tx + tile_w - 13.0 } else { tx + tile_w - 3.0 };
                            draw_text(&pct_str, &fmt_11_b_l, rect(tx + 20.0, 0.0, pct_r, bar_y), &vb);
                            if *charging && tile_w >= 58.0 {
                                draw_glyph("\u{E945}", rect(tx + tile_w - 13.0, cy - 7.5, tx + tile_w - 2.0, cy + 4.5), 9.5, em, 0.96)?;
                            }
                            draw_bar(
                                dc,
                                tx + 4.0,
                                bar_y,
                                (tile_w - 8.0).max(8.0),
                                2.0,
                                1.0,
                                *pct as f32 / 100.0,
                                1.5,
                                &tr_brush,
                                bar_col,
                                0.95,
                            )?;
                        }
                    }
                }
                WidgetChipSpec::Storage { drives } => {
                    draw_card(border_rgb)?;
                    if drives.is_empty() {
                        draw_text("—", &fmt_11_b_c, rect(10.0, 0.0, width_dips - 10.0, height_dips), &s_brush);
                    } else {
                        let count = drives.len().min(3);
                        let (pad_x, gap) = (8.0_f32, 8.0_f32);
                        let seg_w = ((width_dips - pad_x * 2.0 - gap * (count.saturating_sub(1) as f32)) / count as f32).max(40.0);
                        let bar_y = (height_dips - 6.0).max(height_dips * 0.78);
                        for (i, (letter, pair)) in drives.iter().take(3).enumerate() {
                            let sx = pad_x + i as f32 * (seg_w + gap);
                            if i > 0 {
                                draw_vdiv(sx - gap * 0.5, 18.0);
                            }
                            let used_ratio = crate::widgets::chip_storage_ratio(letter);
                            let bar_col = match used_ratio {
                                Some(r) if r >= 0.90 => pal.danger,
                                Some(r) if r >= 0.75 => pal.warning,
                                _ => pal.accent,
                            };
                            let percent_label = used_ratio.map_or_else(
                                || "—".to_owned(),
                                |r| crate::widgets::format_percent((r * 100.0).round() as u32),
                            );
                            draw_text(letter, &fmt_11_b_l, rect(sx, 3.0, sx + (seg_w * 0.55), 16.0), &p_brush);
                            draw_text(&percent_label, &fmt_11_b_r, rect(sx + (seg_w * 0.45), 3.0, sx + seg_w, 16.0), &s_brush);
                            draw_text(pair, &fmt_10_l, rect(sx, 15.0, sx + seg_w, bar_y - 1.0), &s_brush);
                            if let Some(ratio) = used_ratio {
                                draw_bar(dc, sx, bar_y, seg_w, 2.0, 1.0, ratio, 1.5, &tr_brush, bar_col, 0.95)?;
                            }
                        }
                    }
                }
                WidgetChipSpec::Media {
                    title,
                    artist,
                    position_text,
                    duration_text,
                    progress,
                    time_left,
                } => {
                    let hint = crate::widgets::chip_media_hint();
                    let is_bare = chrome == ChipChrome::Bare;
                    if !is_bare {
                        if hint.adaptive_backdrop_active && hint.has_media {
                            // Adaptive ambient gradient sits in a dedicated DirectComposition visual
                            // behind this foreground surface. Paint a translucent contrast scrim
                            // clipped to the exact card radius so text/icons remain crisp at 100%
                            // intensity without redrawing the backdrop on foreground updates.
                            let r = card_style.radius(height_dips);
                            let card_rr = rrect(0.5, 0.5, width_dips - 0.5, height_dips - 0.5, r);
                            let (scrim_rgb, scrim_alpha) =
                                crate::widgets::media_ambient::adaptive_scrim_for_foreground(
                                    pal.text_primary,
                                );
                            let scrim =
                                color_rgba(scrim_rgb.0, scrim_rgb.1, scrim_rgb.2, scrim_alpha);
                            let scrim_b = dc.CreateSolidColorBrush(&scrim, None)?;
                            dc.FillRoundedRectangle(&card_rr, &scrim_b);
                            if let Some(border) = border_rgb
                                && border_width_dips > 0.0
                            {
                                let rim_col = color_rgba(border.0, border.1, border.2, 0.85);
                                let rim_b = dc.CreateSolidColorBrush(&rim_col, None)?;
                                dc.DrawRoundedRectangle(
                                    &card_rr,
                                    &rim_b,
                                    border_width_dips,
                                    None,
                                );
                            }
                            draw_chip_overlay(dc, width_dips, height_dips, is_dark, interaction)?;
                        } else {
                            draw_card(border_rgb)?;
                        }
                    }
                    let has_timeline_row = !is_bare
                        && time_left.is_none()
                        && hint.has_media
                        && (hint.timeline_status.is_ready() || hint.timeline_status.is_live());
                    let bottom_reserve = if has_timeline_row { 14.0_f32 } else { 0.0_f32 };
                    let top_band_h = (height_dips - bottom_reserve).max(16.0);
                    let art_sz = if is_bare {
                        26.0_f32.min(top_band_h - 4.0).max(18.0)
                    } else {
                        28.0_f32.min(top_band_h - 6.0).max(14.0)
                    };
                    let art_y = if has_timeline_row {
                        ((top_band_h - art_sz) * 0.5).max(3.0)
                    } else {
                        cy - art_sz * 0.5
                    };
                    let art_rect = rect(7.0, art_y, 7.0 + art_sz, art_y + art_sz);
                    let art_rr = D2D1_ROUNDED_RECT { rect: art_rect, radiusX: 7.0, radiusY: 7.0 };
                    let decoded_cover = hint.cover_pixels.clone().or_else(|| {
                        hint.cover_path.as_ref().and_then(|path| {
                            crate::widgets::widget_icons::load_bgra(std::path::Path::new(path))
                        })
                    });
                    let mut drew_cover = false;
                    if let Some(decoded) = decoded_cover {
                        let (bw, bh, pixels) = &*decoded;
                        let props = D2D1_BITMAP_PROPERTIES1 {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: 96.0,
                            dpiY: 96.0,
                            ..Default::default()
                        };
                        if let Some(pitch) = bgra_upload_pitch(*bw, *bh, pixels.len())
                            && let Ok(bitmap) = dc.CreateBitmap(
                                D2D_SIZE_U { width: *bw, height: *bh },
                                Some(pixels.as_ptr().cast()),
                                pitch,
                                &props,
                            )
                        {
                            let mask: windows::Win32::Graphics::Direct2D::ID2D1Geometry = self
                                .d2d_factory
                                .CreateRoundedRectangleGeometry(&art_rr)?
                                .into();
                            let lp = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
                                contentBounds: art_rect,
                                geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
                                maskAntialiasMode: windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: Matrix3x2::identity(),
                                opacity: 1.0,
                                opacityBrush: std::mem::ManuallyDrop::new(None),
                                layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS1_NONE,
                            };
                            let _layer = DrawingLayer::push(dc, lp);
                            dc.DrawBitmap(&bitmap, Some(&art_rect), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                            drop(_layer);
                            drew_cover = true;
                        }
                    }
                    if !drew_cover {
                        let (g0, g1) = if hint.has_media && hint.playing {
                            (
                                color_rgba(pal.accent.0, pal.accent.1, pal.accent.2, 0.85),
                                color_rgba(pal.widget_blue.0, pal.widget_blue.1, pal.widget_blue.2, 0.90),
                            )
                        } else if is_dark {
                            (color_rgba(0x47, 0x55, 0x69, 0.72), color_rgba(0x33, 0x41, 0x55, 0.85))
                        } else {
                            (color_rgba(0x94, 0xa3, 0xb8, 0.55), color_rgba(0x64, 0x74, 0x8b, 0.70))
                        };
                        let grad = linear_grad_brush(
                            dc,
                            (art_rect.left, art_rect.top),
                            (art_rect.right, art_rect.bottom),
                            &[(0.0, g0), (1.0, g1)],
                        )?;
                        dc.FillRoundedRectangle(&art_rr, &grad);
                        let glyph_sz = (art_sz * 0.52).clamp(11.0, 16.0);
                        draw_glyph(
                            "\u{E8D6}",
                            art_rect,
                            glyph_sz,
                            if is_dark {
                                (0xf8, 0xfa, 0xfc)
                            } else {
                                (0xff, 0xff, 0xff)
                            },
                            0.92,
                        )?;
                    }

                    if media_summary {
                        return Ok(());
                    }

                    let info_l = 7.0 + art_sz + 8.0;
                    let bh = 26.0_f32.min(height_dips - 8.0).max(20.0);
                    let by = cy - bh * 0.5;
                    let accent_rgb = pal.widget_accent;
                    if !hint.has_media {
                        let play_w = 26.0_f32;
                        let play_x = (width_dips - play_w - 7.0).max(info_l + 24.0);
                        let avail_w = (play_x - 6.0 - info_l).max(24.0);
                        let idle_fmt = if measure_text_w(title, &fmt_11_l) <= avail_w {
                            &fmt_11_l
                        } else if measure_text_w(title, &fmt_10_l) <= avail_w {
                            &fmt_10_l
                        } else {
                            &fmt_9_l
                        };
                        draw_text(title, idle_fmt, rect(info_l, 0.0, play_x - 6.0, height_dips), &s_brush);
                        let play_rect = rect(play_x, by, play_x + play_w, by + bh);
                        let play_rr = D2D1_ROUNDED_RECT { rect: play_rect, radiusX: 7.0, radiusY: 7.0 };
                        let play_hov = matches!(active_sub, Some(2 | 3));
                        if play_hov {
                            let hb = dc.CreateSolidColorBrush(
                                &if is_dark { color_rgba(0xff, 0xff, 0xff, 0.16) } else { color_rgba(0x00, 0x00, 0x00, 0.11) },
                                None,
                            )?;
                            dc.FillRoundedRectangle(&play_rr, &hb);
                        } else {
                            dc.FillRoundedRectangle(&play_rr, &surf_sel_b);
                        }
                        draw_glyph(
                            "\u{E768}",
                            play_rect,
                            11.5,
                            if play_hov { pal.text_primary } else { pal.text_secondary },
                            0.90,
                        )?;
                    } else {
                        let controls_l =
                            (width_dips - if is_bare { 98.0 } else { 88.0 }).max(info_l + 24.0);
                        // The time left sits between the title and the controls.
                        let time_left_w = time_left
                            .as_deref()
                            .map_or(0.0, |text| measure_text_w(text, &fmt_11_b_l));
                        let text_r = if time_left_w > 0.0 {
                            controls_l - 12.0 - time_left_w
                        } else {
                            controls_l - 6.0
                        };
                        let mid = top_band_h * 0.50;
                        let show_artist = top_band_h >= 28.0 && !artist.is_empty();
                        let title_bottom = if show_artist { mid + 2.0 } else { top_band_h };
                        let title_top = if show_artist { 3.0 } else { 0.0 };
                        draw_text(
                            title,
                            &fmt_11_b_l,
                            rect(info_l, title_top, text_r, title_bottom),
                            &p_brush,
                        );
                        if show_artist {
                            draw_text(
                                artist,
                                &fmt_10_l,
                                rect(info_l, mid + 1.0, text_r, top_band_h),
                                &s_brush,
                            );
                        }
                        if let Some(text) = time_left.as_deref()
                            && time_left_w > 0.0
                        {
                            draw_text(
                                text,
                                &fmt_11_b_l,
                                rect(controls_l - 6.0 - time_left_w, 0.0, controls_l - 4.0, top_band_h),
                                &s_brush,
                            );
                        }

                        if has_timeline_row && hint.timeline_status.is_ready() {
                            let raw_elapsed = measure_text_w(position_text, &fmt_9_l);
                            let raw_duration = measure_text_w(duration_text, &fmt_9_l);
                            let row = crate::widgets::media_timeline_row_layout(
                                width_dips,
                                height_dips,
                                raw_elapsed,
                                raw_duration,
                            );
                            draw_text(
                                position_text,
                                &fmt_9_l,
                                rect(row.elapsed_left, row.text_top, row.elapsed_right, row.text_bottom),
                                &s_brush,
                            );
                            draw_text(
                                duration_text,
                                &fmt_9_l,
                                rect(row.duration_left, row.text_top, row.duration_right, row.text_bottom),
                                &s_brush,
                            );
                            if row.bar_width > 4.0 {
                                draw_bar(
                                    dc,
                                    row.bar_left,
                                    row.bar_top,
                                    row.bar_width,
                                    row.bar_height,
                                    row.bar_height * 0.5,
                                    *progress,
                                    1.5,
                                    &tr_brush,
                                    accent_rgb,
                                    0.94,
                                )?;
                            }
                        } else if has_timeline_row && hint.timeline_status.is_live() {
                            let time_top = (height_dips - 13.0).max(top_band_h);
                            let time_bottom = (height_dips - 1.5).max(time_top + 10.0);
                            let dot_cy = (time_top + time_bottom) * 0.5;
                            let live_b = dc.CreateSolidColorBrush(
                                &color_rgba(pal.danger.0, pal.danger.1, pal.danger.2, 0.95),
                                None,
                            )?;
                            dc.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2 { X: 11.0, Y: dot_cy },
                                    radiusX: 2.5,
                                    radiusY: 2.5,
                                },
                                &live_b,
                            );
                            draw_text(
                                position_text,
                                &fmt_9_l,
                                rect(17.0, time_top, width_dips - 8.0, time_bottom),
                                &s_brush,
                            );
                        }

                        // 3 sub-buttons: 0=Prev, 1=Play/Pause (dynamic glyph), 2=Next
                        let play_glyph = if hint.playing { "\u{E769}" } else { "\u{E768}" };
                        if is_bare {
                            let side_sz = 26.0_f32.min(top_band_h - 2.0).max(18.0);
                            let play_sz = 28.0_f32.min(top_band_h - 1.0).max(20.0);
                            let gap = 5.0_f32;
                            let total_w = side_sz + gap + play_sz + gap + side_sz;
                            let x0 = (width_dips - total_w - 4.0).max(info_l + 24.0);
                            let btns = [
                                (x0, side_sz, "\u{E892}", false),
                                (x0 + side_sz + gap, play_sz, play_glyph, true),
                                (x0 + side_sz + gap + play_sz + gap, side_sz, "\u{E893}", false),
                            ];
                            for (i, (bx, sz, glyph, is_play)) in btns.into_iter().enumerate() {
                                let by_btn = ((top_band_h - sz) * 0.5).max(1.0);
                                let brc = rect(bx, by_btn, bx + sz, by_btn + sz);
                                let rr = D2D1_ROUNDED_RECT {
                                    rect: brc,
                                    radiusX: sz * 0.5,
                                    radiusY: sz * 0.5,
                                };
                                let hovered = active_sub == Some(i as u8);
                                if is_play {
                                    let fill = dc.CreateSolidColorBrush(
                                        &color_rgba(
                                            accent_rgb.0,
                                            accent_rgb.1,
                                            accent_rgb.2,
                                            if hovered { 1.0 } else { 0.90 },
                                        ),
                                        None,
                                    )?;
                                    dc.FillRoundedRectangle(&rr, &fill);
                                    let glyph_rc = if !hint.playing {
                                        rect(brc.left + 1.0, brc.top, brc.right + 1.0, brc.bottom)
                                    } else {
                                        brc
                                    };
                                    draw_glyph(glyph, glyph_rc, 12.0, (0xff, 0xff, 0xff), 0.98)?;
                                } else {
                                    let alpha = match (hovered, is_dark) {
                                        (true, true) => 0.18,
                                        (true, false) => 0.12,
                                        (false, true) => 0.08,
                                        (false, false) => 0.06,
                                    };
                                    let fill = dc.CreateSolidColorBrush(
                                        &if is_dark {
                                            color_rgba(0xff, 0xff, 0xff, alpha)
                                        } else {
                                            color_rgba(0x00, 0x00, 0x00, alpha)
                                        },
                                        None,
                                    )?;
                                    dc.FillRoundedRectangle(&rr, &fill);
                                    draw_glyph(glyph, brc, 11.0, pal.text_primary, 0.92)?;
                                }
                            }
                        } else {
                            let btns: [(f32, f32, &str, bool); 3] = [
                                (controls_l, 25.0, "\u{E892}", false),
                                (controls_l + 27.0, 27.0, play_glyph, true),
                                (controls_l + 56.0, 25.0, "\u{E893}", false),
                            ];
                            for (i, (bx, bw, glyph, has_base_bg)) in btns.iter().enumerate() {
                                let control_h = bh.min(top_band_h.max(16.0));
                                let control_y = ((top_band_h - control_h) * 0.5).max(2.0);
                                let brc = rect(*bx, control_y, bx + bw, control_y + control_h);
                                let rr = D2D1_ROUNDED_RECT { rect: brc, radiusX: 7.0, radiusY: 7.0 };
                                if i == 1 && hint.playing {
                                    let accent_fill = dc.CreateSolidColorBrush(
                                        &color_rgba(accent_rgb.0, accent_rgb.1, accent_rgb.2, 0.22),
                                        None,
                                    )?;
                                    dc.FillRoundedRectangle(&rr, &accent_fill);
                                } else if active_sub == Some(i as u8) {
                                    let hb = dc.CreateSolidColorBrush(
                                        &if is_dark { color_rgba(0xff, 0xff, 0xff, 0.16) } else { color_rgba(0x00, 0x00, 0x00, 0.11) },
                                        None,
                                    )?;
                                    dc.FillRoundedRectangle(&rr, &hb);
                                } else if *has_base_bg {
                                    dc.FillRoundedRectangle(&rr, &surf_sel_b);
                                }
                                let glyph_col = if i == 1 && hint.playing {
                                    accent_rgb
                                } else {
                                    pal.text_primary
                                };
                                draw_glyph(glyph, brc, if i == 1 { 12.0 } else { 10.5 }, glyph_col, 0.95)?;
                            }
                        }
                    }
                }
                WidgetChipSpec::Audio { volume, muted } => {
                    draw_card(border_rgb)?;
                    let silent = *muted || *volume == 0;
                    let glyph = if silent { "\u{E74F}" } else if *volume < 50 { "\u{E993}" } else { "\u{E995}" };
                    let icon_col = if *muted { pal.danger } else if *volume == 0 { pal.text_secondary } else { pal.text_primary };
                    let pad_l = if width_dips < 74.0 { 7.0 } else { 10.0 };
                    draw_glyph(glyph, rect(pad_l, cy - 9.0, pad_l + 16.0, cy + 7.0), 15.0, icon_col, 0.96)?;
                    let txt = crate::widgets::format_percent(*volume);
                    draw_text(
                        &txt,
                        if width_dips < 74.0 { &fmt_11_b_l } else { &fmt_12_b_l },
                        rect(pad_l + 20.0, 0.0, width_dips - 6.0, height_dips - 3.0),
                        if silent { &s_brush } else { &p_brush },
                    );
                    // The audio chip shows the speaker glyph and percentage only; no meter bar.
                }
                WidgetChipSpec::QuickSettings { pills } => {
                    draw_card(border_rgb)?;
                    // 3 circular glass toggle pills + 4th compact Control Center chevron pill.
                    let (gap, panel_w) = (4.0_f32, 22.0_f32);
                    let max_sz = ((width_dips - 14.0 - panel_w - gap * 3.0) / 3.0).max(20.0);
                    let sz = 28.0_f32.min(height_dips - 8.0).min(max_sz);
                    let r = sz * 0.5;
                    let start_x = ((width_dips - (sz * 3.0 + gap * 3.0 + panel_w)) * 0.5).max(6.0);
                    for (i, (_glyph, active)) in pills.iter().enumerate() {
                        let cx_btn = start_x + i as f32 * (sz + gap) + r;
                        let ell = D2D1_ELLIPSE { point: Vector2 { X: cx_btn, Y: cy }, radiusX: r, radiusY: r };
                        let hov = active_sub == Some(i as u8);
                        let is_night = i == 2;
                        if *active {
                            let fill = if is_night {
                                color_rgba(pal.warning.0, pal.warning.1, pal.warning.2, if is_dark { 0.18 } else { 0.15 })
                            } else if is_dark {
                                color_rgba(0xff, 0xff, 0xff, if hov { 0.20 } else { 0.14 })
                            } else {
                                color_rgba(0x18, 0x18, 0x1b, if hov { 0.15 } else { 0.10 })
                            };
                            let fb = dc.CreateSolidColorBrush(&fill, None)?;
                            dc.FillEllipse(&ell, &fb);
                        } else if hov {
                            let fill = if is_dark { color_rgba(0xff, 0xff, 0xff, 0.08) } else { color_rgba(0x00, 0x00, 0x00, 0.06) };
                            let hb = dc.CreateSolidColorBrush(&fill, None)?;
                            dc.FillEllipse(&ell, &hb);
                        }

                        let icon_color = if *active {
                            if is_night {
                                if is_dark { color_rgba(0xfc, 0xd3, 0x4d, 0.98) } else { color_rgba(0xb4, 0x53, 0x09, 0.98) }
                            } else if is_dark {
                                color_rgba(0xff, 0xff, 0xff, 0.98)
                            } else {
                                color_rgba(0x18, 0x18, 0x1b, 0.98)
                            }
                        } else if is_dark {
                            color_rgba(pal.text_primary.0, pal.text_primary.1, pal.text_primary.2, if hov { 0.78 } else { 0.36 })
                        } else {
                            color_rgba(0x18, 0x18, 0x1b, if hov { 0.78 } else { 0.36 })
                        };
                        let ib = dc.CreateSolidColorBrush(&icon_color, None)?;

                        match i {
                            0 => {
                                let oy = cy + 4.8;
                                let (a0, a1) = (-std::f32::consts::FRAC_PI_4 * 3.0, -std::f32::consts::FRAC_PI_4);
                                for rad in [3.5_f32, 6.5_f32, 9.5_f32] {
                                    let path = self.d2d_factory.CreatePathGeometry()?;
                                    let sink = path.Open()?;
                                    sink.BeginFigure(Vector2 { X: cx_btn + a0.cos() * rad, Y: oy + a0.sin() * rad }, D2D1_FIGURE_BEGIN_HOLLOW);
                                    sink.AddArc(&D2D1_ARC_SEGMENT {
                                        point: Vector2 { X: cx_btn + a1.cos() * rad, Y: oy + a1.sin() * rad },
                                        size: D2D_SIZE_F { width: rad, height: rad },
                                        rotationAngle: 0.0,
                                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                                        arcSize: D2D1_ARC_SIZE_SMALL,
                                    });
                                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                                    sink.Close()?;
                                    dc.DrawGeometry(&path, &ib, 1.55, Some(&stroke));
                                }
                                dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx_btn, Y: oy }, radiusX: 1.05, radiusY: 1.05 }, &ib);
                            }
                            1 => {
                                let pt = |x: f32, y: f32| Vector2 { X: cx_btn + (x - 12.0) * 0.58, Y: cy + (y - 12.0) * 0.58 };
                                let path = self.d2d_factory.CreatePathGeometry()?;
                                let sink = path.Open()?;
                                sink.BeginFigure(pt(7.0, 7.0), D2D1_FIGURE_BEGIN_HOLLOW);
                                for (px, py) in [(17.0, 17.0), (12.0, 22.0), (12.0, 2.0), (17.0, 7.0), (7.0, 17.0)] {
                                    sink.AddLine(pt(px, py));
                                }
                                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                                sink.Close()?;
                                dc.DrawGeometry(&path, &ib, 1.55, Some(&stroke));
                            }
                            _ => {
                                let sc = 0.60_f32;
                                let pt = |x: f32, y: f32| Vector2 { X: cx_btn + (x - 12.0) * sc, Y: cy + (y - 12.0) * sc };
                                let rad = 8.5 * sc;
                                let path = self.d2d_factory.CreatePathGeometry()?;
                                let sink = path.Open()?;
                                sink.BeginFigure(
                                    pt(20.2, 14.4),
                                    if *active {
                                        windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED
                                    } else {
                                        D2D1_FIGURE_BEGIN_HOLLOW
                                    },
                                );
                                sink.AddArc(&D2D1_ARC_SEGMENT {
                                    point: pt(9.6, 3.8),
                                    size: D2D_SIZE_F { width: rad, height: rad },
                                    rotationAngle: 0.0,
                                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                                    arcSize: D2D1_ARC_SIZE_SMALL,
                                });
                                sink.AddArc(&D2D1_ARC_SEGMENT {
                                    point: pt(20.2, 14.4),
                                    size: D2D_SIZE_F { width: rad, height: rad },
                                    rotationAngle: 0.0,
                                    sweepDirection: windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                                    arcSize: D2D1_ARC_SIZE_LARGE,
                                });
                                sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
                                sink.Close()?;
                                if *active {
                                    dc.FillGeometry(&path, &ib, None);
                                } else {
                                    dc.DrawGeometry(&path, &ib, 1.55, Some(&stroke));
                                }
                            }
                        }
                    }
                    let panel_l = start_x + 3.0 * (sz + gap);
                    let panel_rect = rect(panel_l, cy - sz * 0.5, (panel_l + panel_w).min(width_dips - 5.0), cy + sz * 0.5);
                    let panel_hov = active_sub == Some(3);
                    let panel_rr = D2D1_ROUNDED_RECT { rect: panel_rect, radiusX: 7.0, radiusY: 7.0 };
                    if panel_hov {
                        let hb = dc.CreateSolidColorBrush(
                            &if is_dark { color_rgba(0xff, 0xff, 0xff, 0.14) } else { color_rgba(0x00, 0x00, 0x00, 0.09) },
                            None,
                        )?;
                        dc.FillRoundedRectangle(&panel_rr, &hb);
                    } else {
                        dc.FillRoundedRectangle(&panel_rr, &surf_sel_b);
                    }
                    draw_glyph(
                        "\u{E70E}",
                        panel_rect,
                        9.5,
                        if panel_hov { pal.text_primary } else { pal.text_secondary },
                        0.92,
                    )?;
                }
                WidgetChipSpec::Prayer {
                    available,
                    period,
                    next_name,
                    next_time,
                    countdown,
                    city,
                    status,
                } => {
                    let ink = surface_ink.unwrap_or(SurfaceAtmosphere::ink(dark_sky));
                    let ink_brush = dc.CreateSolidColorBrush(&color_rgba(ink.0, ink.1, ink.2, 1.0), None)?;
                    let pal6 = atmosphere.map(|(_, sky)| sky);
                    if !*available {
                        // Neutral standard chrome: status line (CTA, fetching, failure).
                        let line = status.as_deref().unwrap_or("");
                        if !line.is_empty() {
                            let txt_w = measure_text_w(line, &fmt_11_l);
                            let sx = ((width_dips - txt_w) * 0.5)
                                .max(8.0)
                                .min((width_dips - txt_w - 8.0).max(8.0));
                            draw_text(
                                line,
                                &fmt_11_l,
                                rect(sx, 0.0, width_dips - 4.0, height_dips),
                                &ink_brush,
                            );
                        }
                    } else {
                        // Leading 14 DIP crescent tinted with the period accent
                        // (opaque foreground ink in Forced Colors; neutral secondary ink otherwise).
                        let crescent_col = if forced_colors {
                            ink
                        } else {
                            pal6.as_ref().map_or(pal.text_secondary, |p| p.accent)
                        };
                        let crescent_a = if forced_colors {
                            1.0
                        } else if pal6.is_some() {
                            if dark_sky { 0.92 } else { 0.78 }
                        } else {
                            0.80
                        };
                        draw_chip_crescent(
                            &self.d2d_factory,
                            dc,
                            15.0,
                            cy,
                            7.0,
                            crescent_col,
                            crescent_a,
                        )?;
                        // Reserve trailing breathing room for the micro-celestial motif.
                        let has_motif =
                            pal6.is_some() && width_dips >= 120.0 && chrome != ChipChrome::Bare;
                        let text_l = 28.0;
                        let text_r = if has_motif {
                            (width_dips - 26.0).max(40.0)
                        } else {
                            width_dips - 8.0
                        };
                        let avail_w = (text_r - text_l).max(0.0);
                        let time_w = measure_text_w(next_time, &fmt_11_b_l).max(0.0);
                        let sep_w = measure_text_w(" · ", &fmt_11_b_l).max(4.0);
                        let two_lines_fit = height_dips >= 28.0;
                        if width_dips < 120.0 || avail_w < time_w + 18.0 {
                            // Compact (or insufficient horizontal space): one bold time line, centered.
                            let compact_w = measure_text_w(next_time, &fmt_13_b_l).max(0.0);
                            let tx = (text_l + ((avail_w - compact_w) * 0.5)).max(text_l);
                            draw_text(
                                next_time,
                                &fmt_13_b_l,
                                rect(tx, 0.0, text_r, height_dips),
                                &ink_brush,
                            );
                        } else {
                            // Full / Strip / Paged: reserve measured time first, ellipsize name,
                            // drop countdown if two measured lines exceed the chip height.
                            let mid = height_dips * 0.5;
                            let primary_top = if two_lines_fit {
                                (mid - 12.0).max(1.0)
                            } else {
                                0.0
                            };
                            let primary_bot = if two_lines_fit {
                                mid + 1.5
                            } else {
                                height_dips
                            };
                            let name_w = measure_text_w(next_name, &fmt_11_b_l).max(0.0);
                            if name_w + sep_w + time_w <= avail_w {
                                let summary = format!("{next_name} · {next_time}");
                                draw_text(
                                    &summary,
                                    &fmt_11_b_l,
                                    rect(text_l, primary_top, text_r, primary_bot),
                                    &ink_brush,
                                );
                            } else {
                                let name_r = (text_r - time_w - 6.0).max(text_l + 12.0);
                                draw_text(
                                    next_name,
                                    &fmt_11_b_l,
                                    rect(text_l, primary_top, name_r, primary_bot),
                                    &ink_brush,
                                );
                                draw_text(
                                    next_time,
                                    &fmt_11_b_l,
                                    rect((text_r - time_w).max(name_r + 2.0), primary_top, text_r, primary_bot),
                                    &ink_brush,
                                );
                            }
                            if two_lines_fit {
                                if let Some(cd) = countdown.as_deref() {
                                    draw_text(
                                        cd,
                                        &fmt_10_l,
                                        rect(
                                            text_l,
                                            mid + 0.5,
                                            text_r,
                                            (mid + 12.5).min(height_dips - 2.0),
                                        ),
                                        &ink_brush,
                                    );
                                } else if !city.is_empty() {
                                    draw_text(
                                        city,
                                        &fmt_10_l,
                                        rect(
                                            text_l,
                                            mid + 0.5,
                                            text_r,
                                            (mid + 12.5).min(height_dips - 2.0),
                                        ),
                                        &ink_brush,
                                    );
                                }
                            }
                        }
                        // Trailing micro-celestial motif (Full density, dock chrome only):
                        // a static miniature of the period's sky in the trailing pocket.
                        if has_motif
                            && let Some(pal6) = pal6.as_ref()
                            && let Some(period) = period
                        {
                            dc.PushAxisAlignedClip(
                                &rect(0.0, 0.0, width_dips, height_dips),
                                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            );
                            let motif_res = draw_atmosphere_motif(
                                &self.d2d_factory,
                                dc,
                                width_dips - 18.0,
                                height_dips * 0.5,
                                SurfaceAtmosphere::Prayer(*period),
                                *pal6,
                                dark_sky,
                                0.22,
                            );
                            dc.PopAxisAlignedClip();
                            motif_res?;
                        }
                    }
                }
                WidgetChipSpec::Keyboard { code } => {
                    draw_card(border_rgb)?;
                    draw_text(code, &fmt_11_b_c, rect(0.0, 0.0, width_dips, height_dips), &p_brush);
                }
                WidgetChipSpec::Icon { icon, icon_color } => {
                    draw_card(border_rgb)?;
                    // `draw_chip_icon` maps `size_dips` to `size_dips * 1.2` DIPs dest box;
                    // ~13.3 DIPs produces the same ~16x16 optical icon size as other widgets.
                    draw_chip_icon(
                        self,
                        &self.d2d_factory,
                        dc,
                        icon,
                        width_dips * 0.5,
                        cy,
                        (height_dips * 0.34).clamp(12.5, 14.5),
                        *icon_color,
                    )?;
                }
                WidgetChipSpec::AiDual { .. }
                | WidgetChipSpec::AiOpenCode { .. }
                | WidgetChipSpec::AiCopilot { .. }
                | WidgetChipSpec::AiBalance { .. } => {
                    draw_card(border_rgb)?;
                    draw_ai_body(width_dips)?;
                }
                WidgetChipSpec::Simple {
                    icon,
                    icon_color,
                    top,
                    bottom,
                } => draw_two_line_chip(TwoLine {
                    icon,
                    color: *icon_color,
                    primary: top.as_str(),
                    secondary: bottom.as_str(),
                    ratio: None,
                    primary_format: &fmt_11_b_l,
                    secondary_format: &fmt_11_l,
                })?,
                WidgetChipSpec::Custom {
                    label,
                    value,
                    ratio,
                    icon,
                    color,
                    ..
                } => draw_two_line_chip(TwoLine {
                    icon,
                    color: *color,
                    primary: value.as_str(),
                    secondary: label.as_str(),
                    ratio: *ratio,
                    primary_format: &fmt_11_b_l,
                    secondary_format: &fmt_11_l,
                })?,
            }
            Ok(())
        })
    }
}

fn draw_atmospheric_chip_backdrop(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    (width_dips, height_dips): (f32, f32),
    radius: f32,
    sky: crate::widgets::media_ambient::AmbientPalette,
    dark_sky: bool,
    interaction: WidgetInteraction,
    border_rgb: Option<Rgb>,
) -> Result<()> {
    // SAFETY: all device-dependent brushes are local to this chip's device context.
    unsafe {
        // Period gradient wash: the exact three sRGB stops as a diagonal
        // 0% -> 52% -> 100% mesh at restrained dock opacity (+hover/press).
        let boost = match interaction {
            WidgetInteraction::Idle => 0.0,
            WidgetInteraction::Hovered(_) => 0.06,
            WidgetInteraction::Pressed(_) => 0.10,
        };
        let wash_a = if dark_sky { 0.38 + boost } else { 0.24 + boost };
        let [a, b, c] = sky.colors.map(|(r, g, b)| color_rgba(r, g, b, wash_a));
        let wash = linear_grad_brush(
            dc,
            (0.0, 0.0),
            (width_dips, height_dips),
            &[(0.0, a), (0.52, b), (1.0, c)],
        )?;
        dc.FillRoundedRectangle(&rrect(0.0, 0.0, width_dips, height_dips, radius), &wash);
        // Accent hairline rim (an explicit custom border color wins).
        let rim_col = border_rgb.unwrap_or(sky.accent);
        let rim_a = match interaction {
            WidgetInteraction::Idle => 0.30,
            WidgetInteraction::Hovered(_) => 0.48,
            WidgetInteraction::Pressed(_) => 0.62,
        };
        let rim =
            dc.CreateSolidColorBrush(&color_rgba(rim_col.0, rim_col.1, rim_col.2, rim_a), None)?;
        dc.DrawRoundedRectangle(
            &rrect(0.5, 0.5, width_dips - 0.5, height_dips - 0.5, radius),
            &rim,
            1.0,
            None,
        );
    }
    Ok(())
}

/// A static 22 DIP halo and weather or celestial silhouette, shared by chips and flyout heroes.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_atmosphere_motif(
    factory: &ID2D1Factory1,
    dc: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    scene: SurfaceAtmosphere,
    pal: crate::widgets::media_ambient::AmbientPalette,
    is_dark: bool,
    halo_alpha: f32,
) -> Result<()> {
    use crate::widgets::{WeatherKind, telemetry::PrayerPeriod};
    // SAFETY: all brushes and geometry are used on the caller's live render target.
    unsafe {
        let body_a = if is_dark { 0.55 } else { 0.45 };
        // Soft accent halo (22 DIP wide on chip / 44 DIP on flyout when scaled 2x).
        let halo = dc.CreateGradientStopCollection(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_rgba(pal.accent.0, pal.accent.1, pal.accent.2, halo_alpha),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_rgba(pal.accent.0, pal.accent.1, pal.accent.2, 0.0),
                },
            ],
            windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let halo_brush = dc.CreateRadialGradientBrush(
            &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: Vector2 { X: cx, Y: cy },
                gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                radiusX: 11.0,
                radiusY: 11.0,
            },
            None,
            &halo,
        )?;
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: 11.0,
                radiusY: 11.0,
            },
            &halo_brush,
        );
        // Miniature photometric solar core (limb-darkened radial gradient).
        let draw_mini_sun = |cx: f32, cy: f32, r: f32, limb: (u8, u8, u8)| -> Result<()> {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_rgba(0xff, 0xfd, 0xf2, body_a),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.72,
                    color: color_rgba(limb.0, limb.1, limb.2, body_a * 0.62),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_rgba(limb.0, limb.1, limb.2, 0.0),
                },
            ];
            let col = dc.CreateGradientStopCollection(
                &stops,
                windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let brush = dc.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: Vector2 { X: cx, Y: cy },
                    gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                    radiusX: r,
                    radiusY: r,
                },
                None,
                &col,
            )?;
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: r,
                    radiusY: r,
                },
                &brush,
            );
            Ok(())
        };
        // Flat miniature glow for horizon bands and reflections.
        let draw_mini_band = |cx: f32, cy: f32, rx: f32, ry: f32| -> Result<()> {
            let col = dc.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: color_rgba(pal.accent.0, pal.accent.1, pal.accent.2, body_a * 0.7),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: color_rgba(pal.accent.0, pal.accent.1, pal.accent.2, 0.0),
                    },
                ],
                windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let brush = dc.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: Vector2 { X: cx, Y: cy },
                    gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                    radiusX: rx,
                    radiusY: ry,
                },
                None,
                &col,
            )?;
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: rx,
                    radiusY: ry,
                },
                &brush,
            );
            Ok(())
        };
        // Clock and clear weather reuse the six established celestial silhouettes.
        let period = match scene {
            SurfaceAtmosphere::Prayer(period) => period,
            SurfaceAtmosphere::Clock(time) => match time.minutes() {
                300..390 => PrayerPeriod::Fajr,
                390..495 => PrayerPeriod::Sunrise,
                495..960 => PrayerPeriod::Dhuhr,
                960..1065 => PrayerPeriod::Asr,
                1065..1200 => PrayerPeriod::Maghrib,
                1200..1290 => PrayerPeriod::Fajr,
                _ => PrayerPeriod::Isha,
            },
            SurfaceAtmosphere::Weather(WeatherKind::Clear, time) => {
                if crate::dock::dynamic_island::clear_weather_is_night(time.minutes()) {
                    PrayerPeriod::Isha
                } else {
                    PrayerPeriod::Dhuhr
                }
            }
            SurfaceAtmosphere::Weather(kind, _) => {
                let ink = dc.CreateSolidColorBrush(
                    &color_rgba(pal.accent.0, pal.accent.1, pal.accent.2, body_a),
                    None,
                )?;
                let line = |x, y, x2, y2, brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush| {
                    dc.DrawLine(Vector2 { X: cx + x, Y: cy + y }, Vector2 { X: cx + x2, Y: cy + y2 }, brush, 0.9, None);
                };
                if kind == WeatherKind::Snow {
                    for (x, y, r) in [(-3.0, -2.0, 3.2), (3.5, 3.0, 2.3)] {
                        for (dx, dy) in [(0.0, r), (0.866 * r, 0.5 * r), (0.866 * r, -0.5 * r)] {
                            line(x - dx, y - dy, x + dx, y + dy, &ink);
                        }
                    }
                } else {
                    for (x, y, rx, ry) in [
                        (-3.5, -0.5, 4.0, 3.1),
                        (0.0, -2.3, 4.8, 4.3),
                        (4.0, -0.7, 3.8, 2.8),
                    ] {
                        draw_mini_band(cx + x, cy + y, rx, ry)?;
                    }
                    if matches!(kind, WeatherKind::Rain | WeatherKind::Storm) {
                        for x in [-4.0, 0.0, 4.0] {
                            line(x, 2.2, x - 1.5, 5.5, &ink);
                        }
                    }
                    if kind == WeatherKind::Storm {
                        let flash =
                            dc.CreateSolidColorBrush(&color_rgba(255, 202, 104, 0.85), None)?;
                        for (x, y, x2, y2) in [
                            (2.0, -3.0, -0.5, 0.8),
                            (-0.5, 0.8, 1.8, 0.8),
                            (1.8, 0.8, -1.0, 4.6),
                        ] {
                            line(x, y, x2, y2, &flash);
                        }
                    }
                }
                return Ok(());
            }
        };
        match period {
            PrayerPeriod::Fajr => {
                draw_chip_crescent(factory, dc, cx, cy, 3.6, pal.accent, body_a)?;
                draw_mini_band(cx, cy + 6.5, 7.0, 0.8)?;
            }
            PrayerPeriod::Sunrise => {
                dc.PushAxisAlignedClip(
                    &rect(cx - 24.0, cy - 24.0, cx + 24.0, cy),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
                let sun = draw_mini_sun(cx, cy, 4.0, (0xff, 0x9b, 0x42));
                dc.PopAxisAlignedClip();
                sun?;
                draw_mini_band(cx, cy + 1.0, 8.0, 1.0)?;
            }
            PrayerPeriod::Dhuhr => {
                draw_mini_sun(cx, cy - 0.5, 3.4, (0xff, 0xd5, 0x7a))?;
                draw_mini_band(cx, cy, 5.5, 2.4)?;
            }
            PrayerPeriod::Asr => {
                draw_mini_sun(cx, cy - 1.5, 3.8, (0xff, 0xd5, 0x7a))?;
                draw_mini_band(cx, cy + 4.0, 5.0, 1.0)?;
            }
            PrayerPeriod::Maghrib => {
                let horizon = cy - 0.8;
                dc.PushAxisAlignedClip(
                    &rect(cx - 24.0, cy - 24.0, cx + 24.0, horizon),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
                let sun = draw_mini_sun(cx, cy + 2.0, 4.2, (0xff, 0x9b, 0x42));
                dc.PopAxisAlignedClip();
                sun?;
                draw_mini_band(cx, horizon, 7.0, 1.1)?;
            }
            PrayerPeriod::Isha => {
                draw_chip_crescent(factory, dc, cx, cy, 3.8, pal.accent, body_a)?;
                let star = dc.CreateSolidColorBrush(&color_rgba(0xf4, 0xf7, 0xff, body_a), None)?;
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: cx + 5.5,
                            Y: cy + 3.0,
                        },
                        radiusX: 0.9,
                        radiusY: 0.9,
                    },
                    &star,
                );
            }
        }
        Ok(())
    }
}
