// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::undocumented_unsafe_blocks)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or)]
use crate::dock::dynamic_island::SurfaceAtmosphere;
use crate::ui::flyout::*;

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
        let surface_atmosphere = matches!(
            self.spec.atmosphere,
            Some(
                SurfaceAtmosphere::Clock(_)
                    | SurfaceAtmosphere::SpecialDay(_)
                    | SurfaceAtmosphere::Weather(..)
                    | SurfaceAtmosphere::WorldClock { .. }
                    | SurfaceAtmosphere::Caffeine(_)
                    | SurfaceAtmosphere::Market(_)
                    | SurfaceAtmosphere::Calendar(_)
                    | SurfaceAtmosphere::Privacy(_)
            )
        );
        let finance = matches!(
            self.spec.atmosphere,
            Some(SurfaceAtmosphere::Finance { .. })
        );
        let analytics_header =
            matches!(self.spec.atmosphere, Some(SurfaceAtmosphere::Analytics(_)));
        let true_black = (surface_atmosphere || analytics_header)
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
        } else if surface_atmosphere && border.glass_mode {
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
        } else if finance {
            d2d_rgba(SurfaceAtmosphere::glass_base(is_dark), 0.74)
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
        let builtin_header = atmosphere.filter(|(scene, _)| scene.has_builtin_header());
        let header_title_fg =
            builtin_header.map(|_| d2d_rgba(SurfaceAtmosphere::ink(is_dark), 1.0));
        let header_subtitle_fg =
            builtin_header.map(|_| d2d_rgba(SurfaceAtmosphere::builtin_subtitle_ink(is_dark), 1.0));
        // Preserve theme-pack text pairs on calendar cells, tiles and forecast rows.
        // The bespoke Uptime / ColorSwatch washes ride the header like Prayer: their
        // hero and row text uses the atmosphere ink for AA contrast in both themes.
        let ink = if matches!(
            spec.atmosphere,
            Some(
                SurfaceAtmosphere::Prayer(_)
                    | SurfaceAtmosphere::Finance { .. }
                    | SurfaceAtmosphere::Analytics(_)
                    | SurfaceAtmosphere::Uptime(_)
                    | SurfaceAtmosphere::ColorSwatch { .. }
                    | SurfaceAtmosphere::MediaCover { .. }
                    | SurfaceAtmosphere::Calendar(_)
                    | SurfaceAtmosphere::Privacy(_),
            )
        ) || (surface_atmosphere && !themed)
        {
            header_ink
        } else {
            system_ink
        };
        let text_fg = d2d_rgba(ink.unwrap_or(pal.text_primary), 1.0);
        let muted_fg = d2d_rgba(ink.unwrap_or(pal.text_secondary), 1.0);
        let dim_fg = if matches!(
            spec.atmosphere,
            Some(SurfaceAtmosphere::Clock(_) | SurfaceAtmosphere::SpecialDay(_))
        ) {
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
        // Falling rain/snow only with the OS animation preference on and no
        // high-contrast colours forced.
        let precipitation = super::weather_fx::precipitation(spec)
            .filter(|_| system_ink.is_none() && !self.closing)
            .filter(|_| crate::platform::win32::client_area_animations_enabled());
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

            if let Some((SurfaceAtmosphere::Weather(..), sky)) = atmosphere {
                super::weather_fx::paint_body_tint(d2d, wf, h as f32, &sky, is_dark);
                if let Some(kind) = precipitation {
                    super::weather_fx::paint_precipitation(d2d, wf, h as f32, dpi, kind, is_dark);
                }
            }
            if let Some((scene, sky)) = atmosphere {
                let progress = builtin_motif_progress(spec);
                // SAFETY: all brushes and the temporary layer belong to the current DC render target.
                unsafe {
                    let _painted = paint_atmosphere_header(
                        d2d,
                        wf,
                        dpi,
                        scene,
                        sky,
                        is_dark,
                        progress,
                        !spec.title.is_empty(),
                    );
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

            // Header title + optional subtitle. Reserve a right-hand pocket only for
            // Prayer and Calendar motifs (Clock and Weather render beside the hero).
            let has_header_motif = matches!(
                spec.atmosphere,
                Some(SurfaceAtmosphere::Prayer(_) | SurfaceAtmosphere::Calendar(_))
            );
            let header_right = if has_header_motif {
                wf - sf(54.0)
            } else {
                wf - pad_f
            };
            if !spec.title.is_empty() {
                d2d.draw_text(
                    &spec.title,
                    d2d_rect(pad_f, pad_f, header_right, pad_f + sf(22.0)),
                    sf(14.5),
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    TextAlign::Left,
                    header_title_fg.unwrap_or(text_fg),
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
                        let is_tray_row = stop_id.is_some() || close_id.is_some();
                        if active == Some(*pin_id) && is_tray_row {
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
                        d2d_rect(pad_f, pad_f + sf(23.0), header_right, pad_f + sf(41.0)),
                        sf(11.5),
                        DWRITE_FONT_WEIGHT_NORMAL,
                        TextAlign::Left,
                        header_subtitle_fg.unwrap_or(muted_fg),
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
                        // A meta starting with U+E000 is a brand badge (YouTube logo).
                        let brand_meta = right_meta
                            .as_deref()
                            .and_then(|m| m.strip_prefix('\u{E000}'));
                        // Sized to the brand text so "YouTube" is never cut short.
                        let brand_pill_w = brand_meta.map(|brand| {
                            (sf(8.0 + 17.0 + 5.0 + 10.0)
                                + d2d.measure_text_width(
                                    brand,
                                    sf(12.0),
                                    DWRITE_FONT_WEIGHT_BOLD,
                                    true,
                                ))
                            .min(content_wf * 0.5)
                        });
                        // A meta starting with U+E001 is a profile hero of a YT Studio
                        // page: `page<US>count<US>count label`. The channel picture leads,
                        // the channel name follows, and the count stands on the right.
                        let profile = right_meta
                            .as_deref()
                            .and_then(|m| m.strip_prefix('\u{E001}'))
                            .map(|m| {
                                let mut parts = m.split('\u{1F}');
                                (
                                    parts.next().unwrap_or_default(),
                                    parts.next().unwrap_or_default(),
                                    parts.next().unwrap_or_default(),
                                )
                            });
                        let profile_count_w = profile.map(|(_, count, label)| {
                            d2d.measure_text_width(count, sf(22.0), DWRITE_FONT_WEIGHT_BOLD, true)
                                .max(d2d.measure_text_width(
                                    label,
                                    sf(11.5),
                                    DWRITE_FONT_WEIGHT_NORMAL,
                                    true,
                                ))
                                .min(content_wf * 0.4)
                        });
                        let right_limit = if let Some(w) = brand_pill_w {
                            pad_f + content_wf - w - sf(6.0)
                        } else if let Some(w) = profile_count_w {
                            pad_f + content_wf - w - sf(12.0)
                        } else if right_meta.is_some() {
                            pad_f + content_wf - sf(68.0)
                        } else {
                            pad_f + content_wf
                        };
                        // The YT Studio brand hero leads with the channel picture.
                        let mut value_left = pad_f;
                        if brand_meta.is_some()
                            && let Some(avatar) = crate::widgets::telemetry::yt_studio_cache()
                                .lock()
                                .ok()
                                .and_then(|c| c.data.as_ref().and_then(|d| d.avatar.clone()))
                        {
                            let (w, h, bgra) = &*avatar;
                            let side = val_h as f32;
                            d2d.draw_premultiplied_bgra_bitmap(
                                *w,
                                *h,
                                bgra,
                                d2d_rect(pad_f, yf, pad_f + side, yf + side),
                            );
                            d2d.stroke_circle(
                                pad_f + side * 0.5,
                                yf + side * 0.5,
                                side * 0.5,
                                d2d_rgba((0xff, 0x00, 0x33), 0.55),
                                sf(1.5),
                            );
                            value_left += side + sf(10.0);
                        }
                        let mut pt = pt;
                        if let Some((page, count, count_label)) = profile {
                            let kick = page == "kick";
                            let avatar = crate::widgets::telemetry::yt_studio_cache()
                                .lock()
                                .ok()
                                .and_then(|c| {
                                    c.data.as_ref().and_then(|d| {
                                        if kick {
                                            d.kick_profile.as_ref()?.avatar.clone()
                                        } else {
                                            d.avatar.clone()
                                        }
                                    })
                                });
                            let side = val_h as f32;
                            let ring = if kick {
                                (0x53, 0xfc, 0x18)
                            } else {
                                (0xff, 0x00, 0x33)
                            };
                            if let Some(avatar) = avatar {
                                let (w, h, bgra) = &*avatar;
                                d2d.draw_premultiplied_bgra_bitmap(
                                    *w,
                                    *h,
                                    bgra,
                                    d2d_rect(pad_f, yf, pad_f + side, yf + side),
                                );
                            } else {
                                d2d.fill_rrect(
                                    pad_f,
                                    yf,
                                    pad_f + side,
                                    yf + side,
                                    side * 0.5,
                                    d2d_rgba(ring, 0.18),
                                );
                            }
                            d2d.stroke_circle(
                                pad_f + side * 0.5,
                                yf + side * 0.5,
                                side * 0.5,
                                d2d_rgba(ring, 0.65),
                                sf(1.5),
                            );
                            value_left = pad_f + side + sf(12.0);
                            // The count on the right, its label under it.
                            let count_left = right_limit + sf(12.0);
                            let mid = yf + side * 0.5;
                            d2d.draw_text(
                                count,
                                d2d_rect(
                                    count_left,
                                    mid - sf(17.0),
                                    pad_f + content_wf,
                                    mid + sf(5.0),
                                ),
                                sf(22.0),
                                DWRITE_FONT_WEIGHT_BOLD,
                                TextAlign::Right,
                                hero_fg,
                                true,
                            );
                            d2d.draw_text(
                                count_label,
                                d2d_rect(
                                    count_left,
                                    mid + sf(5.0),
                                    pad_f + content_wf,
                                    mid + sf(20.0),
                                ),
                                sf(11.5),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Right,
                                hero_sub,
                                true,
                            );
                            // The channel name sits beside the picture at a calmer size and
                            // shrinks to fit before it is cut short.
                            pt = 26.0;
                            let room = right_limit - value_left;
                            let wide = d2d.measure_text_width(
                                value,
                                sf(pt),
                                DWRITE_FONT_WEIGHT_BOLD,
                                true,
                            );
                            if wide > room && wide > 0.0 {
                                pt = (pt * room / wide).max(20.0);
                            }
                        }
                        d2d.draw_text(
                            value,
                            d2d_rect(value_left, yf, right_limit, yf + val_h as f32),
                            sf(pt),
                            DWRITE_FONT_WEIGHT_BOLD,
                            align,
                            hero_fg,
                            true,
                        );
                        if let Some(brand) = brand_meta {
                            let pill_w = brand_pill_w.unwrap_or(sf(92.0));
                            let pill_h = sf(24.0);
                            let pl = pad_f + content_wf - pill_w;
                            let pt_y = yf + ((val_h as f32) - pill_h) * 0.5;
                            let red = (0xff, 0x00, 0x33);
                            d2d.fill_rrect_bordered(
                                pl,
                                pt_y,
                                pl + pill_w,
                                pt_y + pill_h,
                                sf(7.0),
                                d2d_rgba(red, if is_dark { 0.16 } else { 0.10 }),
                                d2d_rgba(red, 0.55),
                                1.0,
                            );
                            // The YouTube mark: a red rounded tile with a white play triangle.
                            let (lw, lh) = (sf(17.0), sf(12.0));
                            let lx = pl + sf(8.0);
                            let ly = pt_y + (pill_h - lh) * 0.5;
                            d2d.fill_rrect(lx, ly, lx + lw, ly + lh, sf(3.5), d2d_rgba(red, 1.0));
                            d2d.draw_glyph(
                                '\u{F5B0}',
                                d2d_rect(lx, ly, lx + lw, ly + lh),
                                sf(7.0),
                                d2d_rgba((0xff, 0xff, 0xff), 1.0),
                            );
                            d2d.draw_text(
                                brand,
                                d2d_rect(lx + lw + sf(5.0), pt_y, pl + pill_w, pt_y + pill_h),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_BOLD,
                                TextAlign::Left,
                                if is_dark {
                                    d2d_rgba((0xff, 0xff, 0xff), 0.95)
                                } else {
                                    d2d_rgba((0x0f, 0x0f, 0x0f), 0.95)
                                },
                                true,
                            );
                        } else if let Some(meta) = right_meta.as_ref().filter(|_| profile.is_none())
                        {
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
                        if *glyph == crate::ui::flyout::HERO_BRAND_TWITCH {
                            // The Twitch brand tile: the white mark on the brand purple.
                            d2d.fill_rrect(
                                pad_f,
                                yf,
                                pad_f + well,
                                yf + well,
                                sf(12.0),
                                d2d_rgba(crate::design::brand_paths::TWITCH_TILE_COLOR, 1.0),
                            );
                            let inset = sf(10.0);
                            let _ = unsafe {
                                crate::design::brand_paths::draw_path_data_logo(
                                    d2d.factory(),
                                    d2d.target(),
                                    crate::design::brand_paths::TWITCH_TILE_PATH,
                                    d2d_rect(
                                        pad_f + inset,
                                        yf + inset,
                                        pad_f + well - inset,
                                        yf + well - inset,
                                    ),
                                    (0xff, 0xff, 0xff),
                                    1.0,
                                )
                            };
                        } else {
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
                            if let Some(path) = crate::ui::flyout::hero_brand_path(*glyph) {
                                let inset = sf(11.0);
                                let _ = unsafe {
                                    crate::design::brand_paths::draw_path_data_logo(
                                        d2d.factory(),
                                        d2d.target(),
                                        path,
                                        d2d_rect(
                                            pad_f + inset,
                                            yf + inset,
                                            pad_f + well - inset,
                                            yf + well - inset,
                                        ),
                                        icon_rgb,
                                        1.0,
                                    )
                                };
                            } else {
                                let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E706}');
                                d2d.draw_glyph(
                                    ch,
                                    d2d_rect(pad_f, yf, pad_f + well, yf + well),
                                    sf(22.0),
                                    d2d_rgba(icon_rgb, 1.0),
                                );
                            }
                        }

                        let art_reserve = 0.0;
                        // Size the right-hand value by measurement: the largest face whose
                        // text fits half the row wins, so prices and status strings are
                        // never clipped at a fixed 82 DIP box.
                        let right_cap = content_wf * 0.5;
                        let (rv_size, right_w) =
                            right_value.as_deref().map_or((sf(26.0), 0.0), |rv| {
                                let rv = rv.split('\n').next().unwrap_or(rv);
                                let sizes = [26.0, 20.0, 16.0, 13.0];
                                let mut chosen = (sf(sizes[sizes.len() - 1]), right_cap);
                                for size in sizes {
                                    let width = d2d.measure_text_width(
                                        rv,
                                        sf(size),
                                        DWRITE_FONT_WEIGHT_BOLD,
                                        true,
                                    ) + sf(8.0);
                                    if width <= right_cap {
                                        chosen = (sf(size), width.max(sf(40.0)));
                                        break;
                                    }
                                }
                                chosen
                            });
                        let text_l = pad_f + well + sf(12.0);
                        let text_r =
                            (pad_f + content_wf - right_w - art_reserve).max(text_l + sf(40.0));
                        let value_l = text_r;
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
                        if let Some(rv) = right_value
                            && finance
                        {
                            let right = pad_f + content_wf;
                            let left = value_l + sf(6.0);
                            let rim = system_ink
                                .or_else(|| atmosphere.map(|(_, sky)| sky.accent))
                                .unwrap_or(*glyph_color);
                            d2d.fill_rrect_bordered(
                                left,
                                yf,
                                right,
                                yf + sf(20.0),
                                sf(10.0),
                                d2d_rgba(rim, 0.10),
                                d2d_rgba(rim, 0.35),
                                1.0,
                            );
                            d2d.draw_text(
                                rv,
                                d2d_rect(left + sf(6.0), yf, right - sf(6.0), yf + sf(20.0)),
                                sf(10.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Center,
                                hero_fg,
                                false,
                            );
                        } else if let Some((top, under)) =
                            right_value.as_deref().and_then(|rv| rv.split_once('\n'))
                        {
                            // Main value raised, a smaller line under it.
                            let split = yf + well * 0.66;
                            d2d.draw_text(
                                top,
                                d2d_rect(value_l, yf - sf(4.0), pad_f + content_wf, split),
                                rv_size.min(sf(24.0)),
                                DWRITE_FONT_WEIGHT_BOLD,
                                TextAlign::Right,
                                hero_fg,
                                true,
                            );
                            d2d.draw_text(
                                under,
                                d2d_rect(value_l, split, pad_f + content_wf, yf + well + sf(4.0)),
                                sf(13.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Right,
                                hero_sub,
                                true,
                            );
                        } else if let Some(rv) = right_value {
                            d2d.draw_text(
                                rv,
                                d2d_rect(value_l, yf, pad_f + content_wf, yf + well),
                                rv_size,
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
                        view,
                        prev_year_id,
                        prev_month_id,
                        title_id,
                        next_month_id,
                        next_year_id,
                        day_id_base,
                        marked_cells,
                        note_cells,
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
                        let decade_start = (*year / 10) * 10;
                        let title_str = match view {
                            CalendarView::Days => {
                                telemetry::format_month_year(loc::language(), *year, *month)
                            }
                            CalendarView::Months => year.to_string(),
                            CalendarView::Years => {
                                format!("{decade_start} \u{2013} {}", decade_start + 9)
                            }
                        };
                        d2d.draw_text(
                            &title_str,
                            d2d_rect(tl, yf, tr, yf + nav_hf),
                            sf(design::fonts::scaled_role_size(
                                design::tokens::TypeRole::ChipPrimary,
                            )),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Center,
                            text_fg,
                            true,
                        );
                        y += nav_h + s(8.0);

                        let sel_tint = d2d_rgba(pal.widget_blue, if is_dark { 0.16 } else { 0.12 });
                        let amber_dot = d2d_rgba(pal.warning, 1.0);

                        match view {
                            CalendarView::Days => {
                                // Weekday headers follow the user's culture (`FirstDayOfWeek`).
                                let cell_w = content_w / 7;
                                let first_day = telemetry::first_day_of_week();
                                let order = calendar_weekday_order(first_day);
                                for (i, &dow_idx) in order.iter().enumerate() {
                                    let dow = weekday_short_label(dow_idx);
                                    let cl = (pad + (i as i32) * cell_w) as f32;
                                    let cr = (pad + ((i as i32) + 1) * cell_w) as f32;
                                    let is_weekend = matches!(dow_idx, 0 | 6);
                                    let hdr_fg = if is_weekend { dim_fg } else { muted_fg };
                                    d2d.draw_text(
                                        &dow,
                                        d2d_rect(cl, y as f32, cr, y as f32 + sf(18.0)),
                                        sf(10.5),
                                        DWRITE_FONT_WEIGHT_MEDIUM,
                                        TextAlign::Center,
                                        hdr_fg,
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
                                    let is_sel = selected.is_some_and(|sel| sel == (cy, cm, cd))
                                        && !is_today;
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
                                            sel_tint,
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
                                    let has_note = note_cells & (1 << cell) != 0;
                                    let has_rem = marked_cells & (1 << cell) != 0;
                                    let dot_y = b - sf(3.8);
                                    let dot_r = sf(1.8);
                                    let cx = (l + r) / 2.0;
                                    let note_col = if is_today { primary_fg } else { accent_blue };
                                    match (has_note, has_rem) {
                                        (true, true) => {
                                            d2d.fill_circle(cx - sf(2.8), dot_y, dot_r, note_col);
                                            d2d.fill_circle(cx + sf(2.8), dot_y, dot_r, amber_dot);
                                        }
                                        (true, false) => {
                                            d2d.fill_circle(cx, dot_y, dot_r, note_col);
                                        }
                                        (false, true) => {
                                            let rem_col =
                                                if is_today { primary_fg } else { amber_dot };
                                            d2d.fill_circle(cx, dot_y, dot_r, rem_col);
                                        }
                                        (false, false) => {}
                                    }
                                }
                                y += 6 * cell_h + s(6.0);
                            }
                            CalendarView::Months | CalendarView::Years => {
                                let total_h = s(20.0) + 6 * s(32.0);
                                let tile_w = content_w / 4;
                                let tile_h = total_h / 3;
                                let tile_r = sf(10.0);
                                for idx in 0..12i32 {
                                    let row = idx / 4;
                                    let col = idx % 4;
                                    let id = day_id_base + idx as u32;
                                    let is_hov = hovered_id == Some(id);
                                    let l = (pad + col * tile_w) as f32 + sf(4.0);
                                    let t = (y + row * tile_h) as f32 + sf(4.0);
                                    let r = (pad + (col + 1) * tile_w) as f32 - sf(4.0);
                                    let b = (y + (row + 1) * tile_h) as f32 - sf(4.0);

                                    let (label, is_current, is_selected, in_range) = if *view
                                        == CalendarView::Months
                                    {
                                        let m = (idx + 1) as u32;
                                        let full = telemetry::month_name(m);
                                        let short: String = full.chars().take(3).collect();
                                        (
                                            short,
                                            *year == today.0 && m == today.1,
                                            selected.is_some_and(|s| s.0 == *year && s.1 == m)
                                                && !(*year == today.0 && m == today.1),
                                            true,
                                        )
                                    } else {
                                        let yr = decade_start - 1 + idx;
                                        (
                                            yr.to_string(),
                                            yr == today.0,
                                            selected.is_some_and(|s| s.0 == yr) && yr != today.0,
                                            (decade_start..decade_start + 10).contains(&yr),
                                        )
                                    };

                                    if is_current {
                                        d2d.fill_rrect_bordered(
                                            l,
                                            t,
                                            r,
                                            b,
                                            tile_r,
                                            primary_fill,
                                            primary_stroke,
                                            border_w,
                                        );
                                    } else if is_selected {
                                        d2d.fill_rrect_bordered(
                                            l,
                                            t,
                                            r,
                                            b,
                                            tile_r,
                                            sel_tint,
                                            accent_blue,
                                            1.2,
                                        );
                                    } else if is_hov {
                                        d2d.fill_rrect(l, t, r, b, tile_r, hover_bg);
                                    } else {
                                        d2d.fill_rrect(l, t, r, b, tile_r, card_bg);
                                    }

                                    let fg = if is_current {
                                        primary_fg
                                    } else if in_range {
                                        text_fg
                                    } else {
                                        dim_fg
                                    };
                                    let weight = if is_current || is_selected {
                                        DWRITE_FONT_WEIGHT_SEMI_BOLD
                                    } else {
                                        DWRITE_FONT_WEIGHT_MEDIUM
                                    };
                                    d2d.draw_text(
                                        &label,
                                        d2d_rect(l, t, r, b),
                                        sf(12.5),
                                        weight,
                                        TextAlign::Center,
                                        fg,
                                        true,
                                    );
                                }
                                y += total_h + s(6.0);
                            }
                        }
                    }
                    FlyoutBlock::AudioSliderSection {
                        label,
                        device_name,
                        value_text,
                        ratio,
                        muted,
                        mute_id,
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

                            let (slider_l_px, slider_r_px) =
                                audio_slider_track_bounds(pad, content_w, s(24.0), dpi);
                            let slider_l = slider_l_px as f32;
                            let slider_w = (slider_r_px - slider_l_px) as f32;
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

                            // The chevron only appears when the header really opens a device picker.
                            if audio_slider_has_picker(*mute_id) {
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

                            let (slider_l_px, slider_r_px) =
                                audio_slider_track_bounds(pad, content_w, s(26.0), dpi);
                            let slider_l = slider_l_px as f32;
                            let slider_w = (slider_r_px - slider_l_px) as f32;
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
                    FlyoutBlock::BrightnessSlider {
                        slider_id,
                        name,
                        badge,
                        value_text,
                        ratio,
                        is_internal,
                        supported,
                        unavailable_hint,
                    } => {
                        let card_h = if *supported { s(64.0) } else { s(54.0) };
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
                        let icon_sz = sf(20.0);
                        let icon_l = pad_f + sf(10.0);
                        let icon_t = yf + sf(7.0);
                        let icon_bg = if *supported {
                            d2d_rgba(pal.accent, if is_dark { 0.18 } else { 0.13 })
                        } else {
                            d2d_rgba(pal.text_secondary, if is_dark { 0.14 } else { 0.12 })
                        };
                        d2d.fill_rrect(
                            icon_l,
                            icon_t,
                            icon_l + icon_sz,
                            icon_t + icon_sz,
                            sf(6.0),
                            icon_bg,
                        );
                        let mon_glyph = if *is_internal { '\u{E7F8}' } else { '\u{E7F4}' };
                        d2d.draw_glyph(
                            mon_glyph,
                            d2d_rect(icon_l, icon_t, icon_l + icon_sz, icon_t + icon_sz),
                            sf(11.0),
                            if *supported { accent } else { muted_fg },
                        );

                        let val_l = pad_f + content_wf - sf(52.0);
                        let val_r = pad_f + content_wf - sf(10.0);
                        d2d.draw_text(
                            value_text,
                            d2d_rect(val_l, yf + sf(7.0), val_r, yf + sf(27.0)),
                            sf(12.0),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Right,
                            if *supported { text_fg } else { muted_fg },
                            true,
                        );

                        let title_l = pad_f + sf(38.0);
                        let mut title_r = val_l - sf(6.0);
                        if let Some(badge_text) = badge.as_deref().filter(|b| !b.is_empty()) {
                            let badge_w =
                                action_row_badge_width(badge_text, content_wf, dpi).min(sf(68.0));
                            let badge_r = val_l - sf(6.0);
                            let badge_l = (badge_r - badge_w).max(title_l + sf(40.0));
                            if badge_r - badge_l >= sf(28.0) {
                                let badge_t = yf + sf(8.0);
                                let badge_b = badge_t + sf(18.0);
                                d2d.fill_rrect_bordered(
                                    badge_l,
                                    badge_t,
                                    badge_r,
                                    badge_b,
                                    sf(5.0),
                                    card_bg,
                                    subtle_border,
                                    1.0,
                                );
                                d2d.draw_text(
                                    badge_text,
                                    d2d_rect(badge_l, badge_t, badge_r, badge_b),
                                    sf(10.0),
                                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                    TextAlign::Center,
                                    muted_fg,
                                    false,
                                );
                                title_r = badge_l - sf(6.0);
                            }
                        }

                        d2d.draw_text(
                            name,
                            d2d_rect(title_l, yf + sf(7.0), title_r.max(title_l), yf + sf(27.0)),
                            sf(12.0),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            if *supported { text_fg } else { muted_fg },
                            false,
                        );

                        if *supported {
                            let row_top_f = yf + sf(32.0);
                            let row_h_f = sf(26.0);
                            d2d.draw_glyph(
                                '\u{E706}',
                                d2d_rect(
                                    pad_f + sf(10.0),
                                    row_top_f,
                                    pad_f + sf(30.0),
                                    row_top_f + row_h_f,
                                ),
                                sf(12.5),
                                muted_fg,
                            );
                            let slider_l = pad_f + sf(36.0);
                            let slider_w = (pad_f + content_wf - sf(10.0) - slider_l).max(sf(40.0));
                            let hot_slider = hovered_id == Some(*slider_id)
                                || dragging_slider.is_some_and(|(sid, _, _)| sid == *slider_id);
                            let slider_hot_t = hover_t(*slider_id, hot_slider);
                            draw_slider_track(
                                d2d,
                                slider_l,
                                slider_w,
                                row_top_f + sf(13.0),
                                *ratio,
                                slider_hot_t,
                                dpi,
                                track_col,
                                accent,
                                accent,
                                thumb_core,
                                thumb_halo,
                            );
                        } else if let Some(hint) = unavailable_hint.as_deref() {
                            d2d.draw_glyph(
                                '\u{E706}',
                                d2d_rect(
                                    pad_f + sf(10.0),
                                    yf + sf(30.0),
                                    pad_f + sf(30.0),
                                    yf + sf(48.0),
                                ),
                                sf(11.0),
                                muted_fg,
                            );
                            d2d.draw_text(
                                hint,
                                d2d_rect(
                                    title_l,
                                    yf + sf(30.0),
                                    pad_f + content_wf - sf(10.0),
                                    yf + sf(48.0),
                                ),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                        }

                        y += brightness_slider_height_px(*supported, dpi);
                    }
                    FlyoutBlock::AppTileGrid(tiles) => {
                        let (cols, tile_w, tile_h, gap, total_h) =
                            app_tile_grid_metrics_px(tiles.len(), content_w, dpi);
                        let tile_wf = tile_w as f32;
                        let tile_hf = tile_h as f32;
                        for (i, tile) in tiles.iter().enumerate() {
                            let col = (i % cols) as i32;
                            let row = (i / cols) as i32;
                            let left = (pad + col * (tile_w + gap)) as f32;
                            let top = (y + row * (tile_h + gap)) as f32;
                            let drag_target = row_drag
                                .is_some_and(|drag| drag.to == Some(i) || drag.id == tile.id);
                            let hovered = hovered_id == Some(tile.id)
                                || focused_id == Some(tile.id)
                                || drag_target;
                            // No mandatory tile surface: only a hover/focus
                            // fill (theme hover color + radius), never a card.
                            if hovered {
                                d2d.fill_rrect(
                                    left,
                                    top,
                                    left + tile_wf,
                                    top + tile_hf,
                                    card_r,
                                    hover_bg,
                                );
                            }
                            let cx = left + tile_wf * 0.5;
                            let icon_size = sf(36.0);
                            let icon_x = cx - icon_size * 0.5;
                            let icon_y = top + sf(8.0);
                            if let Some(icon) = &tile.icon {
                                icon_bitmaps.draw_revision_icon(
                                    d2d,
                                    icon.width,
                                    icon.height,
                                    &icon.bgra,
                                    d2d_rect(
                                        icon_x,
                                        icon_y,
                                        icon_x + icon_size,
                                        icon_y + icon_size,
                                    ),
                                );
                            } else {
                                d2d.draw_glyph(
                                    '\u{E81E}',
                                    d2d_rect(
                                        icon_x,
                                        icon_y,
                                        icon_x + icon_size,
                                        icon_y + icon_size,
                                    ),
                                    sf(20.0),
                                    muted_fg,
                                );
                            }
                            let label_y = icon_y + icon_size + sf(3.0);
                            d2d.draw_text(
                                &tile.title,
                                d2d_rect(
                                    left + sf(4.0),
                                    label_y,
                                    left + tile_wf - sf(4.0),
                                    label_y + sf(15.0),
                                ),
                                sf(11.5),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Center,
                                if hovered { text_fg } else { muted_fg },
                                false,
                            );
                            if tile.running {
                                d2d.fill_circle(
                                    cx,
                                    top + tile_hf - sf(5.0),
                                    sf(2.0),
                                    d2d_rgba(pal.widget_blue, 1.0),
                                );
                            }
                        }
                        y += total_h;
                    }
                    FlyoutBlock::MetricTiles(tiles) => {
                        let cols = metric_tile_columns(tiles.len(), dpi, content_w);
                        let tile_h = s(48.0);
                        let tile_hf = tile_h as f32;
                        let gap = s(8.0);
                        let tw = ((content_w - gap * (cols as i32 - 1)) / cols as i32).max(s(80.0));
                        for (i, (lbl, val)) in tiles.iter().enumerate() {
                            let col = (i % cols) as i32;
                            let row = (i / cols) as i32;
                            let l = (pad + col * (tw + gap)) as f32;
                            let t = (y + row * (tile_h + gap)) as f32;
                            let twf = if finance && cols == 2 && i == 2 && tiles.len() == 3 {
                                content_wf
                            } else {
                                tw as f32
                            };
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
                                sf(design::fonts::scaled_role_size(
                                    design::tokens::TypeRole::ChipPrimary,
                                )),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                text_fg,
                                true,
                            );
                        }
                        y += block_h;
                    }
                    FlyoutBlock::MetricColumns(columns) => {
                        let col_w = content_wf / columns.len().max(1) as f32;
                        for (index, (label, value)) in columns.iter().enumerate() {
                            let left = pad_f + index as f32 * col_w;
                            let inset_l = if index > 0 { left + sf(10.0) } else { left };
                            let right = (left + col_w - sf(8.0)).max(inset_l + sf(20.0));
                            if index > 0 {
                                d2d.draw_line(
                                    left,
                                    yf + sf(4.0),
                                    left,
                                    yf + sf(58.0),
                                    sep_col,
                                    1.0,
                                );
                            }
                            d2d.draw_text(
                                label,
                                d2d_rect(inset_l, yf, right, yf + sf(18.0)),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                            let avail_w = (right - inset_l).max(sf(20.0));
                            let mut val_size = 30.0_f32;
                            for candidate in [30.0, 24.0, 20.0, 16.0] {
                                val_size = candidate;
                                if d2d.measure_text_width(
                                    value,
                                    sf(candidate),
                                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                    true,
                                ) <= avail_w
                                {
                                    break;
                                }
                            }
                            d2d.draw_text(
                                value,
                                d2d_rect(inset_l, yf + sf(22.0), right, yf + sf(61.0)),
                                sf(val_size),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                text_fg,
                                true,
                            );
                        }
                        y += s(72.0);
                    }
                    FlyoutBlock::IconMetricTiles(tiles) => {
                        let rows = tiles.len().div_ceil(2) as i32;
                        let tile_h = s(50.0);
                        let tile_hf = tile_h as f32;
                        let gap = s(8.0);
                        let tw = ((content_w - gap) / 2).max(s(80.0));
                        let twf = tw as f32;
                        let well = sf(28.0);
                        for (i, (glyph, tint, lbl, val)) in tiles.iter().enumerate() {
                            let is_full_last = tiles.len() % 2 == 1 && i + 1 == tiles.len();
                            let col = if is_full_last { 0 } else { (i % 2) as i32 };
                            let row = (i / 2) as i32;
                            let l = (pad + col * (tw + gap)) as f32;
                            let w = if is_full_last { content_wf } else { twf };
                            let t = (y + row * (tile_h + gap)) as f32;
                            d2d.fill_rrect_bordered(
                                l,
                                t,
                                l + w,
                                t + tile_hf,
                                card_r,
                                card_bg,
                                subtle_border,
                                1.0,
                            );
                            let icon_rgb = system_ink.unwrap_or(*tint);
                            let well_l = l + sf(9.0);
                            let well_t = t + (tile_hf - well) * 0.5;
                            d2d.fill_rrect(
                                well_l,
                                well_t,
                                well_l + well,
                                well_t + well,
                                sf(7.0),
                                d2d_rgba(icon_rgb, if is_dark { 0.16 } else { 0.13 }),
                            );
                            let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E943}');
                            d2d.draw_glyph(
                                ch,
                                d2d_rect(well_l, well_t, well_l + well, well_t + well),
                                sf(13.0),
                                d2d_rgba(icon_rgb, 1.0),
                            );
                            let text_l = well_l + well + sf(9.0);
                            let text_r = (l + w - sf(8.0)).max(text_l + sf(20.0));
                            d2d.draw_text(
                                lbl,
                                d2d_rect(text_l, t + sf(7.0), text_r, t + sf(22.0)),
                                sf(10.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                            d2d.draw_text(
                                val,
                                d2d_rect(text_l, t + sf(22.0), text_r, t + tile_hf - sf(6.0)),
                                sf(13.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                text_fg,
                                true,
                            );
                        }
                        y += rows * tile_h + (rows - 1).max(0) * gap + s(6.0);
                    }
                    FlyoutBlock::SparkCardGrid(cards) => {
                        let inset = sf(10.0);
                        let boxes = spark_card_boxes(cards.len(), pad, content_w, y, dpi);
                        for (card, (left, top, right, bottom)) in cards.iter().zip(boxes) {
                            let (l, t) = (left as f32, top as f32);
                            let w = (right - left) as f32;
                            let card_hf = (bottom - top) as f32;
                            let hovered = card.id.is_some()
                                && (hovered_id == card.id || focused_id == card.id);
                            let (fill, stroke) = match (card.selected, hovered) {
                                (true, true) => (hover_bg, primary_stroke),
                                (true, false) => (card_bg, primary_stroke),
                                (false, true) => (hover_bg, border_col),
                                (false, false) => (card_bg, subtle_border),
                            };
                            d2d.fill_rrect_bordered(
                                l,
                                t,
                                l + w,
                                t + card_hf,
                                card_r,
                                fill,
                                stroke,
                                1.0,
                            );
                            let inner_l = l + inset;
                            let inner_r = (l + w - inset).max(inner_l + sf(24.0));
                            let inner_w = inner_r - inner_l;
                            let accent_rgb = system_ink.unwrap_or(card.accent);

                            if card.series.is_empty() {
                                // Hero-style metric card (e.g. Uptime) matching the 2x2 rhythm.
                                d2d.draw_text(
                                    &card.title,
                                    d2d_rect(inner_l, t + sf(9.0), inner_r, t + sf(24.0)),
                                    sf(11.0),
                                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                    TextAlign::Left,
                                    muted_fg,
                                    false,
                                );
                                d2d.draw_text(
                                    &card.value,
                                    d2d_rect(inner_l, t + sf(32.0), inner_r, t + sf(62.0)),
                                    sf(19.0),
                                    DWRITE_FONT_WEIGHT_BOLD,
                                    TextAlign::Left,
                                    text_fg,
                                    true,
                                );
                                if let Some(sub) = &card.subtitle {
                                    d2d.draw_text(
                                        sub,
                                        d2d_rect(
                                            inner_l,
                                            t + sf(66.0),
                                            inner_r,
                                            t + card_hf - sf(8.0),
                                        ),
                                        sf(10.5),
                                        DWRITE_FONT_WEIGHT_NORMAL,
                                        TextAlign::Left,
                                        muted_fg,
                                        false,
                                    );
                                }
                                continue;
                            }

                            // Header row: title (left), optional badge pill, value (right).
                            let measured_val_w = d2d.measure_text_width(
                                &card.value,
                                sf(12.5),
                                DWRITE_FONT_WEIGHT_BOLD,
                                true,
                            ) + sf(4.0);
                            let val_w = measured_val_w.clamp(sf(34.0), inner_w * 0.56);
                            let val_l = inner_r - val_w;
                            let title_r = if let Some(badge) = &card.badge {
                                let badge_w = sf(44.0).min((inner_w - val_w - sf(16.0)).max(0.0));
                                if badge_w >= sf(26.0) {
                                    let badge_r = val_l - sf(4.0);
                                    let badge_l = badge_r - badge_w;
                                    let badge_t = t + sf(8.0);
                                    let badge_b = t + sf(25.0);
                                    d2d.fill_rrect(
                                        badge_l,
                                        badge_t,
                                        badge_r,
                                        badge_b,
                                        sf(5.0),
                                        d2d_rgba(accent_rgb, if is_dark { 0.18 } else { 0.14 }),
                                    );
                                    d2d.draw_text(
                                        badge,
                                        d2d_rect(badge_l, badge_t, badge_r, badge_b),
                                        sf(10.0),
                                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                        TextAlign::Center,
                                        d2d_rgba(accent_rgb, 1.0),
                                        true,
                                    );
                                    (badge_l - sf(4.0)).max(inner_l + sf(20.0))
                                } else {
                                    (val_l - sf(4.0)).max(inner_l + sf(20.0))
                                }
                            } else {
                                (val_l - sf(4.0)).max(inner_l + sf(20.0))
                            };
                            d2d.draw_text(
                                &card.title,
                                d2d_rect(inner_l, t + sf(8.0), title_r, t + sf(25.0)),
                                sf(11.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Left,
                                text_fg,
                                false,
                            );
                            d2d.draw_text(
                                &card.value,
                                d2d_rect(val_l, t + sf(8.0), inner_r, t + sf(25.0)),
                                sf(12.5),
                                DWRITE_FONT_WEIGHT_BOLD,
                                TextAlign::Right,
                                d2d_rgba(accent_rgb, 1.0),
                                true,
                            );

                            // Model / capacity subtitle line.
                            if let Some(sub) = &card.subtitle {
                                d2d.draw_text(
                                    sub,
                                    d2d_rect(inner_l, t + sf(26.0), inner_r, t + sf(41.0)),
                                    sf(10.0),
                                    DWRITE_FONT_WEIGHT_NORMAL,
                                    TextAlign::Left,
                                    muted_fg,
                                    false,
                                );
                            }

                            // Inline sparkline plot.
                            let plot_top = t + sf(47.0);
                            let plot_bot = t + card_hf - sf(10.0);
                            let plot_h = (plot_bot - plot_top).max(sf(16.0));
                            let plot_mid = plot_top + plot_h * 0.5;
                            d2d.draw_line(inner_l, plot_top, inner_r, plot_top, subtle_border, 1.0);
                            d2d.draw_line(inner_l, plot_mid, inner_r, plot_mid, subtle_border, 1.0);
                            d2d.draw_line(inner_l, plot_bot, inner_r, plot_bot, sep_col, 1.0);

                            let points = &card.series;
                            let (low, raw_peak) = points
                                .iter()
                                .copied()
                                .fold((0.0f32, 0.0f32), |(lo, hi), point| {
                                    (lo.min(point), hi.max(point))
                                });
                            let high = if low >= 0.0 && raw_peak <= 1.0 {
                                raw_peak.max(0.25)
                            } else {
                                raw_peak.max(low + 0.01)
                            };
                            let col = d2d_rgba(accent_rgb, 1.0);
                            let px = |idx: usize| {
                                inner_l
                                    + if points.len() == 1 {
                                        inner_w
                                    } else {
                                        idx as f32 * inner_w / (points.len() - 1) as f32
                                    }
                            };
                            let py = |v: f32| {
                                plot_bot
                                    - ((v - low) / (high - low)).clamp(0.0, 1.0)
                                        * (plot_h - sf(3.0))
                            };
                            if points.len() == 1 {
                                d2d.fill_circle(
                                    inner_l + inner_w * 0.5,
                                    py(points[0]),
                                    sf(2.2).max(2.0),
                                    col,
                                );
                            } else {
                                for idx in 1..points.len() {
                                    d2d.draw_line(
                                        px(idx - 1),
                                        py(points[idx - 1]),
                                        px(idx),
                                        py(points[idx]),
                                        col,
                                        sf(1.6).max(1.2),
                                    );
                                }
                                if let Some(&last) = points.last() {
                                    d2d.fill_circle(
                                        px(points.len() - 1),
                                        py(last),
                                        sf(2.2).max(2.0),
                                        col,
                                    );
                                }
                            }
                        }
                        y += block_height_px_for_width(block, dpi, content_w);
                    }
                    FlyoutBlock::HeatmapGrid {
                        label,
                        palette,
                        rows,
                        cols,
                        cells,
                        less_label,
                        more_label,
                    } => {
                        let (cell_px, gap_px, card_h, total_h) =
                            heatmap_grid_metrics_px(*rows, *cols, content_w, dpi);
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, pad_f + content_wf, yf + sf(18.0)),
                            sf(12.0),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        let card_top = yf + sf(22.0);
                        let card_hf = card_h as f32;
                        d2d.fill_rrect_bordered(
                            pad_f,
                            card_top,
                            pad_f + content_wf,
                            card_top + card_hf,
                            card_r,
                            card_bg,
                            subtle_border,
                            1.0,
                        );
                        let rows_i = usize::from((*rows).max(1));
                        let cols_i = usize::from((*cols).max(1));
                        let cell_f = cell_px as f32;
                        let gap_f = gap_px as f32;
                        let grid_w =
                            cols_i as f32 * cell_f + (cols_i.saturating_sub(1)) as f32 * gap_f;
                        let grid_h =
                            rows_i as f32 * cell_f + (rows_i.saturating_sub(1)) as f32 * gap_f;
                        let ox = pad_f + (content_wf - grid_w) * 0.5;
                        let oy = card_top + sf(10.0);
                        let cr = (cell_f * 0.24).clamp(sf(1.5), sf(3.5));
                        for col in 0..cols_i {
                            for row in 0..rows_i {
                                let idx = col * rows_i + row;
                                let level = cells.get(idx).copied().unwrap_or(0).min(4);
                                let (rgb, alpha) = palette.level_rgba(level, is_dark);
                                let x = ox + col as f32 * (cell_f + gap_f);
                                let cy_cell = oy + row as f32 * (cell_f + gap_f);
                                d2d.fill_rrect(
                                    x,
                                    cy_cell,
                                    x + cell_f,
                                    cy_cell + cell_f,
                                    cr,
                                    d2d_rgba(rgb, alpha),
                                );
                            }
                        }
                        // Right-aligned Less [0][1][2][3][4] More legend.
                        let legend_y = oy + grid_h + sf(8.0);
                        let legend_h = sf(14.0);
                        let sw = sf(9.0);
                        let sw_gap = sf(3.0);
                        let swatches_w = 5.0 * sw + 4.0 * sw_gap;
                        let more_w = sf(44.0);
                        let less_w = sf(44.0);
                        let right_edge = (ox + grid_w).min(pad_f + content_wf - sf(10.0));
                        let more_l = right_edge - more_w;
                        let sw_l = more_l - sf(4.0) - swatches_w;
                        let less_l = sw_l - sf(4.0) - less_w;
                        d2d.draw_text(
                            less_label,
                            d2d_rect(less_l, legend_y, sw_l - sf(4.0), legend_y + legend_h),
                            sf(9.5),
                            DWRITE_FONT_WEIGHT_NORMAL,
                            TextAlign::Right,
                            muted_fg,
                            false,
                        );
                        let sw_top = legend_y + (legend_h - sw) * 0.5;
                        for level in 0..=4u8 {
                            let (rgb, alpha) = palette.level_rgba(level, is_dark);
                            let sx = sw_l + f32::from(level) * (sw + sw_gap);
                            d2d.fill_rrect(
                                sx,
                                sw_top,
                                sx + sw,
                                sw_top + sw,
                                sf(2.0),
                                d2d_rgba(rgb, alpha),
                            );
                        }
                        d2d.draw_text(
                            more_label,
                            d2d_rect(more_l, legend_y, right_edge, legend_y + legend_h),
                            sf(9.5),
                            DWRITE_FONT_WEIGHT_NORMAL,
                            TextAlign::Left,
                            muted_fg,
                            false,
                        );
                        y += total_h;
                    }
                    FlyoutBlock::BadgeRow {
                        id,
                        code,
                        title,
                        active,
                    } => {
                        let h = s(38.0);
                        let hf = h as f32;
                        let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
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
                        let line_h = sf(CHECK_LINE_DIPS);
                        let text_l = pad_f + sf(CHECK_HANDLE_DIPS);
                        let lines = check_row_wrapped_lines(text, dpi, content_w);
                        let text_top = yf + ((hf - lines as f32 * line_h) * 0.5).max(0.0);
                        d2d.draw_wrapped_text(
                            text,
                            d2d_rect(text_l, text_top, delete_l, yf + hf),
                            sf(CHECK_TEXT_DIPS),
                            if *active {
                                DWRITE_FONT_WEIGHT_SEMI_BOLD
                            } else {
                                DWRITE_FONT_WEIGHT_NORMAL
                            },
                            TextAlign::Left,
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
                            let hovered = hovered_id == Some(id) || focused_id == Some(id);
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
                        let status_l = pad_f + content_wf * 0.33;
                        d2d.draw_text(
                            status_label,
                            d2d_rect(status_l, yf, right_edge, yf + hf),
                            sf(11.0),
                            DWRITE_FONT_WEIGHT_NORMAL,
                            TextAlign::Right,
                            muted_fg,
                            false,
                        );
                        let dot_r = sf(3.2).max(2.5);
                        let status_w = d2d
                            .measure_text_width(
                                status_label,
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                false,
                            )
                            .min((right_edge - status_l).max(0.0));
                        let dot_x = (right_edge - status_w - sf(8.0)).max(pad_f + dot_r);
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
                            let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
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
                            let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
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
                        // Rates such as "↓ 22 KB/s  ↑ 3 KB/s" keep their whole text; short
                        // values keep the original 78 DIP column and the label trims first.
                        let val_w = if value.is_empty() {
                            0.0
                        } else {
                            let row_w = pad_f + content_wf - text_l;
                            (d2d.measure_text_width(
                                value,
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                true,
                            ) + sf(4.0))
                            .clamp(sf(78.0), (row_w * 0.62).max(sf(78.0)))
                        };
                        let mid_r = (pad_f + content_wf - val_w).max(text_l + sf(40.0));
                        // The detail (a short change such as "▲ %12") stays whole; a long
                        // label is what gets cut short.
                        let detail = detail
                            .as_deref()
                            .filter(|d| !d.is_empty())
                            .map(|d| format!(" · {d}"));
                        // A few DIPs of slack: a box exactly as wide as the measured
                        // text makes DirectWrite trim its last character.
                        let detail_w = detail.as_deref().map_or(0.0, |d| {
                            (d2d.measure_text_width(d, sf(12.0), DWRITE_FONT_WEIGHT_MEDIUM, false)
                                + sf(4.0))
                            .min((mid_r - text_l) * 0.7)
                        });
                        let label_r = (mid_r - detail_w).max(text_l + sf(24.0));
                        d2d.draw_text(
                            label,
                            d2d_rect(text_l, yf, label_r, yf + hf),
                            sf(12.0),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            text_fg,
                            true,
                        );
                        if let Some(detail) = detail.as_deref() {
                            let label_w = d2d
                                .measure_text_width(
                                    label,
                                    sf(12.0),
                                    DWRITE_FONT_WEIGHT_MEDIUM,
                                    false,
                                )
                                .min(label_r - text_l);
                            d2d.draw_text(
                                detail,
                                d2d_rect(text_l + label_w, yf, mid_r, yf + hf),
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                text_fg,
                                false,
                            );
                        }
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
                        let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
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
                    FlyoutBlock::RichActionRow {
                        id,
                        glyph,
                        glyph_color,
                        icon,
                        title,
                        subtitle,
                        badge,
                        button,
                    } => {
                        let h = if subtitle.is_some() { s(44.0) } else { s(38.0) };
                        let hf = h as f32;
                        let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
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
                        if let Some(ic) = icon {
                            icon_bitmaps.draw_revision_icon(
                                d2d,
                                ic.width,
                                ic.height,
                                &ic.bgra,
                                d2d_rect(wl, wt, wl + well, wt + well),
                            );
                        } else {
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
                        }
                        let text_l = wl + well + sf(10.0);
                        let button_w = if button.is_some() { sf(44.0) } else { sf(22.0) };
                        let right_reserve = if badge.is_some() {
                            button_w + sf(68.0)
                        } else {
                            button_w + sf(2.0)
                        };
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
                                d2d_rect(text_r, yf, pad_f + content_wf - button_w, yf + hf),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Right,
                                muted_fg,
                                true,
                            );
                        }
                        if let Some((button_id, button_glyph, button_color)) = *button {
                            let (bl, bt, br, bb) = crate::ui::flyout::layout::glyph_row_button_rect(
                                pad, y, content_w, h, dpi,
                            );
                            let button_hovered =
                                hovered_id == Some(button_id) || focused_id == Some(button_id);
                            d2d.fill_rrect(
                                bl as f32,
                                bt as f32,
                                br as f32,
                                bb as f32,
                                sf(14.0),
                                d2d_rgba(
                                    button_color,
                                    if button_hovered {
                                        0.32
                                    } else if is_dark {
                                        0.18
                                    } else {
                                        0.14
                                    },
                                ),
                            );
                            d2d.draw_glyph(
                                char::from_u32(u32::from(button_glyph)).unwrap_or('\u{E896}'),
                                d2d_rect(bl as f32, bt as f32, br as f32, bb as f32),
                                sf(12.0),
                                d2d_rgba(button_color, 1.0),
                            );
                        } else {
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
                        }
                        y += h + s(5.0);
                    }
                    FlyoutBlock::WifiNetworkRow {
                        id,
                        ssid,
                        signal_bars,
                        secured,
                        connected,
                    } => {
                        let h = s(44.0);
                        let hf = h as f32;
                        let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
                        if hovered {
                            d2d.fill_rrect(
                                pad_f,
                                yf,
                                pad_f + content_wf,
                                yf + hf,
                                sf(9.0),
                                hover_bg,
                            );
                        }
                        // Four mini bars rather than a strength label.
                        let lit = (u32::from(*signal_bars).min(5) * 4).div_ceil(5).max(1) as usize;
                        let base_y = yf + hf * 0.5 + sf(8.0);
                        for i in 0..4usize {
                            let bh = sf(5.0 + i as f32 * 3.0);
                            let bx = pad_f + sf(9.0) + i as f32 * sf(4.0);
                            let color = if i < lit {
                                text_fg
                            } else {
                                d2d_rgba(if is_dark { (255, 255, 255) } else { (0, 0, 0) }, 0.22)
                            };
                            d2d.fill_rrect(bx, base_y - bh, bx + sf(3.0), base_y, sf(1.0), color);
                        }
                        let text_l = pad_f + sf(32.0);
                        let right_reserve = if *connected {
                            sf(62.0)
                        } else if *secured {
                            sf(52.0)
                        } else {
                            sf(26.0)
                        };
                        let text_r = (pad_f + content_wf - right_reserve).max(text_l + sf(40.0));
                        d2d.draw_text(
                            ssid,
                            d2d_rect(text_l, yf, text_r, yf + hf),
                            sf(12.5),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        if *secured {
                            let right = if *connected { sf(50.0) } else { sf(44.0) };
                            d2d.draw_glyph(
                                '\u{E72E}',
                                d2d_rect(
                                    pad_f + content_wf - right,
                                    yf,
                                    pad_f + content_wf - right + sf(14.0),
                                    yf + hf,
                                ),
                                sf(11.0),
                                muted_fg,
                            );
                        }
                        if *connected {
                            let connected_label = loc::t("QuickConnected");
                            let label_w = d2d.measure_text_width(
                                &connected_label,
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                false,
                            );
                            let label_l = (pad_f + content_wf - sf(8.0) - label_w - sf(4.0))
                                .max(pad_f + content_wf * 0.45);
                            d2d.draw_text(
                                &connected_label,
                                d2d_rect(label_l, yf, pad_f + content_wf - sf(8.0), yf + hf),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Right,
                                accent,
                                false,
                            );
                        } else {
                            d2d.draw_glyph(
                                '\u{E76C}',
                                d2d_rect(
                                    pad_f + content_wf - sf(24.0),
                                    yf,
                                    pad_f + content_wf - sf(8.0),
                                    yf + hf,
                                ),
                                sf(10.0),
                                if hovered { text_fg } else { muted_fg },
                            );
                        }
                        y += h;
                    }
                    FlyoutBlock::BluetoothPeerRow {
                        id,
                        name,
                        battery,
                        glyph,
                    } => {
                        let h = s(44.0);
                        let hf = h as f32;
                        let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
                        if hovered {
                            d2d.fill_rrect(
                                pad_f,
                                yf,
                                pad_f + content_wf,
                                yf + hf,
                                sf(9.0),
                                hover_bg,
                            );
                        }
                        let kind_glyph = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E702}');
                        d2d.draw_glyph(
                            kind_glyph,
                            d2d_rect(pad_f + sf(9.0), yf, pad_f + sf(31.0), yf + hf),
                            sf(13.0),
                            muted_fg,
                        );
                        let text_l = pad_f + sf(32.0);
                        let right_reserve = if battery.is_some() {
                            sf(84.0)
                        } else {
                            sf(26.0)
                        };
                        let text_r = (pad_f + content_wf - right_reserve).max(text_l + sf(40.0));
                        d2d.draw_text(
                            name,
                            d2d_rect(text_l, yf, text_r, yf + hf),
                            sf(12.5),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        if let Some(percent) = battery {
                            let percent = (*percent).min(100);
                            d2d.draw_text(
                                &format!("{percent}%"),
                                d2d_rect(
                                    pad_f + content_wf - sf(82.0),
                                    yf,
                                    pad_f + content_wf - sf(52.0),
                                    yf + hf,
                                ),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Right,
                                muted_fg,
                                false,
                            );
                            let bx1 = pad_f + content_wf - sf(30.0);
                            let bx0 = bx1 - sf(14.0);
                            let by0 = yf + hf * 0.5 - sf(4.5);
                            let by1 = yf + hf * 0.5 + sf(4.5);
                            d2d.fill_rrect_bordered(
                                bx0,
                                by0,
                                bx1,
                                by1,
                                sf(2.0),
                                d2d_rgba((0, 0, 0), 0.0),
                                muted_fg,
                                1.0,
                            );
                            d2d.fill_rrect(
                                bx1 + sf(1.0),
                                by0 + sf(2.0),
                                bx1 + sf(3.0),
                                by1 - sf(2.0),
                                sf(1.0),
                                muted_fg,
                            );
                            let fill_w = (bx1 - bx0 - sf(2.0)) * (f32::from(percent) / 100.0);
                            if fill_w > 0.0 {
                                d2d.fill_rrect(
                                    bx0 + sf(1.0),
                                    by0 + sf(1.0),
                                    bx0 + sf(1.0) + fill_w,
                                    by1 - sf(1.0),
                                    sf(1.0),
                                    accent,
                                );
                            }
                        }
                        d2d.draw_glyph(
                            '\u{E76C}',
                            d2d_rect(
                                pad_f + content_wf - sf(24.0),
                                yf,
                                pad_f + content_wf - sf(8.0),
                                yf + hf,
                            ),
                            sf(10.0),
                            if hovered { text_fg } else { muted_fg },
                        );
                        y += h;
                    }
                    FlyoutBlock::HeadingTabs { label, tabs } => {
                        let boxes = heading_tab_boxes(tabs.len(), pad, content_w, y, dpi);
                        let tabs_l = boxes
                            .first()
                            .map_or(pad_f + content_wf, |tab| tab.0 as f32 - sf(8.0));
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, tabs_l, yf + sf(22.0)),
                            sf(11.5),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Left,
                            muted_fg,
                            false,
                        );
                        for ((id, text, selected), (left, top, right, bottom)) in
                            tabs.iter().zip(boxes)
                        {
                            let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
                            let (fill, stroke, fg) = if *selected {
                                (primary_fill, primary_stroke, primary_fg)
                            } else if hovered {
                                (hover_bg, border_col, text_fg)
                            } else {
                                (card_bg, subtle_border, muted_fg)
                            };
                            let (left, top) = (left as f32, top as f32);
                            let (right, bottom) = (right as f32, bottom as f32);
                            d2d.fill_rrect_bordered(
                                left,
                                top,
                                right,
                                bottom,
                                sf(6.0),
                                fill,
                                stroke,
                                border_w,
                            );
                            d2d.draw_text(
                                text,
                                d2d_rect(left, top, right, bottom),
                                sf(11.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Center,
                                fg,
                                false,
                            );
                        }
                        y += s(28.0);
                    }
                    FlyoutBlock::StatRow { label, value } => {
                        let h = s(24.0);
                        let hf = h as f32;
                        let is_section_heading = value.is_empty();
                        let value_w = if value.is_empty() {
                            0.0
                        } else {
                            d2d.measure_text_width(
                                value,
                                sf(12.0),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                true,
                            )
                        };
                        let value_l =
                            (pad_f + content_wf - value_w - sf(2.0)).max(pad_f + content_wf * 0.35);
                        d2d.draw_text(
                            label,
                            d2d_rect(
                                pad_f,
                                yf,
                                if is_section_heading {
                                    pad_f + content_wf
                                } else {
                                    (value_l - sf(8.0)).max(pad_f + sf(24.0))
                                },
                                yf + hf,
                            ),
                            if is_section_heading {
                                sf(11.5)
                            } else {
                                sf(12.0)
                            },
                            if is_section_heading {
                                DWRITE_FONT_WEIGHT_SEMI_BOLD
                            } else {
                                DWRITE_FONT_WEIGHT_NORMAL
                            },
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
                    FlyoutBlock::HighlightRow {
                        glyph,
                        color,
                        label,
                        value,
                        image,
                    } => {
                        let h = s(crate::ui::flyout::layout::HIGHLIGHT_ROW_DIPS);
                        let hf = h as f32;
                        // Light surfaces need a deeper tone for the glyph and value to read.
                        let tone = if is_dark {
                            *color
                        } else {
                            let deepen = |c: u8| (f32::from(c) * 0.62).round() as u8;
                            (deepen(color.0), deepen(color.1), deepen(color.2))
                        };
                        d2d.fill_rrect_bordered(
                            pad_f,
                            yf,
                            pad_f + content_wf,
                            yf + hf,
                            card_r,
                            d2d_rgba(*color, if is_dark { 0.14 } else { 0.12 }),
                            d2d_rgba(*color, if is_dark { 0.42 } else { 0.48 }),
                            1.0,
                        );
                        let well = sf(28.0);
                        let wl = pad_f + sf(7.0);
                        let wt = yf + (hf - well) * 0.5;
                        d2d.fill_rrect(
                            wl,
                            wt,
                            wl + well,
                            wt + well,
                            sf(8.0),
                            d2d_rgba(*color, if is_dark { 0.22 } else { 0.18 }),
                        );
                        let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E787}');
                        d2d.draw_glyph(
                            ch,
                            d2d_rect(wl, wt, wl + well, wt + well),
                            sf(15.0),
                            d2d_rgba(tone, 1.0),
                        );
                        let text_l = wl + well + sf(10.0);
                        let mut right = pad_f + content_wf - sf(10.0);
                        // A picture sits at the right end, the value just left of it.
                        if let Some(path) = image.as_deref().filter(|p| !p.is_empty()) {
                            let side = well;
                            let il = pad_f + content_wf - sf(7.0) - side;
                            d2d.draw_cover_image(path, d2d_rect(il, wt, il + side, wt + side));
                            right = il - sf(8.0);
                        }
                        // Step both texts down until they fit side by side; past the
                        // smallest step the label keeps its room and the value is cut.
                        const STEPS: [(f32, f32); 3] = [(14.0, 12.5), (13.0, 12.0), (12.0, 11.5)];
                        let mut widths = [(0.0_f32, 0.0_f32); 3];
                        for (slot, (lp, vp)) in widths.iter_mut().zip(STEPS) {
                            for (text, pt, out) in [
                                (label.as_str(), lp, &mut slot.0),
                                (value.as_str(), vp, &mut slot.1),
                            ] {
                                if !text.is_empty() {
                                    *out = d2d.measure_text_width(
                                        text,
                                        sf(pt),
                                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                        true,
                                    ) + sf(4.0);
                                }
                            }
                        }
                        let gap = if value.is_empty() { 0.0 } else { sf(8.0) };
                        let step = (0..STEPS.len())
                            .find(|&i| widths[i].0 + gap + widths[i].1 <= right - text_l)
                            .unwrap_or(STEPS.len() - 1);
                        let (label_pt, value_pt) = STEPS[step];
                        let (label_w, value_w) = widths[step];
                        let value_l = (text_l + label_w + gap)
                            .max(right - value_w)
                            .min(right - sf(24.0));
                        d2d.draw_text(
                            label,
                            d2d_rect(
                                text_l,
                                yf,
                                if value.is_empty() {
                                    right
                                } else {
                                    value_l - gap * 0.5
                                },
                                yf + hf,
                            ),
                            sf(label_pt),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        if !value.is_empty() {
                            d2d.draw_text(
                                value,
                                d2d_rect(value_l, yf, right, yf + hf),
                                sf(value_pt),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                TextAlign::Right,
                                d2d_rgba(tone, 1.0),
                                true,
                            );
                        }
                        y += h + s(crate::ui::flyout::layout::HIGHLIGHT_ROW_GAP_DIPS);
                    }
                    FlyoutBlock::FastingCard {
                        color,
                        title,
                        detail,
                        value,
                        progress,
                    } => {
                        let h = s(crate::ui::flyout::layout::FASTING_CARD_DIPS);
                        let hf = h as f32;
                        let tone = if is_dark {
                            *color
                        } else {
                            let deepen = |c: u8| (f32::from(c) * 0.62).round() as u8;
                            (deepen(color.0), deepen(color.1), deepen(color.2))
                        };
                        let (l, r) = (pad_f, pad_f + content_wf);
                        d2d.fill_rrect_bordered(
                            l,
                            yf,
                            r,
                            yf + hf,
                            card_r,
                            d2d_rgba(*color, if is_dark { 0.15 } else { 0.12 }),
                            d2d_rgba(*color, if is_dark { 0.45 } else { 0.5 }),
                            1.0,
                        );
                        // Title and target time on the left; the time left, large, on
                        // the right; the progress track along the bottom.
                        let well = sf(40.0);
                        let wt = yf + sf(11.0);
                        let text_l = l + sf(14.0);
                        let right = r - sf(12.0);
                        // Step the time left, then the title, down until both fit
                        // side by side, so the title is never cut.
                        const STEPS: [(f32, f32); 4] =
                            [(23.0, 15.5), (21.0, 15.5), (19.0, 14.5), (17.0, 13.5)];
                        let mut chosen = STEPS[STEPS.len() - 1];
                        let mut value_w = 0.0;
                        for (value_pt, title_pt) in STEPS {
                            value_w = d2d.measure_text_width(
                                value,
                                sf(value_pt),
                                DWRITE_FONT_WEIGHT_BOLD,
                                true,
                            ) + sf(4.0);
                            let title_w = d2d.measure_text_width(
                                title,
                                sf(title_pt),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                false,
                            ) + sf(4.0);
                            chosen = (value_pt, title_pt);
                            if title_w + sf(8.0) + value_w <= right - text_l {
                                break;
                            }
                        }
                        let (value_pt, title_pt) = chosen;
                        let value_l = (right - value_w).max(text_l + sf(80.0));
                        d2d.draw_text(
                            value,
                            d2d_rect(value_l, wt - sf(2.0), right, wt + well + sf(2.0)),
                            sf(value_pt),
                            DWRITE_FONT_WEIGHT_BOLD,
                            TextAlign::Right,
                            d2d_rgba(tone, 1.0),
                            true,
                        );
                        let text_r = (value_l - sf(8.0)).max(text_l + sf(40.0));
                        d2d.draw_text(
                            title,
                            d2d_rect(text_l, wt - sf(2.0), text_r, wt + sf(20.0)),
                            sf(title_pt),
                            DWRITE_FONT_WEIGHT_SEMI_BOLD,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        d2d.draw_text(
                            detail,
                            d2d_rect(text_l, wt + sf(20.0), text_r, wt + well + sf(3.0)),
                            sf(14.0),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            muted_fg,
                            true,
                        );
                        let bar_h = sf(6.0);
                        let bar_t = yf + hf - sf(17.0);
                        let (bar_l, bar_r) = (l + sf(12.0), r - sf(12.0));
                        d2d.fill_rrect(
                            bar_l,
                            bar_t,
                            bar_r,
                            bar_t + bar_h,
                            bar_h * 0.5,
                            d2d_rgba(*color, if is_dark { 0.2 } else { 0.22 }),
                        );
                        let fill_r = bar_l + (bar_r - bar_l) * progress.clamp(0.0, 1.0);
                        if fill_r > bar_l + bar_h {
                            d2d.fill_rrect(
                                bar_l,
                                bar_t,
                                fill_r,
                                bar_t + bar_h,
                                bar_h * 0.5,
                                d2d_rgba(tone, 1.0),
                            );
                        }
                        y += h + s(crate::ui::flyout::layout::FASTING_CARD_GAP_DIPS);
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
                            let value_w = d2d.measure_text_width(
                                value_text,
                                sf(11.5),
                                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                true,
                            );
                            let value_l = (pad_f + content_wf - value_w - sf(2.0))
                                .max(pad_f + content_wf * 0.35);
                            d2d.draw_text(
                                label,
                                d2d_rect(
                                    pad_f,
                                    yf,
                                    (value_l - sf(8.0)).max(pad_f + sf(24.0)),
                                    yf + sf(16.0),
                                ),
                                sf(11.5),
                                DWRITE_FONT_WEIGHT_MEDIUM,
                                TextAlign::Left,
                                muted_fg,
                                false,
                            );
                            d2d.draw_text(
                                value_text,
                                d2d_rect(value_l, yf, pad_f + content_wf, yf + sf(16.0)),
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
                        let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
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
                        ..
                    } => {
                        let [app, pin, stop, close] = app_row_targets_for(
                            pad,
                            pad + content_w,
                            y,
                            dpi,
                            stop_id.is_some(),
                            close_id.is_some(),
                        );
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
                            // NORMAL (400), not MEDIUM: the 500-weight Inter
                            // face is the one that resolves to symbol-like
                            // glyphs on Windows 10 (issue #424); 400 is the
                            // face that renders correctly there.
                            DWRITE_FONT_WEIGHT_NORMAL,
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
                        let gap = s(6.0);
                        let bw = button_bar_item_width(content_w, buttons.len(), gap);
                        let bwf = bw as f32;
                        for (i, button) in buttons.iter().enumerate() {
                            let FlyoutButton {
                                id, label, primary, ..
                            } = button;
                            let left = (pad + (i as i32) * (bw + gap)) as f32;
                            let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
                            // A label starting with U+E000 is a brand page tab (YT Studio's
                            // YouTube / Kick pages, the drops widget's Kick / Twitch pages):
                            // the brand mark and the brand colour.
                            if let Some(brand) = label.strip_prefix('\u{E000}') {
                                let kick = brand == "Kick";
                                let twitch = brand == "Twitch";
                                let tone = if kick {
                                    (0x53, 0xfc, 0x18)
                                } else if twitch {
                                    (0x91, 0x46, 0xff)
                                } else {
                                    (0xff, 0x00, 0x33)
                                };
                                let (fill, bd) = if *primary {
                                    (
                                        d2d_rgba(tone, if is_dark { 0.20 } else { 0.14 }),
                                        d2d_rgba(tone, 0.70),
                                    )
                                } else if hovered {
                                    (hover_bg, border_col)
                                } else {
                                    (card_bg, subtle_border)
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
                                let mark_alpha = if *primary || hovered { 1.0 } else { 0.55 };
                                let (lw, lh) = if kick || twitch {
                                    (sf(16.0), sf(16.0))
                                } else {
                                    (sf(17.0), sf(12.0))
                                };
                                let text_w = d2d
                                    .measure_text_width(
                                        brand,
                                        sf(12.5),
                                        DWRITE_FONT_WEIGHT_BOLD,
                                        false,
                                    )
                                    .min(bwf - sf(20.0) - lw);
                                let lx = left + ((bwf - lw - sf(7.0) - text_w) * 0.5).max(sf(6.0));
                                let ly = yf + (hf - lh) * 0.5;
                                let tile = if twitch {
                                    crate::design::brand_paths::TWITCH_TILE_COLOR
                                } else {
                                    tone
                                };
                                d2d.fill_rrect(
                                    lx,
                                    ly,
                                    lx + lw,
                                    ly + lh,
                                    sf(3.5),
                                    d2d_rgba(tile, mark_alpha),
                                );
                                if kick || twitch {
                                    let (path, ink, inset) = if kick {
                                        (
                                            crate::design::brand_paths::KICK_PATH,
                                            (0x0b, 0x0e, 0x0f),
                                            sf(3.5),
                                        )
                                    } else {
                                        (
                                            crate::design::brand_paths::TWITCH_TILE_PATH,
                                            (0xff, 0xff, 0xff),
                                            sf(3.0),
                                        )
                                    };
                                    let _ = unsafe {
                                        crate::design::brand_paths::draw_path_data_logo(
                                            d2d.factory(),
                                            d2d.target(),
                                            path,
                                            d2d_rect(
                                                lx + inset,
                                                ly + inset,
                                                lx + lw - inset,
                                                ly + lh - inset,
                                            ),
                                            ink,
                                            mark_alpha,
                                        )
                                    };
                                } else {
                                    d2d.draw_glyph(
                                        '\u{F5B0}',
                                        d2d_rect(lx, ly, lx + lw, ly + lh),
                                        sf(7.0),
                                        d2d_rgba((0xff, 0xff, 0xff), 1.0),
                                    );
                                }
                                let text_fg = if *primary || hovered {
                                    text_fg
                                } else {
                                    d2d_rgba(pal.text_secondary, 1.0)
                                };
                                d2d.draw_text(
                                    brand,
                                    d2d_rect(lx + lw + sf(7.0), yf, left + bwf - sf(6.0), yf + hf),
                                    sf(12.5),
                                    DWRITE_FONT_WEIGHT_BOLD,
                                    TextAlign::Left,
                                    text_fg,
                                    true,
                                );
                                continue;
                            }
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
                            // A button with a glyph draws it as a small icon before the text,
                            // the pair centred together.
                            if let Some(glyph) =
                                button.glyph.and_then(|g| char::from_u32(u32::from(g)))
                            {
                                let icon_w = sf(14.0);
                                let gap_w = sf(6.0);
                                let text_w = d2d
                                    .measure_text_width(
                                        label,
                                        sf(12.0),
                                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                        false,
                                    )
                                    .min(bwf - sf(12.0) - icon_w - gap_w);
                                let start =
                                    left + ((bwf - icon_w - gap_w - text_w) * 0.5).max(sf(6.0));
                                d2d.draw_glyph(
                                    glyph,
                                    d2d_rect(start, yf, start + icon_w, yf + hf),
                                    sf(13.0),
                                    fg,
                                );
                                d2d.draw_text(
                                    label,
                                    d2d_rect(
                                        start + icon_w + gap_w,
                                        yf,
                                        left + bwf - sf(6.0),
                                        yf + hf,
                                    ),
                                    sf(12.0),
                                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                    TextAlign::Left,
                                    fg,
                                    false,
                                );
                                continue;
                            }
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
                    FlyoutBlock::TransportBar(buttons) => {
                        let primaries: Vec<bool> = buttons.iter().map(|b| b.2).collect();
                        // The primary button is an inverted disc (light on dark, dark on
                        // light), as music players draw play / pause.
                        let disc_fg = if is_dark {
                            d2d_rgba((0x14, 0x14, 0x16), 1.0)
                        } else {
                            d2d_rgba((0xff, 0xff, 0xff), 1.0)
                        };
                        for ((id, glyph, primary), (left, top, size)) in buttons
                            .iter()
                            .zip(transport_bar_boxes(&primaries, pad, content_w, y, dpi))
                        {
                            let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
                            let (l, t, sz) = (left as f32, top as f32, size as f32);
                            let (cx, cy, r) = (l + sz * 0.5, t + sz * 0.5, sz * 0.5);
                            let ch = char::from_u32(u32::from(*glyph)).unwrap_or('\u{E768}');
                            if *primary {
                                d2d.fill_circle(
                                    cx,
                                    cy,
                                    if hovered { r + sf(1.5) } else { r },
                                    text_fg,
                                );
                                d2d.draw_glyph(
                                    ch,
                                    d2d_rect(l, t, l + sz, t + sz),
                                    sf(18.0),
                                    disc_fg,
                                );
                            } else {
                                if hovered {
                                    d2d.fill_circle(cx, cy, r, hover_bg);
                                }
                                d2d.draw_glyph(
                                    ch,
                                    d2d_rect(l, t, l + sz, t + sz),
                                    sf(17.0),
                                    if hovered { text_fg } else { muted_fg },
                                );
                            }
                        }
                        y += s(TRANSPORT_BAR_HEIGHT_DIPS);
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
                        password,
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
                        let box_top = yf + if label.is_empty() { sf(2.0) } else { sf(18.0) };
                        let box_h = sf(32.0);
                        let editing = editing_state.as_ref().is_some_and(|(eid, _)| eid == id);
                        let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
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
                            if *password {
                                format!("{}|", "•".repeat(buf.chars().count()))
                            } else {
                                format!("{buf}|")
                            }
                        } else if *password {
                            "•".repeat(value.chars().count())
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
                            ) - (text_rect.right - text_rect.left)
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
                    FlyoutBlock::TextArea {
                        id, label, value, ..
                    } => {
                        let area_h = text_area_height_px(value, dpi, content_w);
                        let box_top = yf + sf(26.0);
                        let box_bottom = yf + area_h as f32;
                        let editing = editing_state.as_ref().is_some_and(|(eid, _)| eid == id);
                        let hovered = hovered_id == Some(*id) || focused_id == Some(*id);
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, pad_f + content_wf, yf + sf(16.0)),
                            sf(11.0),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            muted_fg,
                            false,
                        );
                        d2d.fill_rrect_bordered(
                            pad_f,
                            box_top,
                            pad_f + content_wf,
                            box_bottom,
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
                            let buffer = editing_state
                                .as_ref()
                                .map(|(_, buffer)| buffer.as_str())
                                .unwrap_or("");
                            format!("{buffer}|")
                        } else {
                            value.clone()
                        };
                        d2d.draw_text(
                            &shown,
                            d2d_rect(
                                pad_f + sf(9.0),
                                box_top + sf(5.0),
                                pad_f + content_wf - sf(9.0),
                                box_bottom - sf(5.0),
                            ),
                            sf(12.0),
                            DWRITE_FONT_WEIGHT_NORMAL,
                            TextAlign::Left,
                            if editing { text_fg } else { muted_fg },
                            false,
                        );
                        y += area_h;
                    }
                    FlyoutBlock::DropZone { label, .. } => {
                        let zone_h = sf(78.0);
                        let zone_top = yf;
                        let zone_bottom = zone_top + zone_h;
                        let zone_r = sf(9.0);
                        d2d.fill_rrect_bordered(
                            pad_f,
                            zone_top,
                            pad_f + content_wf,
                            zone_bottom,
                            zone_r,
                            card_bg,
                            subtle_border,
                            1.0,
                        );
                        d2d.draw_glyph(
                            '\u{E896}',
                            d2d_rect(
                                pad_f + content_wf * 0.5 - sf(16.0),
                                zone_top + sf(8.0),
                                pad_f + content_wf * 0.5 + sf(16.0),
                                zone_top + sf(40.0),
                            ),
                            sf(28.0),
                            accent,
                        );
                        d2d.draw_text(
                            label,
                            d2d_rect(
                                pad_f + sf(8.0),
                                zone_top + sf(43.0),
                                pad_f + content_wf - sf(8.0),
                                zone_bottom - sf(4.0),
                            ),
                            sf(design::fonts::scaled_role_size(
                                design::tokens::TypeRole::Control,
                            )),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Center,
                            text_fg,
                            false,
                        );
                        y += s(78.0);
                    }
                    FlyoutBlock::FileReferenceRow {
                        id,
                        remove_id,
                        title,
                        ..
                    } => {
                        let h = sf(33.0);
                        let remove_w = sf(30.0);
                        let row_right = pad_f + content_wf;
                        let remove_left = row_right - remove_w;
                        let hovered = hovered_id == Some(*id)
                            || hovered_id == Some(*remove_id)
                            || focused_id == Some(*id)
                            || focused_id == Some(*remove_id);
                        if hovered {
                            d2d.fill_rrect(pad_f, yf, row_right, yf + h, pill_r, hover_bg);
                        }
                        d2d.draw_glyph(
                            '\u{E8A5}',
                            d2d_rect(
                                pad_f + sf(1.0),
                                yf + sf(7.0),
                                pad_f + sf(20.0),
                                yf + sf(26.0),
                            ),
                            sf(18.0),
                            text_fg,
                        );
                        d2d.draw_text(
                            title,
                            d2d_rect(pad_f + sf(28.0), yf, remove_left - sf(4.0), yf + h),
                            sf(12.5),
                            DWRITE_FONT_WEIGHT_MEDIUM,
                            TextAlign::Left,
                            text_fg,
                            false,
                        );
                        d2d.draw_glyph(
                            '\u{E711}',
                            d2d_rect(
                                remove_left + sf(7.0),
                                yf + sf(8.0),
                                row_right - sf(7.0),
                                yf + sf(25.0),
                            ),
                            sf(16.0),
                            muted_fg,
                        );
                        d2d.fill_rrect(
                            pad_f,
                            yf + h - sf(1.0),
                            row_right,
                            yf + h,
                            sf(0.5),
                            subtle_border,
                        );
                        y += s(33.0);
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
                        let plot_mid = plot_top + plot_h * 0.5;
                        d2d.draw_line(
                            pad_f,
                            plot_top,
                            pad_f + content_wf,
                            plot_top,
                            subtle_border,
                            1.0,
                        );
                        d2d.draw_line(
                            pad_f,
                            plot_mid,
                            pad_f + content_wf,
                            plot_mid,
                            subtle_border,
                            1.0,
                        );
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
                            let (low, raw_peak) = points
                                .iter()
                                .copied()
                                .fold((0.0f32, 0.0f32), |(lo, hi), point| {
                                    (lo.min(point), hi.max(point))
                                });
                            // Keep low idle percentages (e.g. 3% CPU) proportional instead of
                            // stretching a flat 3% line to the top of the chart.
                            let high = if low >= 0.0 && raw_peak <= 1.0 {
                                raw_peak.max(0.25)
                            } else {
                                raw_peak.max(low + 0.01)
                            };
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
                            let py = |v: f32| {
                                plot_bot
                                    - ((v - low) / (high - low)).clamp(0.0, 1.0)
                                        * (plot_h - sf(3.0))
                            };
                            if low < 0.0 {
                                d2d.draw_line(
                                    pad_f,
                                    py(0.0),
                                    pad_f + content_wf,
                                    py(0.0),
                                    sep_col,
                                    1.0,
                                );
                            }
                            if points.len() == 1 {
                                d2d.fill_circle(
                                    pad_f + content_wf * 0.5,
                                    py(points[0]),
                                    sf(2.4).max(2.0),
                                    col,
                                );
                            } else {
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
                                let last_idx = points.len() - 1;
                                d2d.fill_circle(
                                    px(last_idx),
                                    py(points[last_idx]),
                                    sf(2.3).max(1.8),
                                    col,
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
                        y += chart_height_px(series.len(), dpi);
                    }
                    FlyoutBlock::HistoryChart {
                        label,
                        points,
                        accent,
                    } => {
                        let values = points
                            .iter()
                            .flatten()
                            .copied()
                            .filter(|value| value.is_finite())
                            .collect::<Vec<_>>();
                        let range = values
                            .iter()
                            .copied()
                            .reduce(f32::min)
                            .zip(values.iter().copied().reduce(f32::max));
                        let label_right = if let Some((min, max)) = range {
                            let range_txt = format!("{min:.2} - {max:.2}");
                            let range_w = d2d.measure_text_width(
                                &range_txt,
                                sf(10.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                true,
                            );
                            let range_l = (pad_f + content_wf - range_w - sf(2.0))
                                .max(pad_f + content_wf * 0.42);
                            d2d.draw_text(
                                &range_txt,
                                d2d_rect(range_l, yf, pad_f + content_wf, yf + sf(16.0)),
                                sf(10.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Right,
                                muted_fg,
                                true,
                            );
                            (range_l - sf(8.0)).max(pad_f + sf(24.0))
                        } else {
                            pad_f + content_wf
                        };
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, label_right, yf + sf(16.0)),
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
                        if let Some((min, max)) = range {
                            let slot = content_wf / points.len().max(1) as f32;
                            let bar_w = (slot * 0.58).clamp(sf(2.0), sf(8.0));
                            let bars = d2d_rgba(*accent, 0.92);
                            for (index, point) in points.iter().enumerate() {
                                let Some(value) = point.filter(|value| value.is_finite()) else {
                                    continue;
                                };
                                let normalized = if max - min <= f32::EPSILON {
                                    0.72
                                } else {
                                    ((value - min) / (max - min)).clamp(0.0, 1.0)
                                };
                                let height = sf(4.0) + normalized * (plot_h - sf(5.0));
                                let center = pad_f + (index as f32 + 0.5) * slot;
                                d2d.fill_rrect(
                                    center - bar_w * 0.5,
                                    plot_bot - height,
                                    center + bar_w * 0.5,
                                    plot_bot,
                                    bar_w * 0.5,
                                    bars,
                                );
                            }
                        }
                        y += s(80.0);
                    }
                    FlyoutBlock::CandlestickChart { label, candles } => {
                        let range = if candles.is_empty() {
                            None
                        } else {
                            let min = candles
                                .iter()
                                .map(|(_, _, low, _)| *low)
                                .fold(f32::INFINITY, f32::min);
                            let max = candles
                                .iter()
                                .map(|(_, high, _, _)| *high)
                                .fold(f32::NEG_INFINITY, f32::max);
                            (min.is_finite() && max.is_finite()).then_some((min, max))
                        };
                        let label_right = if let Some((min, max)) = range {
                            let range_txt = format!("{min:.2} - {max:.2}");
                            let range_w = d2d.measure_text_width(
                                &range_txt,
                                sf(10.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                true,
                            );
                            let range_l = (pad_f + content_wf - range_w - sf(2.0))
                                .max(pad_f + content_wf * 0.42);
                            d2d.draw_text(
                                &range_txt,
                                d2d_rect(range_l, yf, pad_f + content_wf, yf + sf(16.0)),
                                sf(10.0),
                                DWRITE_FONT_WEIGHT_NORMAL,
                                TextAlign::Right,
                                muted_fg,
                                true,
                            );
                            (range_l - sf(8.0)).max(pad_f + sf(24.0))
                        } else {
                            pad_f + content_wf
                        };
                        d2d.draw_text(
                            label,
                            d2d_rect(pad_f, yf, label_right, yf + sf(16.0)),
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
                        if let Some((min, max)) = range {
                            {
                                let span = (max - min).max(f32::EPSILON);
                                let y_at = |value: f32| {
                                    plot_bot - ((value - min) / span).clamp(0.0, 1.0) * plot_h
                                };
                                let slot = content_wf / candles.len() as f32;
                                let body_w = (slot * 0.58).clamp(sf(2.0), sf(8.0));
                                for (index, (open, high, low, close)) in candles.iter().enumerate()
                                {
                                    let rising = close >= open;
                                    let color = if rising { pal.success } else { pal.danger };
                                    let brush = d2d_rgba(color, 1.0);
                                    let center = pad_f + (index as f32 + 0.5) * slot;
                                    d2d.draw_line(
                                        center,
                                        y_at(*high),
                                        center,
                                        y_at(*low),
                                        brush,
                                        sf(1.0),
                                    );
                                    let body_top = y_at((*open).max(*close));
                                    let body_bottom = y_at((*open).min(*close));
                                    let body_bottom = body_bottom.max(body_top + sf(1.5));
                                    d2d.fill_rrect(
                                        center - body_w * 0.5,
                                        body_top,
                                        center + body_w * 0.5,
                                        body_bottom,
                                        body_w * 0.22,
                                        brush,
                                    );
                                }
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
                    FlyoutBlock::IconBar { buttons, columns } => {
                        if !buttons.is_empty() {
                            let cols = i32::from((*columns).clamp(1, 4));
                            let gap = s(6.0);
                            let bw = icon_bar_item_width(content_w, *columns, gap);
                            let bwf = bw as f32;
                            let bh = s(56.0);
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
                                    d2d_rect(left, top + sf(5.0), left + bwf, top + sf(33.0)),
                                    sf(16.0),
                                    icon_fg,
                                );
                                let label_rect = d2d_rect(
                                    left + sf(4.0),
                                    top + sf(33.0),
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
                                        sf(11.0),
                                        DWRITE_FONT_WEIGHT_MEDIUM,
                                        false,
                                    ) - (label_rect.right - label_rect.left)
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
                                        sf(11.0),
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
                                        sf(11.0),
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
                    FlyoutBlock::Spacer(height) => y += s(*height),
                    FlyoutBlock::Note(text) => {
                        let h = note_height_px(text, dpi, content_w);
                        d2d.draw_wrapped_text(
                            text,
                            d2d_rect(pad_f, yf + sf(2.0), pad_f + content_wf, yf + h as f32),
                            sf(11.5),
                            DWRITE_FONT_WEIGHT_NORMAL,
                            TextAlign::Left,
                            muted_fg,
                        );
                        y += h;
                    }
                    FlyoutBlock::Paragraph(text) => {
                        let paragraph_h = paragraph_height_px(text, dpi, content_w);
                        d2d.draw_wrapped_text(
                            text,
                            d2d_rect(pad_f, yf, pad_f + content_wf, yf + paragraph_h as f32),
                            sf(11.5),
                            DWRITE_FONT_WEIGHT_NORMAL,
                            TextAlign::Left,
                            muted_fg,
                        );
                        y += paragraph_h;
                    }
                    FlyoutBlock::BlankRows(rows) => y += s(30.0) * *rows as i32,
                }
            }
            // Where a dragged row would land (list groups only; grids show
            // the drop cell's own hover fill instead).
            if let Some(drag) = row_drag
                && !group_is_grid(targets, drag.group)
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
        self.sync_weather_fx(precipitation.is_some());
        if marquee_running {
            self.sync_hover_animation();
        }
    }
}

fn builtin_motif_progress(spec: &FlyoutSpec) -> f32 {
    if !matches!(
        spec.atmosphere,
        Some(SurfaceAtmosphere::Countdown(_) | SurfaceAtmosphere::DayProgress(_))
    ) {
        return 0.0;
    }
    spec.blocks
        .iter()
        .find_map(|block| match block {
            FlyoutBlock::ProgressBar { ratio, .. } => Some(ratio.clamp(0.0, 1.0)),
            _ => None,
        })
        .unwrap_or(0.0)
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_atmosphere_header(
    d2d: &DcD2d,
    width: f32,
    dpi: f32,
    scene: SurfaceAtmosphere,
    sky: crate::widgets::media_ambient::AmbientPalette,
    dark: bool,
    progress: f32,
    // A titled header leaves its top-right corner free for a special-day motif;
    // the untitled Clock flyout keeps its time-zone pill there.
    corner_free: bool,
) -> windows::core::Result<()> {
    use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
    use windows::Win32::Graphics::Direct2D::*;
    use windows_numerics::{Matrix3x2, Vector2};
    let target = d2d.target();
    let height = scene.header_band_dips() * dpi;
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
            opacity: SurfaceAtmosphere::header_wash_alpha(dark),
            maskTransform: Matrix3x2::identity(),
            opacityBrush: std::mem::ManuallyDrop::new(Some(fade.into())),
            ..Default::default()
        };
        target.PushLayer(&params, &layer);
        target.FillRectangle(&bounds, &wash);
        target.PopLayer();
        std::mem::ManuallyDrop::drop(&mut params.opacityBrush);
        // Only Prayer, Calendar and LiveStream keep a decorative header motif;
        // Clock and Weather draw theirs beside the hero readout.
        if let SurfaceAtmosphere::SpecialDay(motif) = scene
            && corner_free
        {
            super::special_day::paint_special_day_motif(
                d2d.factory(),
                target,
                (width - 46.0 * dpi, 44.0 * dpi),
                dpi,
                motif,
                sky,
            )?;
        } else if matches!(
            scene,
            SurfaceAtmosphere::Prayer(_)
                | SurfaceAtmosphere::Calendar(_)
                | SurfaceAtmosphere::LiveStream { .. }
        ) {
            draw_header_motif_with_progress(
                d2d,
                (width - 48.0 * dpi, 48.0 * dpi),
                2.0 * dpi,
                scene,
                sky,
                dark,
                progress,
            )?;
        }
        Ok(())
    }
}

fn draw_header_motif(
    d2d: &DcD2d,
    pos: (f32, f32),
    scale: f32,
    scene: SurfaceAtmosphere,
    sky: crate::widgets::media_ambient::AmbientPalette,
    dark: bool,
) -> windows::core::Result<()> {
    draw_header_motif_with_progress(d2d, pos, scale, scene, sky, dark, 0.0)
}

fn draw_header_motif_with_progress(
    d2d: &DcD2d,
    (x, y): (f32, f32),
    scale: f32,
    scene: SurfaceAtmosphere,
    sky: crate::widgets::media_ambient::AmbientPalette,
    dark: bool,
    progress: f32,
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
        let motif = crate::dock::dcomp::draw_atmosphere_motif_with_progress(
            d2d.factory(),
            target,
            0.0,
            0.0,
            scene,
            sky,
            dark,
            0.26,
            progress,
        );
        target.SetTransform(&previous);
        motif
    }
}
