// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::undocumented_unsafe_blocks)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or)]
use crate::dock::dynamic_island::SurfaceAtmosphere;
use crate::ui::flyout::*;

/// Share of a label/value row a label keeps when its value is long.
const ROW_LABEL_SHARE: f32 = 0.3;

impl FlyoutState<'_> {
    pub(crate) fn paint(&mut self) {
        let dpi = self.dpi;
        let sf = |v: f32| v * dpi;
        let s = |v: f32| (v * dpi).round() as i32;
        let now = Instant::now();
        let hover_ms = if FLYOUT_ANIMATIONS_ENABLED.load(Ordering::Relaxed) {
            design::tokens::MotionTokens::HOVER_MS
        } else {
            0
        };
        let hover_t = |id: u32, hot: bool| -> f32 {
            let current = self.hover_t.get(&id).copied().unwrap_or(0.0);
            let elapsed = now
                .saturating_duration_since(self.hover_frame)
                .as_secs_f32()
                * 1000.0;
            hover_progress(hot, current, elapsed, hover_ms)
        };
        let pad = s(FLYOUT_PAD_DIPS);
        let pad_f = pad as f32;
        let right_pad = pad;
        let card_r = sf(10.0);
        let pill_r = sf(8.0);
        let clock_or_weather = matches!(
            self.spec.atmosphere,
            Some(SurfaceAtmosphere::Clock(_) | SurfaceAtmosphere::Weather(..))
        );
        let true_black = clock_or_weather
            && design::theme::ThemeManager::get_surface(design::theme::SurfaceKind::Widget)
                .background
                == opentaskbar_core::settings::SurfaceBackground::TrueBlack;
        let is_dark = self.is_dark || true_black;
        let border = self.border;
        let use_spatial_glass = self.dcomp_fg.is_some() && border.glass_config.enabled;
        let focused_id = self
            .keyboard_index
            .and_then(|index| self.targets.get(index))
            .map(|target| target.id);
        let hovered_id = self.hovered_id;
        let row_drag = self.row_drag;
        let marquee_elapsed = now.saturating_duration_since(self.hover_since);
        let mut marquee_running = false;
        let dragging_slider = self.dragging_slider;
        let editing_state = &self.editing;
        let keyboard_index = self.keyboard_index;
        let targets = &self.targets;
        let spec = &self.spec;
        let content_top_px = self.content_top_px;
        let viewport_h_px = self.viewport_h_px;
        let content_h_px = self.content_h_px;
        let scroll_y = self.scroll_y;
        let max_s = self.max_scroll();
        let spatial_glass = &mut self.spatial_glass;
        let icon_bitmaps = &mut self.icon_bitmaps;
        let _ = self.shadow_rings;

        let pal = design::active_palette_with_border(is_dark, Some(border.rgb));
        // Theme packs / editor tokens tint glass cards and hovers with the live palette;
        // the stock theme keeps the neutral white veils below.
        let themed = design::theme::has_active_theme_customization();
        let border_w = (border.width_dips * dpi).clamp(1.0, 2.0);
        let system_colors = spec
            .atmosphere
            .and_then(|_| crate::platform::win32::forced_window_colors());
        let surface_c = if let Some((_, base)) = system_colors {
            d2d_rgba(base, 1.0)
        } else if true_black {
            d2d_rgba((0, 0, 0), 1.0)
        } else if clock_or_weather && border.glass_mode {
            d2d_rgba(
                if themed {
                    pal.surface
                } else {
                    SurfaceAtmosphere::glass_base(is_dark)
                },
                SurfaceAtmosphere::GLASS_BASE_ALPHA,
            )
        } else if use_spatial_glass {
            if themed {
                d2d_rgba(pal.surface, if is_dark { 0.24 } else { 0.12 })
            } else {
                d2d_rgba((30, 33, 40), if is_dark { 0.18 } else { 0.0 })
            }
        } else if border.glass_mode {
            let tint = if themed {
                pal.surface
            } else if is_dark {
                (0x1c_u8, 0x1f_u8, 0x26_u8)
            } else {
                (0xf6_u8, 0xf8_u8, 0xfc_u8)
            };
            d2d_rgba(tint, border.glass_tint_alpha.clamp(0.18, 0.48))
        } else {
            d2d_rgba(pal.surface, 1.0)
        };
        let card_bg = if let Some((_, base)) = system_colors {
            d2d_rgba(base, 1.0)
        } else if border.glass_mode {
            if themed {
                d2d_rgba(pal.elevated, if is_dark { 0.42 } else { 0.62 })
            } else if is_dark {
                d2d_rgba((0xff, 0xff, 0xff), 0.08)
            } else {
                d2d_rgba((0xff, 0xff, 0xff), 0.56)
            }
        } else {
            d2d_rgba(pal.elevated, 1.0)
        };
        let hover_bg = if let Some((ink, _)) = system_colors {
            d2d_rgba(ink, 0.14)
        } else if border.glass_mode {
            if themed {
                d2d_rgba(pal.hover, if is_dark { 0.62 } else { 0.80 })
            } else if is_dark {
                d2d_rgba((0xff, 0xff, 0xff), 0.14)
            } else {
                d2d_rgba((0xff, 0xff, 0xff), 0.76)
            }
        } else {
            d2d_rgba(pal.hover, 1.0)
        };
        let border_col = d2d_rgba(pal.border_rgb, if is_dark { 0.85 } else { 1.0 });
        let subtle_border = d2d_rgba(pal.border_rgb, if is_dark { 0.55 } else { 0.85 });
        let accent = d2d_rgba(pal.widget_accent, 1.0);
        let accent_blue = d2d_rgba(pal.widget_blue, 1.0);
        let sel_fill = d2d_rgba(pal.selected_fill, 1.0);
        let sel_stroke = d2d_rgba(pal.selected_stroke, 1.0);
        let sel_fg = d2d_rgba(pal.selected_fg, 1.0);
        let success = d2d_rgba(pal.success, 1.0);
        let on_success = d2d_rgba(
            if is_dark {
                (0x10, 0x1a, 0x16)
            } else {
                (0xff, 0xff, 0xff)
            },
            1.0,
        );
        let primary_fill = if themed {
            d2d_rgba(pal.accent, if is_dark { 0.30 } else { 1.0 })
        } else if is_dark {
            sel_fill
        } else {
            accent_blue
        };
        let primary_stroke = if themed {
            d2d_rgba(pal.accent, 1.0)
        } else if is_dark {
            sel_stroke
        } else {
            accent_blue
        };
        let primary_fg = if is_dark {
            d2d_rgba(pal.text_primary, 1.0)
        } else {
            d2d_rgba((0xff, 0xff, 0xff), 1.0)
        };
        let system_ink = system_colors.map(|(ink, _)| ink);
        let atmosphere = spec
            .atmosphere
            .filter(|_| system_ink.is_none())
            .map(|p| (p, p.palette(is_dark)));
        let header_ink = system_ink.or_else(|| atmosphere.map(|_| SurfaceAtmosphere::ink(is_dark)));
        // Preserve theme-pack text pairs on calendar cells, tiles and forecast rows.
        let ink = if matches!(spec.atmosphere, Some(SurfaceAtmosphere::Prayer(_)))
            || (clock_or_weather && !themed)
        {
            header_ink
        } else {
            system_ink
        };
        let text_fg = d2d_rgba(ink.unwrap_or(pal.text_primary), 1.0);
        let muted_fg = d2d_rgba(ink.unwrap_or(pal.text_secondary), 1.0);
        let dim_fg = if matches!(spec.atmosphere, Some(SurfaceAtmosphere::Clock(_))) {
            let dim = if border.glass_mode && !themed {
                SurfaceAtmosphere::secondary_glass_ink(is_dark, pal.text_secondary)
            } else {
                pal.text_secondary
            };
            d2d_rgba(system_ink.unwrap_or(dim), 1.0)
        } else if is_dark {
            d2d_rgba((0x5c, 0x62, 0x70), 1.0)
        } else {
            d2d_rgba((0xae, 0xb4, 0xbe), 1.0)
        };
        let danger_bg = d2d_rgba(pal.danger_hover_bg, 1.0);
        let danger_stroke = d2d_rgba(pal.danger, 0.72);
        let danger_fg = d2d_rgba(pal.danger_fg, 1.0);
        let sep_col = d2d_rgba(pal.sep_rgb, if is_dark { 0.85 } else { 1.0 });
        let scroll_col = d2d_rgba(pal.text_secondary, 0.45);
        let track_col = if themed {
            d2d_rgba(pal.border_rgb, 1.0)
        } else if is_dark {
            d2d_rgba((0x34, 0x39, 0x45), 1.0)
        } else {
            d2d_rgba((0xdc, 0xe1, 0xe8), 1.0)
        };
        let thumb_core = d2d_rgba((0xff, 0xff, 0xff), 1.0);
        let thumb_halo = d2d_rgba(pal.widget_accent, 0.22);

        let draw = |d2d: &mut DcD2d, w: i32, h: i32| {
            let wf = w as f32;
            let content_w = (w - pad - right_pad).max(s(120.0));
            let content_wf = content_w as f32;
            if let Some(glass) = spatial_glass {
                glass.sync_rect(0.0, 0.0, wf, h as f32, sf(8.0).round(), dpi, 0.0, 0.0);
            }
            if use_spatial_glass {
                d2d.clear(d2d_rgba((0, 0, 0), 0.0));
                d2d.fill_rrect(0.0, 0.0, wf, h as f32, sf(8.0), surface_c);
            } else {
                d2d.clear(surface_c);
            }

            if let Some((scene, sky)) = atmosphere {
                // SAFETY: all brushes and the temporary layer belong to the current DC render target.
                unsafe {
                    let _painted = paint_atmosphere_header(d2d, wf, dpi, scene, sky, is_dark);
                }
            }
            // Crisp top specular highlight along the upper flyout rim.
            d2d.draw_line(
                sf(12.0),
                0.5,
                (wf - sf(12.0)).max(sf(12.0)),
                0.5,
                atmosphere.map_or_else(
                    || d2d_rgba(pal.specular_top, if is_dark { 0.22 } else { 0.5 }),
                    |(_, sky)| d2d_rgba(sky.accent, if is_dark { 0.38 } else { 0.48 }),
                ),
                1.0,
            );

            // Header title + optional subtitle.
            if !spec.title.is_empty() {
                d2d.draw_text(
                    &spec.title,
                    d2d_rect(pad_f, pad_f, wf - pad_f, pad_f + sf(22.0)),
                    sf(14.5),
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    TextAlign::Left,
                    text_fg,
                    false,
                );
                let action_label = spec.blocks.iter().find_map(|block| match block {
                    FlyoutBlock::AppRow {
                        pin_id,
                        stop_id,
                        close_id,
                        pinned,
                        ..
                    } => {
                        let active = hovered_id.or(focused_id);
                        if active == Some(*pin_id) {
                            Some(loc::t(if *pinned {
                                "UnpinTrayIcon"
                            } else {
                                "PinTrayIcon"
                            }))
                        } else if active.is_some() && active == *stop_id {
                            Some(loc::t("Terminate"))
                        } else if active.is_some() && active == *close_id {
                            Some(loc::t("CloseWindow"))
                        } else {
                            None
                        }
                    }
                    _ => None,
                });
                if let Some(sub) = action_label.as_deref().or(spec.subtitle.as_deref()) {
                    d2d.draw_text(
                        sub,
                        d2d_rect(pad_f, pad_f + sf(23.0), wf - pad_f, pad_f + sf(41.0)),
                        sf(11.5),
                        DWRITE_FONT_WEIGHT_NORMAL,
                        TextAlign::Left,
                        muted_fg,
                        false,
                    );
                }
            }

            let clip_top = content_top_px;
            let clip_bottom = content_top_px + viewport_h_px;
            unsafe {
                d2d.target().PushAxisAlignedClip(
                    &d2d_rect(0.0, clip_top as f32, wf, clip_bottom as f32),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }

            // Reserve a pocket beside (and scrolling with) the first hero's right-hand value.
            let hero_motif = |d2d: &DcD2d, right: f32, center_y: f32| {
                if let Some((
                    scene @ (SurfaceAtmosphere::Clock(_) | SurfaceAtmosphere::Weather(..)),
                    sky,
                )) = atmosphere
                    && content_wf >= sf(250.0)
                {
                    let _painted = draw_header_motif(
                        d2d,
                        (right - sf(18.0), center_y),
                        sf(1.4),
                        scene,
                        sky,
                        is_dark,
                    );
                    sf(36.0)
                } else {
                    0.0
                }
            };
            let hero_fg = d2d_rgba(header_ink.unwrap_or(pal.text_primary), 1.0);
            let hero_sub = d2d_rgba(header_ink.unwrap_or(pal.text_secondary), 1.0);
            let mut y = content_top_px - scroll_y;
            for block in &spec.blocks {
                let block_h = block_height_px_for_width(block, dpi, content_w);
                if !block_intersects_viewport(y, y + block_h, clip_top, clip_bottom) {
                    y += block_h;
                    continue;
                }
                let yf = y as f32;
                match block {
                    FlyoutBlock::Hero {
                        value,
                        caption,
                        centered,
                        large,
                        right_meta,
                    } => {
                        let pt = if *large { 38.0 } else { 28.0 };
                        let val_h = if *large { s(46.0) } else { s(34.0) };
                        let align = if *centered {
                            TextAlign::Center
                        } else {
                            TextAlign::Left
                        };
                        let right_limit = if right_meta.is_some() && !*centered {
                            pad_f + content_wf - sf(68.0)
                        } else {
                            pad_f + content_wf
                        };
                        let right_limit =
                            right_limit - hero_motif(d2d, right_limit, yf + val_h as f32 * 0.5);
                        d2d.draw_text(
                            value,
                            d2d_rect(pad_f, yf, right_limit, yf + val_h as f32),
                            sf(pt),
                            DWRITE_FONT_WEIGHT_BOLD,
                            align,
                            hero_fg,
                            true,
                        );
                        if let Some(meta) = right_meta {
                            let pill_w = sf(64.0).min(content_wf * 0.35);
                            let pill_h = sf(22.0);
                            let pl = pad_f + content_wf - pill_w;
                            let pt_y = yf + ((val_h as f32) - pill_h) * 0.5;
                            d2d.fill_rrect_bordered(
                                pl,
                                pt_y,
                                pl + pill_w,
                                pt_y + pill_h,
                                sf(6.0),
                                card_bg,
                                subtle_border,
                                1.0,
                            );
                            d2d.draw_text(
                                meta,
                                d2d_rect(pl + sf(4.0), pt_y, pl + pill_w - sf(4.0), pt_y + pill_h),
                                sf(10.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Center,
                                hero_sub,
                                true,
                            );
                        }
                        if let Some(cap) = caption {
                            d2d.draw_text(
                                cap,
                                d2d_rect(
                                    pad_f,
                                    yf + val_h as f32 + sf(2.0),
                                    pad_f + content_wf,
                                    yf + val_h as f32 + sf(20.0),
                                ),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                align,
                                hero_sub,
                                false,
                            );
                            y += val_h + s(22.0);
                        } else {
                            y += val_h + s(6.0);
                        }
                    }
                    FlyoutBlock::HeroHeader {
                        glyph,
                        glyph_color,
                        title,
                        subtitle,
                        right_value,
                    } => {
                        let well = sf(44.0);
                        let icon_rgb = system_ink.unwrap_or(*glyph_color);
                        let well_fill = d2d_rgba(icon_rgb, if is_dark { 0.16 } else { 0.13 });
                        let well_stroke = d2d_rgba(icon_rgb, if is_dark { 0.34 } else { 0.28 });
                        d2d.fill_rrect_bordered(
                            pad_f,
                            yf,
                            pad_f + well,
                            yf + well,
                            sf(12.0),
                            well_fill,
                            well_stroke,
                            1.0,
                        );
                        let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E706}');
                        d2d.draw_glyph(
                            ch,
                            d2d_rect(pad_f, yf, pad_f + well, yf + well),
                            sf(22.0),
                            d2d_rgba(icon_rgb, 1.0),
                        );

                        let right_w = if right_value.is_some() { sf(82.0) } else { 0.0 };
                        let text_l = pad_f + well + sf(12.0);
                        let text_r = (pad_f + content_wf - right_w).max(text_l + sf(40.0));
                        let value_l = text_r;
                        let text_r = text_r - hero_motif(d2d, text_r, yf + well * 0.5);
                        if let Some(sub) = subtitle {
                            d2d.draw_text(
                                title,
                                d2d_rect(text_l, yf + sf(2.0), text_r, yf + sf(24.0)),
                                sf(15.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                hero_fg,
                                false,
                            );
                            d2d.draw_text(
                                sub,
                                d2d_rect(text_l, yf + sf(24.0), text_r, yf + sf(42.0)),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Left,
                                hero_sub,
                                false,
                            );
                        } else {
                            d2d.draw_text(
                                title,
                                d2d_rect(text_l, yf, text_r, yf + well),
                                sf(15.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                hero_fg,
                                false,
                            );
                        }
                        if let Some(rv) = right_value {
                            d2d.draw_text(
                                rv,
                                d2d_rect(value_l, yf, pad_f + content_wf, yf + well),
                                sf(26.0),
                                DWRITE_FONT_WEIGHT_BOLD,
                                TextAlign::Right,
                                hero_fg,
                                true,
                            );
                        }
                        y += s(52.0);
                    }
                    FlyoutBlock::CalendarGrid {
                        year,
                        month,
                        today,
                        selected,
                        prev_year_id,
                        prev_month_id,
                        title_id,
                        next_month_id,
                        next_year_id,
                        day_id_base,
                        marked_cells,
                    } => {
                        let nav_h = s(30.0);
                        let nav_hf = nav_h as f32;
                        let btn_w = s(28.0);
                        let gap = s(2.0);
                        let right = pad + content_w;
                        let nav_btns = [
                            (*prev_year_id, '\u{E76B}', true, pad, pad + btn_w),
                            (
                                *prev_month_id,
                                '\u{E76B}',
                                false,
                                pad + btn_w + gap,
                                pad + btn_w * 2 + gap,
                            ),
                            (
                                *next_month_id,
                                '\u{E76C}',
                                false,
                                right - btn_w * 2 - gap,
                                right - btn_w - gap,
                            ),
                            (*next_year_id, '\u{E76C}', true, right - btn_w, right),
                        ];
                        for (id, glyph, double, l, r) in nav_btns {
                            let lf = l as f32;
                            let rf = r as f32;
                            let hov = hovered_id == Some(id);
                            if hov {
                                d2d.fill_rrect(lf, yf, rf, yf + nav_hf, sf(7.0), hover_bg);
                            }
                            let fg = if hov { text_fg } else { muted_fg };
                            if double {
                                let shift = sf(2.6);
                                d2d.draw_glyph(
                                    glyph,
                                    d2d_rect(lf - shift, yf, rf - shift, yf + nav_hf),
                                    sf(9.5),
                                    fg,
                                );
                                d2d.draw_glyph(
                                    glyph,
                                    d2d_rect(lf + shift, yf, rf + shift, yf + nav_hf),
                                    sf(9.5),
                                    fg,
                                );
                            } else {
                                d2d.draw_glyph(
                                    glyph,
                                    d2d_rect(lf, yf, rf, yf + nav_hf),
                                    sf(11.0),
                                    fg,
                                );
                            }
                        }
                        let tl = (pad + btn_w * 2 + gap * 2) as f32;
                        let tr = (right - btn_w * 2 - gap * 2) as f32;
                        if hovered_id == Some(*title_id) {
                            d2d.fill_rrect(tl, yf, tr, yf + nav_hf, sf(7.0), hover_bg);
                        }
                        let title_str = format!("{} {}", telemetry::month_name(*month), year);
                        d2d.draw_text(
                            &title_str,
                            d2d_rect(tl, yf, tr, yf + nav_hf),
                            sf(13.0),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Center,
                            text_fg,
                            true,
                        );
                        y += nav_h + s(8.0);

                        // Weekday headers follow the user's culture (`FirstDayOfWeek`),
                        // not a hard-coded Monday-first column order.
                        let cell_w = content_w / 7;
                        let first_day = telemetry::first_day_of_week();
                        let dows: Vec<String> = calendar_weekday_order(first_day)
                            .into_iter()
                            .map(weekday_short_label)
                            .collect();
                        for (i, dow) in dows.iter().enumerate() {
                            let cl = (pad + (i as i32) * cell_w) as f32;
                            let cr = (pad + ((i as i32) + 1) * cell_w) as f32;
                            d2d.draw_text(
                                dow,
                                d2d_rect(cl, y as f32, cr, y as f32 + sf(18.0)),
                                sf(10.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Center,
                                muted_fg,
                                false,
                            );
                        }
                        y += s(20.0);

                        let first_wd = telemetry::weekday_of(*year, *month, 1);
                        let mon_offset = calendar_leading_blanks(first_day, first_wd);
                        let prev_m = if *month == 1 { 12 } else { *month - 1 };
                        let prev_y = if *month == 1 { *year - 1 } else { *year };
                        let prev_days = telemetry::days_in_month(prev_y, prev_m) as i32;
                        let cur_days = telemetry::days_in_month(*year, *month) as i32;
                        let next_m = if *month == 12 { 1 } else { *month + 1 };
                        let next_y = if *month == 12 { *year + 1 } else { *year };
                        let cell_h = s(32.0);
                        let cell_r = sf(8.0);

                        for cell in 0..42i32 {
                            let row = cell / 7;
                            let col = cell % 7;
                            let d_idx = cell - mon_offset + 1;
                            let (cy, cm, cd, in_month) = if d_idx < 1 {
                                (prev_y, prev_m, (prev_days + d_idx) as u32, false)
                            } else if d_idx > cur_days {
                                (next_y, next_m, (d_idx - cur_days) as u32, false)
                            } else {
                                (*year, *month, d_idx as u32, true)
                            };
                            let is_today = (cy, cm, cd) == *today;
                            let is_sel =
                                selected.is_some_and(|sel| sel == (cy, cm, cd)) && !is_today;
                            let id = day_id_base + cell as u32;
                            let is_hov = hovered_id == Some(id);

                            let l = (pad + col * cell_w) as f32 + sf(2.0);
                            let t = (y + row * cell_h) as f32 + sf(2.0);
                            let r = (pad + (col + 1) * cell_w) as f32 - sf(2.0);
                            let b = (y + (row + 1) * cell_h) as f32 - sf(2.0);

                            if is_today {
                                d2d.fill_rrect_bordered(
                                    l,
                                    t,
                                    r,
                                    b,
                                    cell_r,
                                    primary_fill,
                                    primary_stroke,
                                    border_w,
                                );
                            } else if is_sel {
                                d2d.fill_rrect_bordered(
                                    l,
                                    t,
                                    r,
                                    b,
                                    cell_r,
                                    card_bg,
                                    accent_blue,
                                    1.2,
                                );
                            } else if is_hov {
                                d2d.fill_rrect(l, t, r, b, cell_r, hover_bg);
                            }

                            let fg = if is_today {
                                primary_fg
                            } else if in_month {
                                text_fg
                            } else {
                                dim_fg
                            };
                            let weight = if is_today || is_sel {
                                DWRITE_FONT_WEIGHT_SEMI_BOLD
                            } else {
                                DWRITE_FONT_WEIGHT_NORMAL
                            };
                            let ds = cd.to_string();
                            d2d.draw_text(
                                &ds,
                                d2d_rect(l, t, r, b),
                                sf(12.0),
                                weight,
                                TextAlign::Center,
                                fg,
                                true,
                            );
                            if marked_cells & (1 << cell) != 0 {
                                let dot = if is_today { primary_fg } else { accent_blue };
                                d2d.fill_circle((l + r) / 2.0, b - sf(4.0), sf(1.8), dot);
                            }
                        }
                        y += 6 * cell_h + s(6.0);
                    }
                    FlyoutBlock::AudioSliderSection {
                        label,
                        device_name,
                        value_text,
                        ratio,
                        muted,
                        mute_id,
                        device_id,
                        slider_id,
                        icon,
                        compact,
                    } => {
                        let is_input = !*compact && is_audio_input_label(label);
                        let mute_hov = hovered_id == Some(*mute_id);
                        let (m_bg, m_bd, m_fg) = if *muted {
                            (danger_bg, danger_stroke, danger_fg)
                        } else if mute_hov {
                            (hover_bg, border_col, text_fg)
                        } else {
                            (
                                d2d_rgba(
                                    if is_dark {
                                        (0xff, 0xff, 0xff)
                                    } else {
                                        (0x00, 0x00, 0x00)
                                    },
                                    if is_dark { 0.06 } else { 0.05 },
                                ),
                                subtle_border,
                                text_fg,
                            )
                        };
                        let mute_glyph = if is_input {
                            if *muted { '\u{EC54}' } else { '\u{E720}' }
                        } else if *muted {
                            '\u{E74F}'
                        } else if *ratio < 0.01 {
                            '\u{E992}'
                        } else if *ratio < 0.5 {
                            '\u{E993}'
                        } else {
                            '\u{E767}'
                        };
                        let hot_slider = hovered_id == Some(*slider_id)
                            || dragging_slider.is_some_and(|(sid, _, _)| sid == *slider_id);
                        let slider_hot_t = hover_t(*slider_id, hot_slider);

                        if *compact {
                            let card_h = s(58.0);
                            let card_hf = card_h as f32;
                            d2d.fill_rrect_bordered(
                                pad_f,
                                yf,
                                pad_f + content_wf,
                                yf + card_hf,
                                card_r,
                                card_bg,
                                subtle_border,
                                1.0,
                            );
                            let icon_sz = sf(18.0);
                            let icon_l = pad_f + sf(10.0);
                            let icon_t = yf + sf(7.0);
                            if let Some(ic) = icon {
                                d2d.draw_bgra_bitmap(
                                    ic.width,
                                    ic.height,
                                    &ic.bgra,
                                    d2d_rect(icon_l, icon_t, icon_l + icon_sz, icon_t + icon_sz),
                                );
                            } else {
                                d2d.fill_rrect(
                                    icon_l,
                                    icon_t,
                                    icon_l + icon_sz,
                                    icon_t + icon_sz,
                                    sf(5.0),
                                    d2d_rgba(pal.accent, if is_dark { 0.16 } else { 0.12 }),
                                );
                                d2d.draw_glyph(
                                    '\u{E7F5}',
                                    d2d_rect(icon_l, icon_t, icon_l + icon_sz, icon_t + icon_sz),
                                    sf(10.5),
                                    accent,
                                );
                            }
                            let title_text = if device_name.is_empty() {
                                label.as_str()
                            } else {
                                device_name.as_str()
                            };
                            let val_w = sf(44.0);
                            d2d.draw_text(
                                title_text,
                                d2d_rect(
                                    icon_l + icon_sz + sf(8.0),
                                    yf + sf(6.0),
                                    pad_f + content_wf - val_w - sf(10.0),
                                    yf + sf(26.0),
                                ),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                text_fg,
                                false,
                            );
                            d2d.draw_text(
                                value_text,
                                d2d_rect(
                                    pad_f + content_wf - val_w - sf(10.0),
                                    yf + sf(6.0),
                                    pad_f + content_wf - sf(10.0),
                                    yf + sf(26.0),
                                ),
                                sf(11.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Right,
                                if *muted { danger_fg } else { muted_fg },
                                true,
                            );

                            let mute_sz = sf(24.0);
                            let row_top_f = yf + sf(29.0);
                            let mute_l = pad_f + sf(8.0);
                            d2d.fill_rrect_bordered(
                                mute_l,
                                row_top_f,
                                mute_l + mute_sz,
                                row_top_f + mute_sz,
                                sf(7.0),
                                m_bg,
                                m_bd,
                                1.0,
                            );
                            d2d.draw_glyph(
                                mute_glyph,
                                d2d_rect(mute_l, row_top_f, mute_l + mute_sz, row_top_f + mute_sz),
                                sf(12.0),
                                m_fg,
                            );

                            let slider_l = mute_l + mute_sz + sf(8.0);
                            let slider_w = (pad_f + content_wf - sf(10.0) - slider_l).max(sf(40.0));
                            draw_slider_track(
                                d2d,
                                slider_l,
                                slider_w,
                                row_top_f + mute_sz * 0.5,
                                if *muted { 0.0 } else { *ratio },
                                slider_hot_t,
                                dpi,
                                track_col,
                                accent,
                                if *muted { muted_fg } else { accent },
                                thumb_core,
                                thumb_halo,
                            );
                            y += audio_slider_section_height_px(true, dpi);
                        } else {
                            // Section header: channel name left + bold tabular percentage right.
                            d2d.draw_text(
                                label,
                                d2d_rect(pad_f, yf, pad_f + content_wf - sf(56.0), yf + sf(17.0)),
                                sf(11.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                            d2d.draw_text(
                                value_text,
                                d2d_rect(
                                    pad_f + content_wf - sf(56.0),
                                    yf,
                                    pad_f + content_wf,
                                    yf + sf(17.0),
                                ),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Right,
                                if *muted { danger_fg } else { text_fg },
                                true,
                            );

                            // Unified channel card: active device row + inline mute button & slider.
                            let card_top = y + s(21.0);
                            let card_top_f = card_top as f32;
                            let card_h = s(64.0);
                            let card_hf = card_h as f32;
                            d2d.fill_rrect_bordered(
                                pad_f,
                                card_top_f,
                                pad_f + content_wf,
                                card_top_f + card_hf,
                                card_r,
                                card_bg,
                                subtle_border,
                                1.0,
                            );
                            let dev_icon = if is_input { '\u{E720}' } else { '\u{E7F5}' };
                            let badge_sz = sf(20.0);
                            let badge_l = pad_f + sf(10.0);
                            let badge_t = card_top_f + sf(7.0);
                            d2d.fill_rrect(
                                badge_l,
                                badge_t,
                                badge_l + badge_sz,
                                badge_t + badge_sz,
                                sf(6.0),
                                if *muted {
                                    danger_bg
                                } else {
                                    d2d_rgba(pal.accent, if is_dark { 0.18 } else { 0.13 })
                                },
                            );
                            d2d.draw_glyph(
                                dev_icon,
                                d2d_rect(badge_l, badge_t, badge_l + badge_sz, badge_t + badge_sz),
                                sf(11.0),
                                if *muted { danger_fg } else { accent },
                            );
                            d2d.draw_text(
                                device_name,
                                d2d_rect(
                                    badge_l + badge_sz + sf(8.0),
                                    card_top_f + sf(7.0),
                                    pad_f + content_wf - sf(29.0),
                                    card_top_f + sf(27.0),
                                ),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                text_fg,
                                false,
                            );

                            // The chevron marks a header that opens a device picker.
                            if device_id.is_some() {
                                d2d.draw_glyph(
                                    '\u{E70D}',
                                    d2d_rect(
                                        pad_f + content_wf - sf(26.0),
                                        card_top_f + sf(7.0),
                                        pad_f + content_wf - sf(8.0),
                                        card_top_f + sf(27.0),
                                    ),
                                    sf(11.0),
                                    muted_fg,
                                );
                            }

                            let mute_sz = sf(26.0);
                            let row_top_f = card_top_f + sf(32.0);
                            let mute_l = pad_f + sf(8.0);
                            d2d.fill_rrect_bordered(
                                mute_l,
                                row_top_f,
                                mute_l + mute_sz,
                                row_top_f + mute_sz,
                                sf(7.0),
                                m_bg,
                                m_bd,
                                1.0,
                            );
                            d2d.draw_glyph(
                                mute_glyph,
                                d2d_rect(mute_l, row_top_f, mute_l + mute_sz, row_top_f + mute_sz),
                                sf(13.0),
                                m_fg,
                            );

                            let slider_l = mute_l + mute_sz + sf(8.0);
                            let slider_w = (pad_f + content_wf - sf(10.0) - slider_l).max(sf(40.0));
                            draw_slider_track(
                                d2d,
                                slider_l,
                                slider_w,
                                row_top_f + mute_sz * 0.5,
                                if *muted { 0.0 } else { *ratio },
                                slider_hot_t,
                                dpi,
                                track_col,
                                accent,
                                if *muted { muted_fg } else { accent },
                                thumb_core,
                                thumb_halo,
                            );

                            y += audio_slider_section_height_px(false, dpi);
                        }
                    }
                    FlyoutBlock::MetricTiles(tiles) => {
                        let rows = tiles.len().div_ceil(2) as i32;
                        let tile_h = s(48.0);
                        let tile_hf = tile_h as f32;
                        let gap = s(8.0);
                        let tw = ((content_w - gap) / 2).max(s(80.0));
                        let twf = tw as f32;
                        for (i, (lbl, val)) in tiles.iter().enumerate() {
                            let col = (i % 2) as i32;
                            let row = (i / 2) as i32;
                            let l = (pad + col * (tw + gap)) as f32;
                            let t = (y + row * (tile_h + gap)) as f32;
                            d2d.fill_rrect_bordered(
                                l,
                                t,
                                l + twf,
                                t + tile_hf,
                                card_r,
                                card_bg,
                                subtle_border,
                                1.0,
                            );
                            d2d.draw_text(
                                lbl,
                                d2d_rect(
                                    l + sf(10.0),
                                    t + sf(6.0),
                                    l + twf - sf(10.0),
                                    t + sf(21.0),
                                ),
                                sf(10.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                            d2d.draw_text(
                                val,
                                d2d_rect(
                                    l + sf(10.0),
                                    t + sf(22.0),
                                    l + twf - sf(10.0),
                                    t + tile_hf - sf(6.0),
                                ),
                                sf(13.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                text_fg,
                                true,
                            );
                        }
                        y += rows * tile_h + (rows - 1).max(0) * gap + s(6.0);
                    }
                    FlyoutBlock::BadgeRow {
                        id,
                        code,
                        title,
                        active,
                    } => {
                        let h = s(38.0);
                        let hf = h as f32;
                        let hovered = hovered_id == Some(*id);
                        if hovered || *active {
                            d2d.fill_rrect_bordered(
                                pad_f,
                                yf,
                                pad_f + content_wf,
                                yf + hf,
                                pill_r,
                                if hovered { hover_bg } else { card_bg },
                                if *active { sel_stroke } else { subtle_border },
                                1.0,
                            );
                        }
                        let bw = sf(34.0);
                        let bh = sf(24.0);
                        let bx = pad_f + sf(8.0);
                        let by = yf + (hf - bh) * 0.5;
                        d2d.fill_rrect_bordered(
                            bx,
                            by,
                            bx + bw,
                            by + bh,
                            sf(6.0),
                            if *active { primary_fill } else { card_bg },
                            if *active {
                                primary_stroke
                            } else {
                                subtle_border
                            },
                            1.0,
                        );
                        let code_fg = if *active { primary_fg } else { text_fg };
                        if let Some(ch) = is_single_pua_glyph(code) {
                            d2d.draw_glyph(
                                ch,
                                d2d_rect(bx, by, bx + bw, by + bh),
                                sf(13.0),
                                code_fg,
                            );
                        } else {
                            d2d.draw_text(
                                code,
                                d2d_rect(bx, by, bx + bw, by + bh),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Center,
                                code_fg,
                                true,
                            );
                        }
                        let right_inset = if *active { sf(28.0) } else { sf(10.0) };
                        d2d.draw_text(
                            title,
                            d2d_rect(
                                bx + bw + sf(10.0),
                                yf,
                                pad_f + content_wf - right_inset,
                                yf + hf,
                            ),
                            sf(12.5),
                            if *active {
                                DWRITE_FONT_WEIGHT_SEMI_BOLD
                            } else {
                                DWRITE_FONT_WEIGHT_NORMAL
                            },
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        if *active {
                            d2d.draw_glyph(
                                '\u{E73E}',
                                d2d_rect(
                                    pad_f + content_wf - sf(26.0),
                                    yf,
                                    pad_f + content_wf - sf(6.0),
                                    yf + hf,
                                ),
                                sf(12.0),
                                accent,
                            );
                        }
                        y += h + s(4.0);
                    }
                    FlyoutBlock::CheckRow {
                        id,
                        check_id,
                        delete_id,
                        text,
                        done,
                        active,
                        ..
                    } => {
                        let h = check_row_height_px(text, dpi, content_w);
                        let hf = h as f32;
                        let dragged =
                            row_drag.is_some_and(|drag| drag.id == *id && drag.to.is_some());
                        let delete_hot =
                            hovered_id == Some(*delete_id) || focused_id == Some(*delete_id);
                        let box_hot =
                            hovered_id == Some(*check_id) || focused_id == Some(*check_id);
                        let hovered = hovered_id == Some(*id) || dragged;
                        let row_hot = hovered || delete_hot || box_hot;
                        if *done {
                            // A ticked item turns light green as a whole.
                            d2d.fill_rrect_bordered(
                                pad_f,
                                yf,
                                pad_f + content_wf,
                                yf + hf,
                                pill_r,
                                d2d_rgba(pal.success, if row_hot { 0.24 } else { 0.16 }),
                                if *active || dragged {
                                    sel_stroke
                                } else {
                                    d2d_rgba(pal.success, 0.45)
                                },
                                1.0,
                            );
                        } else if row_hot || *active {
                            d2d.fill_rrect_bordered(
                                pad_f,
                                yf,
                                pad_f + content_wf,
                                yf + hf,
                                pill_r,
                                if hovered { hover_bg } else { card_bg },
                                if *active || dragged {
                                    sel_stroke
                                } else {
                                    subtle_border
                                },
                                1.0,
                            );
                        }
                        // Drag handle (`GripperBarHorizontal`) on the left.
                        let handle_w = sf(26.0);
                        d2d.draw_glyph(
                            '\u{E76F}',
                            d2d_rect(pad_f + sf(4.0), yf, pad_f + handle_w, yf + hf),
                            sf(12.0),
                            if hovered { text_fg } else { muted_fg },
                        );
                        // Tick box on the right: an empty rounded square, or a green
                        // one with a tick.
                        let box_sz = sf(18.0);
                        let box_l = pad_f + content_wf - sf(CHECK_BOX_HIT_DIPS);
                        let bx = box_l + (sf(CHECK_BOX_HIT_DIPS) - box_sz) * 0.5;
                        let by = yf + (hf - box_sz) * 0.5;
                        if *done {
                            d2d.fill_rrect(bx, by, bx + box_sz, by + box_sz, sf(5.0), success);
                            d2d.draw_glyph(
                                '\u{E73E}',
                                d2d_rect(bx, by, bx + box_sz, by + box_sz),
                                sf(11.0),
                                on_success,
                            );
                        } else {
                            d2d.stroke_rrect(
                                bx,
                                by,
                                bx + box_sz,
                                by + box_sz,
                                sf(5.0),
                                if box_hot { success } else { border_col },
                                if box_hot { 2.0 } else { 1.5 },
                            );
                        }
                        // Delete button (`Cancel`), shown while the row is hovered,
                        // edited or focused.
                        let delete_l = box_l - sf(CHECK_DELETE_HIT_DIPS);
                        if row_hot || *active || focused_id == Some(*delete_id) {
                            if delete_hot {
                                d2d.fill_rrect(
                                    delete_l + sf(3.0),
                                    yf + sf(6.0),
                                    box_l - sf(3.0),
                                    yf + hf - sf(6.0),
                                    sf(6.0),
                                    danger_bg,
                                );
                            }
                            d2d.draw_glyph(
                                '\u{E711}',
                                d2d_rect(delete_l, yf, box_l, yf + hf),
                                sf(11.0),
                                if delete_hot { danger_fg } else { muted_fg },
                            );
                        }
                        // The whole item wraps onto as many lines as the row grew for,
                        // centered in the row.
                        let line_h = sf(text_line_dips(CHECK_TEXT_DIPS));
                        let text_l = pad_f + sf(CHECK_HANDLE_DIPS);
                        let lines = wrapped_line_count(
                            text,
                            CHECK_TEXT_DIPS,
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            check_row_text_width_px(content_w, dpi),
                            dpi,
                        );
                        let text_top = yf + ((hf - lines as f32 * line_h) * 0.5).max(0.0);
                        d2d.draw_wrapped_text(
                            text,
                            d2d_rect(text_l, text_top, delete_l, yf + hf),
                            sf(CHECK_TEXT_DIPS),
                            line_h,
                            if *active {
                                DWRITE_FONT_WEIGHT_SEMI_BOLD
                            } else {
                                DWRITE_FONT_WEIGHT_NORMAL
                            },
                            text_fg,
                        );
                        y += h + s(4.0);
                    }
                    FlyoutBlock::StatusHeader {
                        title,
                        status_label,
                        status_color,
                        action_id,
                        action_label,
                    } => {
                        let h = s(28.0);
                        let hf = h as f32;
                        d2d.draw_text(
                            title,
                            d2d_rect(pad_f, yf, pad_f + content_wf - sf(90.0), yf + hf),
                            sf(12.5),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        let right_edge = if let (Some(id), Some(lbl)) = (*action_id, action_label) {
                            let bw = sf(64.0);
                            let bl = pad_f + content_wf - bw;
                            let hovered = hovered_id == Some(id);
                            d2d.fill_rrect_bordered(
                                bl,
                                yf + sf(2.0),
                                pad_f + content_wf,
                                yf + hf - sf(2.0),
                                sf(6.0),
                                if hovered { hover_bg } else { card_bg },
                                subtle_border,
                                1.0,
                            );
                            d2d.draw_text(
                                lbl,
                                d2d_rect(bl, yf, pad_f + content_wf, yf + hf),
                                sf(10.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Center,
                                text_fg,
                                false,
                            );
                            bl - sf(8.0)
                        } else {
                            pad_f + content_wf
                        };
                        d2d.draw_text(
                            status_label,
                            d2d_rect(pad_f + content_wf * 0.33, yf, right_edge, yf + hf),
                            sf(11.0),
                            DWRITE_FONT_WEIGHT_NORMAL,
                            TextAlign::Right,
                            muted_fg,
                            false,
                        );
                        let dot_r = sf(3.2).max(2.5);
                        let dot_x = right_edge - sf(status_label.len() as f32 * 6.2 + 8.0);
                        d2d.fill_circle(dot_x, yf + hf * 0.5, dot_r, d2d_rgba(*status_color, 1.0));
                        y += h + s(6.0);
                    }
                    FlyoutBlock::ToggleGrid(tiles) => {
                        let tile_h = s(52.0);
                        let tile_hf = tile_h as f32;
                        let gap = s(8.0);
                        let (cols, tw) = toggle_grid_layout(content_w, gap, s(80.0));
                        let rows = tiles.len().div_ceil(cols) as i32;
                        let twf = tw as f32;
                        for (i, (id, title, state_lbl, active)) in tiles.iter().enumerate() {
                            let col = (i % cols) as i32;
                            let row = (i / cols) as i32;
                            let left = (pad + col * (tw + gap)) as f32;
                            let top = (y + row * (tile_h + gap)) as f32;
                            let hovered = hovered_id == Some(*id);
                            let (fill, bd) = if *active {
                                (sel_fill, sel_stroke)
                            } else if hovered {
                                (hover_bg, border_col)
                            } else {
                                (card_bg, subtle_border)
                            };
                            d2d.fill_rrect_bordered(
                                left,
                                top,
                                left + twf,
                                top + tile_hf,
                                card_r,
                                fill,
                                bd,
                                border_w,
                            );
                            d2d.draw_text(
                                title,
                                d2d_rect(
                                    left + sf(11.0),
                                    top + sf(8.0),
                                    left + twf - sf(10.0),
                                    top + sf(26.0),
                                ),
                                sf(12.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                if *active { sel_fg } else { text_fg },
                                false,
                            );
                            d2d.draw_text(
                                state_lbl,
                                d2d_rect(
                                    left + sf(11.0),
                                    top + sf(27.0),
                                    left + twf - sf(10.0),
                                    top + tile_hf - sf(7.0),
                                ),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                        }
                        y += rows * tile_h + (rows - 1).max(0) * gap + s(6.0);
                    }
                    FlyoutBlock::IconToggleGrid(tiles) => {
                        let tile_h = s(56.0);
                        let tile_hf = tile_h as f32;
                        let gap = s(8.0);
                        let (cols, tw) = toggle_grid_layout(content_w, gap, s(80.0));
                        let rows = tiles.len().div_ceil(cols) as i32;
                        let twf = tw as f32;
                        for (i, (id, glyph, title, state_lbl, active)) in tiles.iter().enumerate() {
                            let col = (i % cols) as i32;
                            let row = (i / cols) as i32;
                            let left = (pad + col * (tw + gap)) as f32;
                            let top = (y + row * (tile_h + gap)) as f32;
                            let hovered = hovered_id == Some(*id);
                            let (fill, bd) = if *active {
                                (sel_fill, sel_stroke)
                            } else if hovered {
                                (hover_bg, border_col)
                            } else {
                                (card_bg, subtle_border)
                            };
                            d2d.fill_rrect_bordered(
                                left,
                                top,
                                left + twf,
                                top + tile_hf,
                                card_r,
                                fill,
                                bd,
                                border_w,
                            );
                            let well = sf(30.0);
                            let wl = left + sf(10.0);
                            let wt = top + (tile_hf - well) * 0.5;
                            let well_bg = if *active {
                                d2d_rgba(pal.widget_blue, if is_dark { 0.24 } else { 0.16 })
                            } else {
                                d2d_rgba(pal.text_secondary, if is_dark { 0.12 } else { 0.10 })
                            };
                            d2d.fill_rrect(wl, wt, wl + well, wt + well, sf(8.0), well_bg);
                            let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E713}');
                            d2d.draw_glyph(
                                ch,
                                d2d_rect(wl, wt, wl + well, wt + well),
                                sf(14.0),
                                if *active { sel_fg } else { muted_fg },
                            );
                            let tl = wl + well + sf(9.0);
                            let tr = left + twf - sf(8.0);
                            d2d.draw_text(
                                title,
                                d2d_rect(tl, top + sf(9.0), tr, top + sf(27.0)),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                if *active { sel_fg } else { text_fg },
                                false,
                            );
                            d2d.draw_text(
                                state_lbl,
                                d2d_rect(tl, top + sf(28.0), tr, top + tile_hf - sf(8.0)),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                        }
                        y += rows * tile_h + (rows - 1).max(0) * gap + s(6.0);
                    }
                    FlyoutBlock::GlyphStatRow {
                        glyph,
                        glyph_color,
                        icon,
                        label,
                        detail,
                        value,
                    } => {
                        let h = s(30.0);
                        let hf = h as f32;
                        let icon_sz = sf(20.0);
                        let it = yf + (hf - icon_sz) * 0.5;
                        if let Some(ic) = icon {
                            d2d.draw_bgra_bitmap(
                                ic.width,
                                ic.height,
                                &ic.bgra,
                                d2d_rect(pad_f, it, pad_f + icon_sz, it + icon_sz),
                            );
                        } else {
                            let well_sz = sf(22.0);
                            let wt = yf + (hf - well_sz) * 0.5;
                            let icon_rgb = system_ink.unwrap_or(*glyph_color);
                            d2d.fill_rrect(
                                pad_f,
                                wt,
                                pad_f + well_sz,
                                wt + well_sz,
                                sf(6.0),
                                d2d_rgba(icon_rgb, if is_dark { 0.15 } else { 0.12 }),
                            );
                            let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E706}');
                            d2d.draw_glyph(
                                ch,
                                d2d_rect(pad_f, wt, pad_f + well_sz, wt + well_sz),
                                sf(12.0),
                                d2d_rgba(icon_rgb, 1.0),
                            );
                        }
                        let text_l = pad_f + sf(22.0) + sf(9.0);
                        let combined = match detail {
                            Some(d) if !d.is_empty() => format!("{label} · {d}"),
                            _ => label.clone(),
                        };
                        // Values (rates, totals) keep their whole text and the label
                        // trims instead; short values keep the original 78 DIP column.
                        let val_w = if value.is_empty() {
                            0.0
                        } else {
                            let label_w = d2d
                                .measure_text_width(
                                    &combined,
                                    sf(12.0),
                                    DWRITE_FONT_WEIGHT_MEDIUM,
                                    false,
                                )
                                .unwrap_or(0.0);
                            let value_w = d2d
                                .measure_text_width(
                                    value,
                                    sf(12.0),
                                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                    true,
                                )
                                .unwrap_or(0.0);
                            row_value_width(
                                pad_f + content_wf - text_l,
                                label_w + sf(8.0),
                                (value_w + sf(2.0)).max(sf(78.0)),
                                ROW_LABEL_SHARE,
                            )
                        };
                        let mid_r = pad_f + content_wf - val_w;
                        d2d.draw_text(
                            &combined,
                            d2d_rect(text_l, yf, mid_r, yf + hf),
                            sf(12.0),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        d2d.draw_text(
                            value,
                            d2d_rect(mid_r, yf, pad_f + content_wf, yf + hf),
                            sf(12.0),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Right,
                            text_fg,
                            true,
                        );
                        y += h;
                    }
                    FlyoutBlock::GlyphActionRow {
                        id,
                        glyph,
                        glyph_color,
                        title,
                        subtitle,
                        badge,
                    } => {
                        let h = if subtitle.is_some() { s(44.0) } else { s(38.0) };
                        let hf = h as f32;
                        let hovered = hovered_id == Some(*id);
                        d2d.fill_rrect_bordered(
                            pad_f,
                            yf,
                            pad_f + content_wf,
                            yf + hf,
                            card_r,
                            if hovered { hover_bg } else { card_bg },
                            if hovered { border_col } else { subtle_border },
                            1.0,
                        );
                        let well = sf(28.0);
                        let wl = pad_f + sf(8.0);
                        let wt = yf + (hf - well) * 0.5;
                        d2d.fill_rrect(
                            wl,
                            wt,
                            wl + well,
                            wt + well,
                            sf(7.0),
                            d2d_rgba(*glyph_color, if is_dark { 0.16 } else { 0.13 }),
                        );
                        let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E8B7}');
                        d2d.draw_glyph(
                            ch,
                            d2d_rect(wl, wt, wl + well, wt + well),
                            sf(14.0),
                            d2d_rgba(*glyph_color, 1.0),
                        );
                        let text_l = wl + well + sf(10.0);
                        let right_reserve = if badge.is_some() { sf(68.0) } else { sf(24.0) };
                        let text_r = (pad_f + content_wf - right_reserve).max(text_l + sf(40.0));
                        if let Some(sub) = subtitle {
                            d2d.draw_text(
                                title,
                                d2d_rect(text_l, yf + sf(4.0), text_r, yf + sf(22.0)),
                                sf(12.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                text_fg,
                                false,
                            );
                            d2d.draw_text(
                                sub,
                                d2d_rect(text_l, yf + sf(22.0), text_r, yf + hf - sf(4.0)),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                        } else {
                            d2d.draw_text(
                                title,
                                d2d_rect(text_l, yf, text_r, yf + hf),
                                sf(12.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                text_fg,
                                false,
                            );
                        }
                        if let Some(b) = badge {
                            d2d.draw_text(
                                b,
                                d2d_rect(text_r, yf, pad_f + content_wf - sf(22.0), yf + hf),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Right,
                                muted_fg,
                                true,
                            );
                        }
                        d2d.draw_glyph(
                            '\u{E76C}',
                            d2d_rect(
                                pad_f + content_wf - sf(22.0),
                                yf,
                                pad_f + content_wf - sf(6.0),
                                yf + hf,
                            ),
                            sf(10.0),
                            if hovered { text_fg } else { muted_fg },
                        );
                        y += h + s(5.0);
                    }
                    FlyoutBlock::StatRow { label, value } => {
                        let h = s(24.0);
                        let hf = h as f32;
                        let is_section_heading = value.is_empty();
                        let (label_size, label_weight) = if is_section_heading {
                            (sf(11.5), DWRITE_FONT_WEIGHT_SEMI_BOLD)
                        } else {
                            (sf(12.0), DWRITE_FONT_WEIGHT_NORMAL)
                        };
                        // The value keeps its whole text; the label trims first.
                        let val_w = if is_section_heading {
                            0.0
                        } else {
                            let label_w = d2d
                                .measure_text_width(label, label_size, label_weight, false)
                                .unwrap_or(0.0);
                            let value_w = d2d
                                .measure_text_width(
                                    value,
                                    sf(12.0),
                                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                    true,
                                )
                                .unwrap_or(0.0);
                            row_value_width(
                                content_wf,
                                label_w + sf(8.0),
                                value_w + sf(2.0),
                                ROW_LABEL_SHARE,
                            )
                        };
                        let value_l = pad_f + content_wf - val_w;
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, value_l, yf + hf),
                            label_size,
                            label_weight,
                            TextAlign::Left,
                            muted_fg,
                            false,
                        );
                        if !value.is_empty() {
                            d2d.draw_text(
                                value,
                                d2d_rect(value_l, yf, pad_f + content_wf, yf + hf),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Right,
                                text_fg,
                                true,
                            );
                        }
                        y += h;
                    }
                    FlyoutBlock::ProgressBar {
                        label,
                        value_text,
                        ratio,
                        tone,
                    } => {
                        let compact = label.is_empty() && value_text.is_empty();
                        let bar_top = if compact {
                            yf + sf(4.0)
                        } else {
                            d2d.draw_text(
                                label,
                                d2d_rect(pad_f, yf, pad_f + content_wf * 0.65, yf + sf(16.0)),
                                sf(11.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                            d2d.draw_text(
                                value_text,
                                d2d_rect(
                                    pad_f + content_wf * 0.5,
                                    yf,
                                    pad_f + content_wf,
                                    yf + sf(16.0),
                                ),
                                sf(11.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Right,
                                text_fg,
                                true,
                            );
                            yf + sf(21.0)
                        };
                        let bar_h = sf(6.0).max(5.0);
                        let bar_r = bar_h * 0.5;
                        d2d.fill_rrect(
                            pad_f,
                            bar_top,
                            pad_f + content_wf,
                            bar_top + bar_h,
                            bar_r,
                            track_col,
                        );
                        let fill_w = content_wf * ratio.clamp(0.0, 1.0);
                        if fill_w > sf(2.0) {
                            let meter_rgb = match tone {
                                BarTone::Accent => pal.widget_accent,
                                BarTone::Usage => design::meter_color(&pal, *ratio),
                                BarTone::Level => design::level_color(&pal, *ratio),
                            };
                            d2d.fill_rrect(
                                pad_f,
                                bar_top,
                                pad_f + fill_w.max(bar_h),
                                bar_top + bar_h,
                                bar_r,
                                d2d_rgba(meter_rgb, 1.0),
                            );
                        }
                        y += if compact { s(16.0) } else { s(34.0) };
                    }
                    FlyoutBlock::ActionRow {
                        id,
                        title,
                        subtitle,
                        badge,
                        icon,
                        destructive,
                    } => {
                        let h = if subtitle.is_some() { s(42.0) } else { s(34.0) };
                        let hf = h as f32;
                        let hovered = hovered_id == Some(*id);
                        let (fill, bd) = if hovered {
                            if *destructive {
                                (danger_bg, danger_stroke)
                            } else {
                                (hover_bg, border_col)
                            }
                        } else {
                            (card_bg, subtle_border)
                        };
                        d2d.fill_rrect_bordered(
                            pad_f,
                            yf,
                            pad_f + content_wf,
                            yf + hf,
                            pill_r,
                            fill,
                            bd,
                            1.0,
                        );

                        let mut text_left = pad_f + sf(11.0);
                        if let Some(ic) = icon {
                            let isz = sf(18.0);
                            let iy = yf + (hf - isz) * 0.5;
                            icon_bitmaps.draw_revision_icon(
                                d2d,
                                ic.width,
                                ic.height,
                                &ic.bgra,
                                d2d_rect(pad_f + sf(9.0), iy, pad_f + sf(9.0) + isz, iy + isz),
                            );
                            text_left = pad_f + sf(35.0);
                        }
                        let right_edge = pad_f + content_wf - sf(10.0);
                        let badge_text = badge.as_deref().filter(|b| !b.is_empty());
                        let badge_left = badge_text.map(|b| {
                            let badge_w = action_row_badge_width(b, content_wf, dpi);
                            (right_edge - badge_w).max(text_left + sf(48.0))
                        });
                        let right_limit = match badge_left {
                            Some(bl) => (bl - sf(8.0)).max(text_left + sf(40.0)),
                            None => right_edge,
                        };
                        d2d.draw_text(
                            title,
                            d2d_rect(
                                text_left,
                                yf + if subtitle.is_some() { sf(3.0) } else { 0.0 },
                                right_limit,
                                yf + if subtitle.is_some() { sf(21.0) } else { hf },
                            ),
                            sf(12.5),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            if *destructive { danger_fg } else { text_fg },
                            false,
                        );
                        if let Some(sub) = subtitle {
                            d2d.draw_text(
                                sub,
                                d2d_rect(text_left, yf + sf(21.0), right_limit, yf + hf - sf(3.0)),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                        }
                        if let (Some(b), Some(bl)) = (badge_text, badge_left) {
                            d2d.draw_text(
                                b,
                                d2d_rect(bl, yf, right_edge, yf + hf),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Right,
                                muted_fg,
                                true,
                            );
                        }
                        y += h + s(4.0);
                    }
                    FlyoutBlock::AppRow {
                        id,
                        title,
                        icon,
                        pin_id,
                        pinned,
                        stop_id,
                        close_id,
                    } => {
                        let [app, pin, stop, close] = app_row_targets(pad, pad + content_w, y, dpi);
                        let row_hovered = hovered_id == Some(*id)
                            || focused_id == Some(*id)
                            || hovered_id == Some(*pin_id)
                            || (*stop_id).is_some_and(|sid| hovered_id == Some(sid))
                            || (*close_id).is_some_and(|cid| hovered_id == Some(cid));
                        if row_hovered {
                            // The hover pill bleeds 4 DIP into the side margins so the
                            // icon and the action pills stay aligned with the header.
                            d2d.fill_rrect(
                                app.left as f32 - sf(4.0),
                                yf,
                                close.right as f32 + sf(4.0),
                                app.bottom as f32,
                                pill_r,
                                hover_bg,
                            );
                        }
                        let icon_size = sf(22.0);
                        let icon_x = app.left as f32;
                        let icon_y = yf + ((app.bottom - y) as f32 - icon_size) * 0.5;
                        if let Some(icon) = icon {
                            icon_bitmaps.draw_revision_icon(
                                d2d,
                                icon.width,
                                icon.height,
                                &icon.bgra,
                                d2d_rect(icon_x, icon_y, icon_x + icon_size, icon_y + icon_size),
                            );
                        } else {
                            d2d.draw_glyph(
                                '\u{E81E}',
                                d2d_rect(icon_x, icon_y, icon_x + icon_size, icon_y + icon_size),
                                sf(15.0),
                                muted_fg,
                            );
                        }
                        d2d.draw_text(
                            title,
                            d2d_rect(
                                app.left as f32 + sf(32.0),
                                yf,
                                app.right as f32 - sf(6.0),
                                app.bottom as f32,
                            ),
                            sf(12.5),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );

                        for (btn_id, rect, glyph, selected, fill, ink) in [
                            (
                                Some(*pin_id),
                                pin,
                                if *pinned { '\u{E718}' } else { '\u{E840}' },
                                *pinned,
                                sel_fill,
                                sel_fg,
                            ),
                            // Stop is the explicit force-terminate action. It uses the
                            // Power glyph (same as the "Terminate" context-menu icon)
                            // on a danger (red) fill so it reads as destructive at a
                            // glance, distinct from the graceful-close X beside it.
                            (*stop_id, stop, '\u{E7E8}', false, danger_bg, danger_fg),
                            (*close_id, close, '\u{E711}', false, hover_bg, text_fg),
                        ] {
                            let Some(btn_id) = btn_id else { continue };
                            let active = hovered_id == Some(btn_id) || focused_id == Some(btn_id);
                            // 30x30 DIP pill: full target width, 6 DIP vertical inset
                            // inside the 42 DIP row. Stop uses the danger (red) fill;
                            // graceful close stays neutral.
                            let inset = sf(6.0);
                            if active || selected {
                                d2d.fill_rrect(
                                    rect.left as f32,
                                    yf + inset,
                                    rect.right as f32,
                                    rect.bottom as f32 - inset,
                                    sf(7.0),
                                    fill,
                                );
                            }
                            d2d.draw_glyph(
                                glyph,
                                d2d_rect(
                                    rect.left as f32,
                                    yf,
                                    rect.right as f32,
                                    rect.bottom as f32,
                                ),
                                if *stop_id == Some(btn_id) {
                                    sf(13.0)
                                } else {
                                    sf(12.0)
                                },
                                if active || selected { ink } else { muted_fg },
                            );
                        }
                        y = app.bottom + s(3.0);
                    }
                    FlyoutBlock::ButtonBar(buttons) => {
                        let h = s(34.0);
                        let hf = h as f32;
                        let count = buttons.len().max(1) as i32;
                        let gap = s(6.0);
                        let bw = ((content_w - gap * (count - 1)) / count).max(s(40.0));
                        let bwf = bw as f32;
                        for (i, (id, label, primary)) in buttons.iter().enumerate() {
                            let left = (pad + (i as i32) * (bw + gap)) as f32;
                            let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
                            let (fill, bd, fg) = if *primary {
                                (
                                    if hovered && is_dark {
                                        d2d_rgba((0x2b, 0x40, 0x61), 1.0)
                                    } else {
                                        primary_fill
                                    },
                                    primary_stroke,
                                    primary_fg,
                                )
                            } else if hovered {
                                (hover_bg, border_col, text_fg)
                            } else {
                                (card_bg, subtle_border, text_fg)
                            };
                            d2d.fill_rrect_bordered(
                                left,
                                yf,
                                left + bwf,
                                yf + hf,
                                pill_r,
                                fill,
                                bd,
                                border_w,
                            );
                            d2d.draw_text(
                                label,
                                d2d_rect(left + sf(6.0), yf, left + bwf - sf(6.0), yf + hf),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Center,
                                fg,
                                false,
                            );
                        }
                        y += h + s(6.0);
                    }
                    FlyoutBlock::SeekSlider {
                        id,
                        label,
                        position_secs,
                        duration_secs,
                        ratio,
                    } => {
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, pad_f + content_wf * 0.5, yf + sf(18.0)),
                            sf(12.0),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        let times = format!(
                            "{} / {}",
                            format_clock(*position_secs),
                            format_clock(*duration_secs)
                        );
                        d2d.draw_text(
                            &times,
                            d2d_rect(
                                pad_f + content_wf * 0.5,
                                yf,
                                pad_f + content_wf,
                                yf + sf(18.0),
                            ),
                            sf(11.0),
                            DWRITE_FONT_WEIGHT_NORMAL,
                            TextAlign::Right,
                            muted_fg,
                            true,
                        );
                        let hot = hovered_id == Some(*id)
                            || dragging_slider.is_some_and(|(sid, _, seek)| sid == *id && seek);
                        draw_slider_track(
                            d2d,
                            pad_f,
                            content_wf,
                            yf + sf(29.0),
                            *ratio,
                            hover_t(*id, hot),
                            dpi,
                            track_col,
                            accent,
                            accent,
                            thumb_core,
                            thumb_halo,
                        );
                        y += s(44.0);
                    }
                    FlyoutBlock::TextInput {
                        id,
                        label,
                        value,
                        numeric,
                        ..
                    } => {
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, pad_f + content_wf, yf + sf(16.0)),
                            sf(11.0),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            muted_fg,
                            false,
                        );
                        let box_top = yf + sf(18.0);
                        let box_h = sf(32.0);
                        let editing = editing_state.as_ref().is_some_and(|(eid, _)| eid == id);
                        let hovered = hovered_id == Some(*id);
                        d2d.fill_rrect_bordered(
                            pad_f,
                            box_top,
                            pad_f + content_wf,
                            box_top + box_h,
                            pill_r,
                            if editing || hovered {
                                hover_bg
                            } else {
                                card_bg
                            },
                            if editing { accent } else { border_col },
                            if editing { 1.5 } else { 1.0 },
                        );
                        let shown = if editing {
                            let buf = editing_state
                                .as_ref()
                                .map(|(_, b)| b.as_str())
                                .unwrap_or("");
                            format!("{buf}|")
                        } else {
                            value.clone()
                        };
                        let text_rect = d2d_rect(
                            pad_f + sf(10.0),
                            box_top,
                            pad_f + content_wf - if *numeric { sf(28.0) } else { sf(10.0) },
                            box_top + box_h,
                        );
                        let input_fg = if editing { text_fg } else { muted_fg };
                        // While typing, a value wider than the box scrolls so its end
                        // (where the caret is) stays visible instead of being cut off.
                        let overflow = if editing {
                            d2d.measure_text_width(
                                &shown,
                                sf(12.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                *numeric,
                            )
                            .map_or(0.0, |width| width - (text_rect.right - text_rect.left))
                        } else {
                            0.0
                        };
                        if overflow > 0.0 {
                            unsafe {
                                d2d.target().PushAxisAlignedClip(
                                    &text_rect,
                                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                );
                            }
                            d2d.draw_text(
                                &shown,
                                d2d_rect(
                                    text_rect.left - overflow - sf(1.0),
                                    text_rect.top,
                                    text_rect.right,
                                    text_rect.bottom,
                                ),
                                sf(12.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                input_fg,
                                *numeric,
                            );
                            unsafe {
                                d2d.target().PopAxisAlignedClip();
                            }
                        } else {
                            d2d.draw_text(
                                &shown,
                                text_rect,
                                sf(12.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                input_fg,
                                *numeric,
                            );
                        }
                        if *numeric {
                            d2d.draw_glyph(
                                '\u{E916}',
                                d2d_rect(
                                    pad_f + content_wf - sf(26.0),
                                    box_top,
                                    pad_f + content_wf - sf(6.0),
                                    box_top + box_h,
                                ),
                                sf(12.0),
                                muted_fg,
                            );
                        }
                        y += s(56.0);
                    }
                    FlyoutBlock::Chart {
                        label,
                        series,
                        accent: series_accent,
                    } => {
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, pad_f + content_wf, yf + sf(16.0)),
                            sf(12.0),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        let plot_top = yf + sf(18.0);
                        let plot_h = sf(42.0);
                        let plot_bot = plot_top + plot_h;
                        d2d.draw_line(pad_f, plot_bot, pad_f + content_wf, plot_bot, sep_col, 1.0);

                        let palette_colors = [
                            *series_accent,
                            pal.widget_blue,
                            pal.warning,
                            pal.success,
                            pal.danger,
                        ];
                        for (series_idx, (_, points)) in series.iter().enumerate() {
                            if points.is_empty() {
                                continue;
                            }
                            let peak = points.iter().copied().fold(0.0f32, f32::max).max(0.01);
                            let col =
                                d2d_rgba(palette_colors[series_idx % palette_colors.len()], 1.0);
                            let px = |i: usize| {
                                pad_f
                                    + if points.len() == 1 {
                                        content_wf
                                    } else {
                                        i as f32 * content_wf / (points.len() - 1) as f32
                                    }
                            };
                            let py =
                                |v: f32| plot_bot - (v / peak).clamp(0.0, 1.0) * (plot_h - sf(3.0));
                            for i in 1..points.len() {
                                d2d.draw_line(
                                    px(i - 1),
                                    py(points[i - 1]),
                                    px(i),
                                    py(points[i]),
                                    col,
                                    sf(1.6).max(1.2),
                                );
                            }
                        }

                        // A single series is already named by the chart title; its legend
                        // would sit right above the next chart's title and read as part of it.
                        let legend = if series.len() > 1 {
                            series.as_slice()
                        } else {
                            &[]
                        };
                        let mut legend_x = pad_f;
                        for (i, (name, _)) in legend.iter().enumerate().take(3) {
                            let swatch = d2d_rgba(palette_colors[i % palette_colors.len()], 1.0);
                            d2d.fill_rrect(
                                legend_x,
                                plot_bot + sf(5.0),
                                legend_x + sf(8.0),
                                plot_bot + sf(11.0),
                                sf(2.0),
                                swatch,
                            );
                            legend_x += sf(12.0);
                            d2d.draw_text(
                                name,
                                d2d_rect(
                                    legend_x,
                                    plot_bot + sf(2.0),
                                    (legend_x + sf(80.0)).min(pad_f + content_wf),
                                    plot_bot + sf(16.0),
                                ),
                                sf(10.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                            legend_x += sf(86.0);
                            if legend_x >= pad_f + content_wf {
                                break;
                            }
                        }
                        y += s(80.0);
                    }
                    FlyoutBlock::Image {
                        glyph,
                        path,
                        pixels,
                        size_dips,
                        centered,
                    } => {
                        let sz = s(image_size_dips(*size_dips));
                        let szf = sz as f32;
                        let left = if *centered {
                            (pad + (content_w - sz).max(0) / 2) as f32
                        } else {
                            pad_f
                        };
                        let dst = d2d_rect(left, yf, left + szf, yf + szf);
                        d2d.fill_rrect_bordered(
                            left,
                            yf,
                            left + szf,
                            yf + szf,
                            card_r,
                            card_bg,
                            subtle_border,
                            1.0,
                        );
                        if let Some(decoded) = pixels.as_deref() {
                            let (w, h, bgra) = decoded;
                            // SMTC artwork is decoded premultiplied; do not premultiply
                            // twice. Letterbox non-square thumbnails instead of stretching.
                            let dst = if *w > 0 && *h > 0 {
                                let (wf, hf) = (*w as f32, *h as f32);
                                let scale = (szf / wf).min(szf / hf);
                                let (dw, dh) = (wf * scale, hf * scale);
                                let cx = left + (szf - dw) * 0.5;
                                let cy = yf + (szf - dh) * 0.5;
                                d2d_rect(cx, cy, cx + dw, cy + dh)
                            } else {
                                dst
                            };
                            d2d.draw_premultiplied_bgra_bitmap(*w, *h, bgra, dst);
                        } else if let Some(path) = path.as_deref().filter(|p| !p.is_empty()) {
                            d2d.draw_cover_image(path, dst);
                        } else {
                            let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E9AA}');
                            d2d.draw_glyph(ch, dst, szf * 0.56, text_fg);
                        }
                        y += sz + s(8.0);
                    }
                    FlyoutBlock::IconBar { buttons } => {
                        if !buttons.is_empty() {
                            let cols = buttons.len().min(4) as i32;
                            let gap = s(6.0);
                            let bw = ((content_w - gap * (cols - 1)) / cols).max(s(44.0));
                            let bwf = bw as f32;
                            let bh = s(48.0);
                            let bhf = bh as f32;
                            for (i, (id, label, glyph, active)) in buttons.iter().enumerate() {
                                let col = (i as i32) % cols;
                                let row = (i as i32) / cols;
                                let left = (pad + col * (bw + gap)) as f32;
                                let top = (y + row * (bh + gap)) as f32;
                                let hot = hovered_id == Some(*id) || focused_id == Some(*id);
                                let (fill, bd, icon_fg) = if *active {
                                    (sel_fill, sel_stroke, sel_fg)
                                } else if hot {
                                    (hover_bg, border_col, text_fg)
                                } else {
                                    (card_bg, subtle_border, muted_fg)
                                };
                                d2d.fill_rrect_bordered(
                                    left,
                                    top,
                                    left + bwf,
                                    top + bhf,
                                    pill_r,
                                    fill,
                                    bd,
                                    1.0,
                                );
                                let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E713}');
                                d2d.draw_glyph(
                                    ch,
                                    d2d_rect(left, top + sf(4.0), left + bwf, top + sf(28.0)),
                                    sf(14.5),
                                    icon_fg,
                                );
                                let label_rect = d2d_rect(
                                    left + sf(4.0),
                                    top + sf(28.0),
                                    left + bwf - sf(4.0),
                                    top + bhf - sf(4.0),
                                );
                                let label_fg = if hot || *active { text_fg } else { muted_fg };
                                // A hovered label that does not fit scrolls instead of
                                // staying cut short. Scrolling is how a cut label gets read,
                                // so it follows only the Windows animation setting, not the
                                // dock's own animation switch.
                                let overflow = if hovered_id == Some(*id)
                                    && crate::platform::win32::client_area_animations_enabled()
                                {
                                    d2d.measure_text_width(
                                        label,
                                        sf(10.0),
                                        DWRITE_FONT_WEIGHT_MEDIUM,
                                        false,
                                    )
                                    .map_or(0.0, |width| {
                                        width - (label_rect.right - label_rect.left)
                                    })
                                } else {
                                    0.0
                                };
                                if overflow > sf(0.5) {
                                    marquee_running = true;
                                    let offset =
                                        sf(marquee_offset_dips(overflow / dpi, marquee_elapsed));
                                    let start = label_rect.left - offset;
                                    unsafe {
                                        d2d.target().PushAxisAlignedClip(
                                            &label_rect,
                                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                        );
                                    }
                                    d2d.draw_text(
                                        label,
                                        d2d_rect(
                                            start,
                                            label_rect.top,
                                            label_rect.right + overflow + sf(1.0) - offset,
                                            label_rect.bottom,
                                        ),
                                        sf(10.0),
                                        DWRITE_FONT_WEIGHT_MEDIUM,
                                        TextAlign::Left,
                                        label_fg,
                                        false,
                                    );
                                    unsafe {
                                        d2d.target().PopAxisAlignedClip();
                                    }
                                } else {
                                    d2d.draw_text(
                                        label,
                                        label_rect,
                                        sf(10.0),
                                        DWRITE_FONT_WEIGHT_MEDIUM,
                                        TextAlign::Center,
                                        label_fg,
                                        false,
                                    );
                                }
                            }
                            let rows = buttons.len().div_ceil(cols as usize) as i32;
                            y += rows * bh + (rows - 1).max(0) * gap + s(6.0);
                        }
                    }
                    FlyoutBlock::Separator => {
                        let sy = yf + sf(7.0);
                        d2d.draw_line(pad_f, sy, pad_f + content_wf, sy, sep_col, 1.0);
                        y += s(14.0);
                    }
                    FlyoutBlock::Note(text) => {
                        let h = note_height_px(text, dpi, content_w);
                        d2d.draw_wrapped_text(
                            text,
                            d2d_rect(pad_f, yf, pad_f + content_wf, yf + h as f32),
                            sf(NOTE_TEXT_DIPS),
                            sf(text_line_dips(NOTE_TEXT_DIPS)),
                            NOTE_TEXT_WEIGHT,
                            muted_fg,
                        );
                        y += h;
                    }
                    FlyoutBlock::InfoRow { label, value } => {
                        let h = info_row_height_px(value, dpi, content_w);
                        let label_h = sf(text_line_dips(INFO_LABEL_TEXT_DIPS));
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, pad_f + content_wf, yf + label_h),
                            sf(INFO_LABEL_TEXT_DIPS),
                            DWRITE_FONT_WEIGHT_NORMAL,
                            TextAlign::Left,
                            muted_fg,
                            false,
                        );
                        d2d.draw_wrapped_text(
                            value,
                            d2d_rect(
                                pad_f,
                                yf + label_h,
                                pad_f + content_wf,
                                yf + h as f32 - sf(6.0),
                            ),
                            sf(INFO_VALUE_TEXT_DIPS),
                            sf(text_line_dips(INFO_VALUE_TEXT_DIPS)),
                            INFO_VALUE_TEXT_WEIGHT,
                            text_fg,
                        );
                        y += h;
                    }
                    FlyoutBlock::BlankRows(rows) => y += s(30.0) * *rows as i32,
                }
            }
            // Where a dragged row would land.
            if let Some(drag) = row_drag
                && let Some(to) = drag.to
                && let Some(line_y) =
                    reorder_line_y(&group_rows(targets, drag.group), drag.from, to, s(4.0))
            {
                let ly = (line_y - scroll_y) as f32;
                d2d.draw_line(
                    pad_f + sf(4.0),
                    ly,
                    pad_f + content_wf - sf(4.0),
                    ly,
                    accent,
                    sf(2.0),
                );
            }
            if let Some(index) = keyboard_index
                && let Some(t) = targets.get(index)
            {
                d2d.stroke_rrect(
                    t.rect.left as f32 + sf(1.0),
                    (t.rect.top - scroll_y) as f32 + sf(1.0),
                    t.rect.right as f32 - sf(1.0),
                    (t.rect.bottom - scroll_y) as f32 - sf(1.0),
                    pill_r,
                    accent,
                    1.5,
                );
            }
            unsafe {
                d2d.target().PopAxisAlignedClip();
            }

            // Thin anti-aliased scrollbar thumb when content overflows.
            if max_s > 0 && content_h_px > 0 {
                let track_h = viewport_h_px as f32;
                // A work-area-capped viewport can be shorter than the 24 DIP minimum
                // thumb; `clamp` panics when min > max.
                let thumb_h =
                    (track_h * track_h / content_h_px as f32).clamp(sf(24.0).min(track_h), track_h);
                let ratio = scroll_y as f32 / max_s as f32;
                let thumb_top = content_top_px as f32 + (track_h - thumb_h) * ratio;
                let sb_w = sf(4.0).max(3.0);
                let sb_left = wf - sf(7.5);
                d2d.fill_rrect(
                    sb_left,
                    thumb_top,
                    sb_left + sb_w,
                    thumb_top + thumb_h,
                    sb_w * 0.5,
                    scroll_col,
                );
            }

            // Non-glass / glass-fallback popups: one crisp border on whole pixels,
            // radius matching Win11 `DWMWCP_ROUND` (DWM's own border is disabled).
            if !use_spatial_glass {
                d2d.stroke_rrect(
                    0.0,
                    0.0,
                    wf,
                    h as f32,
                    sf(8.0),
                    d2d_rgba(border.rgb, 1.0),
                    (border.width_dips * dpi).round(),
                );
            }
        };
        paint_buffered_d2d(self.hwnd, &mut self.buffer, self.dcomp_fg.as_mut(), draw);
        self.marquee_active = marquee_running;
        if marquee_running {
            self.sync_hover_animation();
        }
    }
}

unsafe fn paint_atmosphere_header(
    d2d: &DcD2d,
    width: f32,
    dpi: f32,
    scene: SurfaceAtmosphere,
    sky: crate::widgets::media_ambient::AmbientPalette,
    dark: bool,
) -> windows::core::Result<()> {
    use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
    use windows::Win32::Graphics::Direct2D::*;
    use windows_numerics::{Matrix3x2, Vector2};
    let target = d2d.target();
    let height = 150.0 * dpi;
    let bounds = d2d_rect(0.0, 0.0, width, height);
    // SAFETY: the render target stays bound for the entire paint callback. All fallible
    // layer setup completes before PushLayer and the original transform is restored.
    unsafe {
        let gradient = |stops: &[D2D1_GRADIENT_STOP],
                        x,
                        y|
         -> windows::core::Result<ID2D1LinearGradientBrush> {
            let collection = target.CreateGradientStopCollection(
                stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2::default(),
                    endPoint: Vector2 { X: x, Y: y },
                },
                None,
                &collection,
            )
        };
        let stops = [0.0, 0.52, 1.0]
            .into_iter()
            .zip(sky.colors)
            .map(|(position, rgb)| D2D1_GRADIENT_STOP {
                position,
                color: d2d_rgba(rgb, 1.0),
            })
            .collect::<Vec<_>>();
        let wash = gradient(&stops, width, height)?;
        let fade = gradient(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: d2d_rgba((255, 255, 255), 1.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: d2d_rgba((255, 255, 255), 0.0),
                },
            ],
            0.0,
            height,
        )?;
        let layer = target.CreateLayer(None)?;
        let mut params = D2D1_LAYER_PARAMETERS {
            contentBounds: bounds,
            opacity: if dark { 0.42 } else { 0.26 },
            maskTransform: Matrix3x2::identity(),
            opacityBrush: std::mem::ManuallyDrop::new(Some(fade.into())),
            ..Default::default()
        };
        target.PushLayer(&params, &layer);
        target.FillRectangle(&bounds, &wash);
        target.PopLayer();
        std::mem::ManuallyDrop::drop(&mut params.opacityBrush);
        if matches!(scene, SurfaceAtmosphere::Prayer(_)) {
            draw_header_motif(
                d2d,
                (width - 48.0 * dpi, 48.0 * dpi),
                2.0 * dpi,
                scene,
                sky,
                dark,
            )?;
        }
        Ok(())
    }
}

fn draw_header_motif(
    d2d: &DcD2d,
    (x, y): (f32, f32),
    scale: f32,
    scene: SurfaceAtmosphere,
    sky: crate::widgets::media_ambient::AmbientPalette,
    dark: bool,
) -> windows::core::Result<()> {
    use windows_numerics::Matrix3x2;
    let target = d2d.target();
    // SAFETY: the bound render target outlives its temporary transform, restored even on failure.
    unsafe {
        let mut previous = Matrix3x2::default();
        target.GetTransform(&mut previous);

        target.SetTransform(&Matrix3x2 {
            M11: scale,
            M22: scale,
            M31: x,
            M32: y,
            ..Default::default()
        });
        let motif = crate::dock::dcomp::draw_atmosphere_motif(
            d2d.factory(),
            target,
            0.0,
            0.0,
            scene,
            sky,
            dark,
            0.26,
        );
        target.SetTransform(&previous);
        motif
    }
}
