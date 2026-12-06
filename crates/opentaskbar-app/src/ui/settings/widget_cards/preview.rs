// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::unreadable_literal)]
use crate::ui::settings::*;

fn stats_preview_needs_fixture(columns: &[crate::dock::dcomp::SystemStatColumn]) -> bool {
    columns.is_empty()
}

fn net_preview_needs_fixture(down: &str, up: &str, history_missing: bool) -> bool {
    history_missing
        && down == loc::t("SystemDataUnavailable")
        && up == loc::t("SystemDataUnavailable")
}

/// Preview chips use the same width helpers as the dock, evaluated against the
/// *rendered* spec (after sample fixtures add rows or columns).
fn preview_width_for_spec(
    spec: &WidgetChipSpec,
    default_width: f32,
    settings: &opentaskbar_core::settings::DockSettings,
    density: f32,
) -> f32 {
    use opentaskbar_core::settings::{WidgetDensityMode, resolve_widget_density};

    let base = match spec {
        WidgetChipSpec::Clock { .. } => widgets::clock_width_dips(settings),
        WidgetChipSpec::Weather { .. } => {
            widgets::weather_width_dips(widgets::weather_compact(settings))
        }
        WidgetChipSpec::Prayer { .. } => {
            let compact = widgets::setting_bool(settings, "PrayerCompactMode", false)
                || resolve_widget_density(settings, "prayer") == WidgetDensityMode::Compact;
            let hours = widgets::setting_bool(
                settings,
                widgets::telemetry::PRAYER_COUNTDOWN_HOURS_SETTING,
                false,
            );
            widgets::prayer_width_dips_for(compact, hours)
        }
        WidgetChipSpec::SystemStats { columns } => {
            widgets::stats_width_dips(columns.len().clamp(1, widgets::STATS_MAX_COLUMNS) as u8)
        }
        WidgetChipSpec::NetSpeed { compact, .. } => widgets::netspeed_width_dips(*compact),
        WidgetChipSpec::Storage { drives } => widgets::storage_width_dips_for(
            drives.len(),
            widgets::setting_bool(settings, "StorageCompactMode", false),
            resolve_widget_density(settings, "storage") == WidgetDensityMode::Compact,
        ),
        WidgetChipSpec::Bluetooth { devices } => widgets::bluetooth_width_dips(devices.len()),
        WidgetChipSpec::Media { time_left, .. } => {
            return default_width
                + if time_left.is_some() {
                    crate::dock::MEDIA_TIME_LEFT_EXTRA_DIPS
                } else {
                    0.0
                };
        }
        _ => return default_width,
    };
    base * density
}

impl SettingsView {
    pub(crate) fn render_widget_preview(&self, id: &str, t: &UiTheme, is_dark: bool) -> AnyElement {
        let pal = crate::design::active_palette(is_dark);
        let c_rgba = |c: (u8, u8, u8), a: u8| rgba(crate::design::gpui_rgba(c, a));
        let widget_surface = ThemeManager::get_surface(SurfaceKind::Widget);
        let chip_height = crate::dock::layout::size_profile(&self.settings).cell;
        let chip_radius = crate::dock::dcomp::preview_chip_radius(chip_height);
        let density = settings::widget_density_for(&self.settings, id).clamp(0.45, 1.35);
        let default_width =
            self.widget_runtime
                .widget_width_dips_for_density(id, &self.settings, density);
        let opacity = (widget_surface.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        let glass_alpha = ((0x10u16 * u16::from(opacity)) / 255) as u8;
        let chip_bg = match widget_surface.background {
            SurfaceBackground::None => 0x00000000,
            SurfaceBackground::TrueBlack => 0x000000ff,
            SurfaceBackground::Solid if is_dark => crate::design::gpui_rgba((24, 24, 27), opacity),
            SurfaceBackground::Solid => crate::design::gpui_rgba((255, 255, 255), opacity),
            SurfaceBackground::Glass if is_dark => {
                crate::design::gpui_rgba((255, 255, 255), glass_alpha)
            }
            SurfaceBackground::Glass => crate::design::gpui_rgba((0, 0, 0), glass_alpha / 2),
        };
        let chip_bd = if is_dark { 0xffffff1c } else { 0x00000016 };
        let track_bg = if is_dark { 0xffffff1f } else { 0x00000018 };
        let mut spec = self.widget_runtime.chip_spec(id, &self.settings, is_dark);
        // Sample values are local to Settings. Never write them to telemetry or
        // provider authentication state, and preserve real values when available.
        let mut sample = false;
        match &mut spec {
            WidgetChipSpec::Custom { value, .. }
                if crate::widgets::telemetry::DeveloperWidget::from_id(id).is_some()
                    && matches!(value.as_str(), "—" | "…") =>
            {
                sample = true;
                *value = crate::widgets::developer::sample_value(id);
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
            } if !*available => {
                sample = true;
                *available = true;
                *icon_color = pal.warning;
                *kind = crate::widgets::WeatherKind::Clear;
                "22°".clone_into(temp);
                if place.is_empty() {
                    *place = loc::t("WidgetWeather");
                }
                *condition = loc::t("WeatherClear");
                *today_range = Some("18° / 24°".to_owned());
            }
            WidgetChipSpec::BatteryLiquid {
                present,
                percent,
                charging,
                ..
            } if !*present => {
                sample = true;
                *present = true;
                *percent = 78;
                *charging = true;
            }
            WidgetChipSpec::Bluetooth { devices } if devices.is_empty() => {
                sample = true;
                devices.push((
                    widgets::telemetry::BluetoothDeviceKind::Mouse,
                    84,
                    false,
                    false,
                ));
                devices.push((
                    widgets::telemetry::BluetoothDeviceKind::Generic,
                    62,
                    false,
                    false,
                ));
            }
            WidgetChipSpec::Storage { drives } if drives.is_empty() => {
                sample = true;
                drives.push(("C:".to_owned(), "156 / 256 GB".to_owned()));
                drives.push(("D:".to_owned(), "210 / 512 GB".to_owned()));
            }
            WidgetChipSpec::SystemStats { columns } => {
                use crate::dock::dcomp::SystemStatColumn;
                if stats_preview_needs_fixture(columns) {
                    let show_cpu = self.settings.stats_meters & 1 != 0;
                    let show_ram = self.settings.stats_meters & 2 != 0;
                    let show_gpu = self.settings.stats_meters & 16 != 0;
                    let show_gpu_temp = self.settings.stats_meters & 32 != 0;
                    if show_cpu || show_ram || show_gpu || show_gpu_temp {
                        sample = true;
                        columns.clear();
                        for (show, key, pct, color) in [
                            (show_cpu, "StatsCpuShort", 24, pal.widget_blue),
                            (show_ram, "StatsRamShort", 50, pal.widget_accent),
                            (show_gpu, "StatsGpuShort", 37, pal.success),
                        ] {
                            if show {
                                columns.push(SystemStatColumn {
                                    label: loc::t(key),
                                    value_text: widgets::format_percent(pct),
                                    ratio: pct as f32 / 100.0,
                                    bar_color: color,
                                    warm_text: false,
                                });
                            }
                        }
                        if show_gpu_temp {
                            let unit = widgets::weather_unit(&self.settings);
                            columns.push(SystemStatColumn {
                                label: loc::t(match unit {
                                    opentaskbar_core::settings::TemperatureUnit::Celsius => {
                                        "GpuCelsius"
                                    }
                                    opentaskbar_core::settings::TemperatureUnit::Fahrenheit => {
                                        "GpuFahrenheit"
                                    }
                                }),
                                value_text: widgets::telemetry::format_temperature(68.0, unit),
                                ratio: 0.68,
                                bar_color: pal.success,
                                warm_text: false,
                            });
                        }
                    }
                }
            }
            WidgetChipSpec::NetSpeed {
                down,
                up,
                down_history,
                up_history,
                ..
            } if net_preview_needs_fixture(
                down,
                up,
                down_history.is_empty() || up_history.is_empty(),
            ) =>
            {
                sample = true;
                "12.4 MB/s".clone_into(down);
                "2.1 MB/s".clone_into(up);
                *down_history = vec![0.25, 0.6, 0.45, 0.8, 0.5, 0.9, 0.7, 0.55];
                *up_history = vec![0.2, 0.3, 0.5, 0.25, 0.4, 0.6, 0.3, 0.45];
            }
            WidgetChipSpec::Media {
                title,
                artist,
                position_text,
                duration_text,
                progress,
                ..
            } if title.is_empty() || *title == loc::t("MediaNothingPlaying") => {
                sample = true;
                "Midnight Drive".clone_into(title);
                *artist = loc::t("WidgetPreviewSampleData");
                "1:24".clone_into(position_text);
                "3:42".clone_into(duration_text);
                *progress = 0.38;
            }
            WidgetChipSpec::AiDual { rows, .. } => {
                for (index, (_, used, color, reset)) in rows.iter_mut().enumerate() {
                    if used.is_none() {
                        sample = true;
                        *used = Some(if index == 0 { 0.36 } else { 0.62 });
                        *color = pal.accent;
                        "2h".clone_into(reset);
                    }
                }
            }
            WidgetChipSpec::AiOpenCode { columns } => {
                for (_, value, used, color, reset) in columns {
                    if used.is_none() {
                        sample = true;
                        *value = widgets::format_percent(58);
                        *used = Some(0.42);
                        *color = pal.accent;
                        "2h".clone_into(reset);
                    }
                }
            }
            WidgetChipSpec::AiCopilot {
                value_text,
                meta_text,
                used,
                ..
            } if used.is_none() => {
                sample = true;
                *value_text = widgets::format_percent(58);
                "2h".clone_into(meta_text);
                *used = Some(0.42);
            }
            WidgetChipSpec::AiBalance { value_text, .. }
                if value_text == "-" || value_text == "—" =>
            {
                sample = true;
                "$12.50".clone_into(value_text);
            }
            WidgetChipSpec::Custom { value, .. }
                if value.is_empty() || value == "-" || value == "—" =>
            {
                sample = true;
                "42".clone_into(value);
            }
            WidgetChipSpec::Prayer {
                available,
                period,
                next_name,
                next_time,
                countdown,
                city,
                status,
            } if !*available => {
                sample = true;
                *available = true;
                *period = Some(crate::widgets::telemetry::PrayerPeriod::Asr);
                *next_name = loc::t("PrayerMaghrib");
                "17:41".clone_into(next_time);
                *countdown = Some(loc::t_fmt("PrayerRemaining", &["42"]));
                "Ankara".clone_into(city);
                *status = None;
            }
            _ => {}
        }
        let chip_width = preview_width_for_spec(&spec, default_width, &self.settings, density);
        let dark_sky = is_dark || widget_surface.background == SurfaceBackground::TrueBlack;
        let system_colors = matches!(
            spec,
            WidgetChipSpec::Clock { .. } | WidgetChipSpec::Weather { .. }
        )
        .then(crate::platform::win32::forced_window_colors)
        .flatten();
        let scene = spec.atmosphere();
        let sky = scene
            .filter(|_| {
                matches!(
                    spec,
                    WidgetChipSpec::Clock { .. } | WidgetChipSpec::Weather { .. }
                ) && !sample
                    && widget_surface.background != SurfaceBackground::None
                    && system_colors.is_none()
            })
            .map(|scene| scene.palette(dark_sky));
        let chip_with_pad = |inner: gpui::Div, pad_x: f32| -> AnyElement {
            let content = div()
                .w(px(chip_width))
                .h(px(chip_height))
                .flex_shrink_0()
                .px(px(pad_x))
                .rounded(px(chip_radius))
                .bg(rgba(chip_bg))
                .when(
                    widget_surface.background != SurfaceBackground::None,
                    |card| card.border_1().border_color(rgba(chip_bd)),
                )
                .when_some(system_colors, |card, (ink, base)| {
                    card.bg(c_rgba(base, 255)).border_color(c_rgba(ink, 255))
                })
                .when_some(sky, |card, sky| {
                    let border = self
                        .settings
                        .widget_border_color
                        .as_deref()
                        .and_then(crate::design::parse_hex_rgb)
                        .unwrap_or(sky.accent);
                    let base = if widget_surface.background == SurfaceBackground::TrueBlack {
                        (0, 0, 0)
                    } else {
                        crate::dock::dynamic_island::SurfaceAtmosphere::glass_base(dark_sky)
                    };
                    let stop = |rgb| {
                        c_rgba(
                            crate::widgets::media_ambient::composite_over(
                                rgb,
                                if dark_sky { 0.38 } else { 0.24 },
                                base,
                            ),
                            255,
                        )
                    };
                    card.border_color(c_rgba(border, 0x70))
                        .bg(gpui::linear_gradient(
                            120.0,
                            gpui::linear_color_stop(stop(sky.colors[0]), 0.0),
                            gpui::linear_color_stop(stop(sky.colors[2]), 1.0),
                        ))
                })
                .flex()
                .items_center()
                .gap(px(8.0))
                .overflow_hidden()
                .child(inner);
            content.into_any_element()
        };
        let chip = |inner: gpui::Div| chip_with_pad(inner, 8.0);
        let meter = |ratio: f32, col: (u8, u8, u8), bar_w: f32, height: f32| {
            let Some(fill_w) = preview_meter_fill_width(ratio, bar_w) else {
                return div()
                    .w(px(bar_w))
                    .text_size(px(fonts::scaled_size(9.0)))
                    .text_color(rgba(t.dock_preview_sub))
                    .overflow_hidden()
                    .child(loc::t("SystemDataUnavailable"))
                    .into_any_element();
            };
            div()
                .w(px(bar_w))
                .h(px(height))
                .rounded(px(height / 2.0))
                .bg(rgba(track_bg))
                .overflow_hidden()
                .child(
                    div()
                        .w(px(fill_w))
                        .h_full()
                        .rounded(px(height / 2.0))
                        .bg(c_rgba(col, 0xff)),
                )
                .into_any_element()
        };
        let mini_bar = |ratio, col, width| meter(ratio, col, width, 4.0);
        let storage_bar = |ratio, col, width| meter(ratio, col, width, 2.0);
        let quota_bar = |ratio: Option<f32>, col, width| match ratio {
            Some(value) => mini_bar(crate::design::remaining_quota_ratio(value), col, width),
            None => div()
                .w(px(width))
                .text_size(px(fonts::scaled_size(9.0)))
                .text_color(rgba(t.dock_preview_sub))
                .child("—")
                .into_any_element(),
        };

        let vdiv = || {
            div()
                .w(px(1.0))
                .h(px(18.0))
                .bg(rgba(t.separator))
                .flex_shrink_0()
        };
        let txt = |sz: f32, col: u32, text: String| {
            div()
                .text_size(px(fonts::scaled_size(sz)))
                .text_color(rgba(col))
                .child(text)
        };
        let txt_w = |sz: f32, weight: gpui::FontWeight, col: u32, text: String| {
            txt(sz, col, text).font_weight(weight)
        };
        let hrow = |gap: f32| div().flex().items_center().gap(px(gap));
        let vcol = |gap: f32| div().flex().flex_col().gap(px(gap));
        let ink = system_colors
            .map(|(ink, _)| ink)
            .or_else(|| sky.map(|_| crate::dock::dynamic_island::SurfaceAtmosphere::ink(dark_sky)))
            .map(|rgb| crate::design::gpui_rgba(rgb, 255));
        let fg = ink.unwrap_or(t.dock_preview_fg);
        let sub = ink.unwrap_or(t.dock_preview_sub);
        let preview = match spec {
            WidgetChipSpec::Clock {
                time,
                date,
                weekday,
                ..
            } => {
                let show_weekday = !clock_weekday_is_redundant(&date, &weekday);
                chip(
                    hrow(7.0)
                        .child(icon_glyph("\u{E823}", 13.0, sub))
                        .child(txt_w(14.0, gpui::FontWeight::BOLD, fg, time))
                        .child(
                            vcol(0.0)
                                .child(txt_w(10.0, gpui::FontWeight::SEMIBOLD, fg, date))
                                .when(show_weekday, |col| col.child(txt(9.0, sub, weekday))),
                        ),
                )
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
                if !available {
                    chip(
                        txt(11.0, sub, condition)
                            .whitespace_nowrap()
                            .overflow_hidden(),
                    )
                } else {
                    let show_range =
                        today_range.is_some() && widgets::weather_show_range(chip_width);
                    let temp_size = if show_range { 18.0 } else { 15.0 };
                    let mut row = hrow(7.0)
                        .min_w_0()
                        .child(icon_glyph(
                            match kind {
                                crate::widgets::WeatherKind::Storm => "\u{E945}",
                                crate::widgets::WeatherKind::Snow => "\u{E9CA}",
                                crate::widgets::WeatherKind::Rain => "\u{EB42}",
                                crate::widgets::WeatherKind::Cloudy => "\u{E753}",
                                crate::widgets::WeatherKind::Clear if !sample && scene.is_some_and(crate::dock::dynamic_island::SurfaceAtmosphere::is_clear_night) => "\u{E708}",
                                crate::widgets::WeatherKind::Clear => "\u{E706}",
                            },
                            15.0,
                            crate::design::gpui_rgba(
                                system_colors.map_or_else(
                                    || {
                                        if dark_sky != is_dark {
                                            crate::widgets::weather_icon_color(kind, dark_sky)
                                        } else {
                                            icon_color
                                        }
                                    },
                                    |(ink, _)| ink,
                                ),
                                0xff,
                            ),
                        ))
                        .child(
                            txt_w(temp_size, gpui::FontWeight::BOLD, fg, temp)
                                .whitespace_nowrap()
                                .flex_shrink_0(),
                        )
                        .child(
                            vcol(0.0)
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(
                                    txt_w(10.0, gpui::FontWeight::SEMIBOLD, fg, place)
                                        .whitespace_nowrap()
                                        .overflow_hidden(),
                                )
                                .child(
                                    txt(9.0, sub, condition)
                                        .whitespace_nowrap()
                                        .overflow_hidden(),
                                ),
                        );
                    if let Some(range) = today_range.filter(|_| show_range) {
                        // Secondary info: extra breathing room around the divider and muted
                        // high/low so the current temperature + city stay the focal point.
                        row = row.child(vdiv().mx(px(4.0))).child(
                            vcol(0.0)
                                .flex_shrink_0()
                                .opacity(0.85)
                                .child(txt(9.0, sub, loc::t("Today")))
                                .child(
                                    txt_w(10.0, gpui::FontWeight::MEDIUM, sub, range)
                                        .whitespace_nowrap(),
                                ),
                        );
                    }
                    chip(row)
                }
            }
            WidgetChipSpec::Prayer {
                available,
                period: _,
                next_name,
                next_time,
                countdown,
                city,
                status,
            } => {
                if !available {
                    chip(txt(11.0, sub, status.clone().unwrap_or_default()))
                } else {
                    let primary = if next_name.is_empty() {
                        next_time.clone()
                    } else {
                        format!("{next_name} · {next_time}")
                    };
                    let secondary = countdown.clone().unwrap_or_else(|| city.clone());
                    chip(
                        hrow(7.0).child(icon_glyph("\u{E708}", 13.0, sub)).child(
                            vcol(0.0)
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(
                                    txt_w(11.0, gpui::FontWeight::SEMIBOLD, fg, primary)
                                        .whitespace_nowrap()
                                        .overflow_hidden(),
                                )
                                .child(
                                    txt(9.0, sub, secondary)
                                        .whitespace_nowrap()
                                        .overflow_hidden(),
                                ),
                        ),
                    )
                }
            }
            WidgetChipSpec::DayProgress {
                ratio,
                percent: _,
                unit,
            } => {
                let pct = format!("{:.0}", (ratio * 100.0).clamp(0.0, 100.0));
                let pct_text = loc::t_fmt("OpacityPercent", &[&pct]);
                chip(
                    hrow(8.0)
                        .child(progress_ring(
                            20.0,
                            2.5,
                            ratio,
                            crate::design::gpui_rgba(pal.widget_blue, 0x38),
                            crate::design::gpui_rgba(pal.widget_blue, 0xff),
                        ))
                        .child(
                            vcol(0.0)
                                .child(txt_w(12.0, gpui::FontWeight::SEMIBOLD, fg, pct_text))
                                .child(txt(9.0, sub, unit)),
                        ),
                )
            }
            WidgetChipSpec::Timed {
                is_focus,
                running,
                text,
            } => {
                let active_col = crate::design::gpui_rgba(pal.selected_fg, 0xff);
                chip(
                    hrow(7.0)
                        .child(if is_focus {
                            let ring_col = if running {
                                active_col
                            } else {
                                crate::design::gpui_rgba(pal.widget_accent, 0xcc)
                            };
                            progress_ring(18.0, 2.4, 0.72, track_bg, ring_col).into_any_element()
                        } else {
                            icon_glyph(
                                if id == "countdown" {
                                    "\u{EA8F}"
                                } else {
                                    "\u{E916}"
                                },
                                13.0,
                                if running { active_col } else { sub },
                            )
                            .into_any_element()
                        })
                        .child(txt_w(12.0, gpui::FontWeight::SEMIBOLD, fg, text))
                        .child(
                            div()
                                .size(px(22.0))
                                .rounded(px(6.0))
                                .bg(rgba(if running {
                                    crate::design::gpui_rgba(pal.selected_fill, 0xff)
                                } else {
                                    track_bg
                                }))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon_glyph(
                                    if running { "\u{E769}" } else { "\u{E768}" },
                                    10.0,
                                    if running { active_col } else { fg },
                                )),
                        ),
                )
            }
            WidgetChipSpec::SystemStats { columns } => {
                if columns.is_empty() {
                    chip(txt(11.0, sub, "—".to_owned()))
                } else {
                    let warm_col = if is_dark {
                        crate::design::gpui_rgba(pal.warning, 0xff)
                    } else {
                        0xb45309ff
                    };
                    let shown = columns.len().min(widgets::STATS_MAX_COLUMNS);
                    let layout = widgets::stats_column_layout(chip_width, shown);
                    let metrics = widgets::stats_row_layout(chip_height, 1.0);
                    let column_gap = (layout.gap - 1.0).max(2.0);
                    let mut row = hrow(column_gap).h_full();
                    for (idx, col) in columns.into_iter().take(shown).enumerate() {
                        if idx > 0 {
                            row = row.child(vdiv());
                        }
                        let fill_w = (layout.column_width * col.ratio.clamp(0.0, 1.0)).round();
                        row = row.child(
                            vcol(1.0)
                                .h_full()
                                .w(px(layout.column_width))
                                .flex_shrink_0()
                                .justify_center()
                                .child(
                                    txt_w(
                                        metrics.label_size,
                                        gpui::FontWeight::SEMIBOLD,
                                        sub,
                                        col.label,
                                    )
                                    .w_full()
                                    .whitespace_nowrap()
                                    .overflow_hidden(),
                                )
                                .child(
                                    txt_w(
                                        metrics.value_size,
                                        gpui::FontWeight::SEMIBOLD,
                                        if col.warm_text { warm_col } else { fg },
                                        col.value_text,
                                    )
                                    .w_full()
                                    .whitespace_nowrap()
                                    .overflow_hidden(),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(metrics.bar_h))
                                        .rounded(px(metrics.bar_h / 2.0))
                                        .bg(rgba(track_bg))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .w(px(fill_w))
                                                .h_full()
                                                .rounded(px(metrics.bar_h / 2.0))
                                                .bg(c_rgba(col.bar_color, 0xff)),
                                        ),
                                ),
                        );
                    }
                    chip_with_pad(row, layout.pad_x)
                }
            }
            WidgetChipSpec::NetSpeed {
                down,
                up,
                down_history,
                up_history,
                compact,
            } => {
                let down_col: (u8, u8, u8) = (0x22, 0xc5, 0x5e);
                let up_col: (u8, u8, u8) = (0xec, 0x48, 0x99);
                let speed_line = |glyph: &'static str, tint: (u8, u8, u8), raw: &str| {
                    let (num, unit) = raw.rsplit_once(' ').map_or_else(
                        || (raw.to_owned(), String::new()),
                        |(n, u)| (n.to_owned(), u.to_owned()),
                    );
                    hrow(4.0)
                        .child(icon_glyph(glyph, 9.0, crate::design::gpui_rgba(tint, 0xff)))
                        .child(txt_w(11.0, gpui::FontWeight::SEMIBOLD, fg, num))
                        .child(txt(9.5, sub, unit))
                };
                let lane_bg = if is_dark { 0xffff_ff0c } else { 0x0000_000a };
                let chart_lane = |samples: Vec<f32>, col: (u8, u8, u8)| {
                    div()
                        .w(px(38.0))
                        .h(px(11.0))
                        .px(px(1.5))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .bg(rgba(lane_bg))
                        .flex()
                        .items_end()
                        .gap(px(1.5))
                        .children(samples.into_iter().take(10).map(|v| {
                            let bh = 9.0 * v.clamp(0.0, 1.0);
                            div()
                                .flex_1()
                                .h(px(bh))
                                .rounded_t(px(1.0))
                                .bg(c_rgba(col, 0xd8))
                        }))
                };
                let speed_rows = vcol(2.0)
                    .child(speed_line("\u{E74B}", down_col, &down))
                    .child(speed_line("\u{E74A}", up_col, &up));
                if compact {
                    chip(hrow(8.0).child(speed_rows))
                } else {
                    let stacked_charts = vcol(2.5)
                        .child(chart_lane(down_history, down_col))
                        .child(chart_lane(up_history, up_col));
                    chip(
                        hrow(8.0)
                            .child(stacked_charts)
                            .child(vdiv())
                            .child(speed_rows),
                    )
                }
            }
            WidgetChipSpec::BatteryLiquid {
                present,
                percent,
                charging,
                ..
            } => {
                if !present {
                    chip(
                        hrow(6.0)
                            .child(icon_glyph("\u{E850}", 14.0, sub))
                            .child(txt(11.0, sub, "—".to_owned())),
                    )
                } else {
                    let ratio = (percent as f32 / 100.0).clamp(0.04, 1.0);
                    let fill_col = if percent <= 25 {
                        (0xec, 0x5e, 0x6c)
                    } else if percent <= 50 {
                        (0xf2, 0xb8, 0x4e)
                    } else {
                        (0x34, 0xbf, 0xa3)
                    };
                    let chamber_bg = if is_dark { 0x0000_0048 } else { 0x1818_1b16 };
                    let chamber_bd = if is_dark { 0xffff_ff1f } else { 0x1818_1b1a };
                    let nub_bg = if percent >= 98 {
                        crate::design::gpui_rgba(fill_col, 0xf2)
                    } else if is_dark {
                        0xffff_ff3d
                    } else {
                        0x1818_1b38
                    };
                    let battery_w = chip_width.max(64.0);
                    let chamber_w = (battery_w - 14.0).max(40.0);
                    let fill_w = (chamber_w * ratio).round();
                    let text_col = if !is_dark && percent < 50 {
                        t.text_primary
                    } else {
                        0xffff_ffff
                    };
                    div()
                        .w(px(battery_w))
                        .h(px(chip_height))
                        .p(px(4.0))
                        .rounded(px(12.0))
                        .bg(rgba(chip_bg))
                        .border_1()
                        .border_color(rgba(chip_bd))
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .relative()
                                .w(px(chamber_w))
                                .h_full()
                                .rounded(px(8.0))
                                .bg(rgba(chamber_bg))
                                .border_1()
                                .border_color(rgba(chamber_bd))
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top_0()
                                        .bottom_0()
                                        .w(px(fill_w))
                                        .bg(c_rgba(fill_col, 0xf2)),
                                )
                                .child(
                                    hrow(3.0)
                                        .relative()
                                        .when(charging, |row| {
                                            row.child(icon_glyph("\u{E945}", 11.0, text_col))
                                        })
                                        .child(txt_w(
                                            13.0,
                                            gpui::FontWeight::SEMIBOLD,
                                            text_col,
                                            loc::t_fmt("OpacityPercent", &[&percent.to_string()]),
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .w(px(2.5))
                                .h(px(12.0))
                                .rounded(px(1.5))
                                .bg(rgba(nub_bg)),
                        )
                        .into_any_element()
                }
            }
            WidgetChipSpec::Bluetooth { devices } => chip(
                hrow(8.0)
                    .when(devices.is_empty(), |row| {
                        row.child(txt(11.0, sub, "—".to_owned()))
                    })
                    .children(devices.into_iter().take(2).enumerate().map(
                        |(i, (kind, pct, low, full))| {
                            let val_col = if low {
                                crate::design::gpui_rgba(pal.warning, 0xff)
                            } else if full {
                                0x34d399ff
                            } else {
                                fg
                            };
                            hrow(5.0)
                                .when(i > 0, |el| el.child(vdiv()))
                                .child(icon_glyph(kind.fluent_glyph(), 13.0, sub))
                                .child(txt_w(
                                    11.0,
                                    gpui::FontWeight::SEMIBOLD,
                                    val_col,
                                    loc::t_fmt("OpacityPercent", &[&pct.to_string()]),
                                ))
                        },
                    )),
            ),
            WidgetChipSpec::Storage { drives } => {
                let shown = drives.len().min(3);
                if shown == 0 {
                    chip(
                        div()
                            .text_size(px(fonts::scaled_size(10.0)))
                            .text_color(rgba(t.dock_preview_sub))
                            .child("—"),
                    )
                } else {
                    let gap = 9.0;
                    let segment_width =
                        ((chip_width - 16.0 - gap * (shown.saturating_sub(1) as f32))
                            / shown as f32)
                            .max(40.0);
                    chip(div().h_full().flex().items_center().gap(px(0.0)).children(
                        drives.into_iter().take(3).enumerate().map(
                            |(index, (letter, capacity))| {
                                let ratio = if sample {
                                    Some(if index == 0 {
                                        156.0 / 256.0
                                    } else {
                                        210.0 / 512.0
                                    })
                                } else {
                                    widgets::chip_storage_ratio(&letter)
                                };
                                let pct = ratio.map(|r| (r * 100.0).round() as u32);
                                let bar_color = match pct {
                                    Some(used) if used >= 90 => pal.danger,
                                    Some(used) if used >= 75 => pal.warning,
                                    _ => pal.accent,
                                };
                                let pct_label =
                                    pct.map_or_else(|| "—".to_owned(), widgets::format_percent);
                                let mut segment = div()
                                    .w(px(segment_width))
                                    .h_full()
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .justify_center()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(txt_w(10.5, gpui::FontWeight::BOLD, fg, letter))
                                            .child(txt_w(
                                                9.5,
                                                gpui::FontWeight::SEMIBOLD,
                                                sub,
                                                pct_label,
                                            )),
                                    )
                                    .child(txt(9.0, sub, capacity).w_full().overflow_hidden());
                                if let Some(ratio) = ratio {
                                    segment = segment.child(storage_bar(
                                        ratio,
                                        bar_color,
                                        (segment_width - 4.0).max(20.0),
                                    ));
                                }
                                if index == 0 {
                                    segment
                                } else {
                                    hrow(4.0).h_full().child(vdiv()).child(segment)
                                }
                            },
                        ),
                    ))
                }
            }
            WidgetChipSpec::Media {
                title,
                artist,
                position_text,
                duration_text,
                progress,
                time_left,
                ..
            } => {
                // Use live cover palette when playing, or extract from the deterministic sample
                // artwork buffer through the exact same `extract_ambient_palette` algorithm.
                let live_palette = (!sample)
                    .then(|| self.widget_runtime.media_ambient_palette())
                    .flatten();
                let preview_palette = live_palette.or_else(|| {
                    let art = widgets::media_ambient::sample_preview_artwork();
                    widgets::media_ambient::extract_ambient_palette(art.0, art.1, &art.2)
                });
                let os_animations = crate::platform::win32::client_area_animations_enabled();
                let playing_preview = if sample {
                    true
                } else {
                    self.widget_runtime.is_media_playing()
                };
                let ambient_mode = widgets::media_ambient::resolve_ambient_mode(
                    &self.settings,
                    widgets::media_ambient::AmbientModeInput {
                        has_palette: preview_palette.is_some(),
                        playing: playing_preview,
                        os_animations,
                        visible: true,
                    },
                );
                let accent_rgb = if ambient_mode.is_active() {
                    preview_palette.map_or(pal.accent, |p| p.accent)
                } else {
                    pal.accent
                };
                let media_w = chip_width;
                let art_sz = (chip_height - 20.0).clamp(16.0, 28.0);
                let (scrim_rgb, scrim_alpha) =
                    widgets::media_ambient::adaptive_scrim_for_foreground(pal.text_primary);
                let scrim_bg = crate::design::gpui_rgba(
                    scrim_rgb,
                    (scrim_alpha * 255.0).round().clamp(0.0, 255.0) as u8,
                );
                let has_timeline = !position_text.is_empty() && !duration_text.is_empty();
                let is_live = !position_text.is_empty() && duration_text.is_empty();

                let mut card = div()
                    .relative()
                    .w(px(media_w))
                    .h(px(chip_height))
                    .flex_shrink_0()
                    .rounded(px(chip_radius))
                    .bg(rgba(chip_bg))
                    .when(widget_surface.background != SurfaceBackground::None, |c| {
                        c.border_1().border_color(rgba(chip_bd))
                    })
                    .overflow_hidden();

                if let Some(palette) = preview_palette
                    && ambient_mode.is_active()
                {
                    let opacity = ambient_mode.opacity();
                    let positions = match ambient_mode {
                        widgets::media_ambient::AmbientRenderMode::Animated {
                            cycle_secs, ..
                        } => widgets::media_ambient::ambient_blob_positions(
                            self.widget_runtime.now_secs() as f32,
                            cycle_secs,
                        ),
                        _ => widgets::media_ambient::ambient_blob_positions(0.0, 0.0),
                    };
                    let blob_w = (media_w * 0.68).max(chip_height * 1.4);
                    let blob_h = (chip_height * 1.85).max(blob_w * 0.55);
                    let blob_alpha = ((opacity * 0.78) * 255.0).round().clamp(0.0, 255.0) as u8;
                    for (i, &(nx, ny)) in positions.iter().enumerate() {
                        let bx = media_w * nx - blob_w * 0.5;
                        let by = chip_height * ny - blob_h * 0.5;
                        card = card.child(
                            div()
                                .absolute()
                                .left(px(bx))
                                .top(px(by))
                                .w(px(blob_w))
                                .h(px(blob_h))
                                .rounded(px(blob_h * 0.5))
                                .bg(c_rgba(palette.colors[i], blob_alpha)),
                        );
                    }
                    card = card.child(div().absolute().inset_0().bg(rgba(scrim_bg)));
                }

                // Foreground matches the live dock Media chip: album art, title/artist, transport
                // controls on the upper band and a full-width dynamic progress row on the bottom.
                let art_box = div()
                    .size(px(art_sz))
                    .flex_shrink_0()
                    .rounded(px(6.0))
                    .bg(c_rgba(
                        preview_palette.map_or(pal.accent, |p| p.colors[0]),
                        0xe6,
                    ))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon_glyph(
                        "\u{E8D6}",
                        (art_sz * 0.5).clamp(10.0, 14.0),
                        0xffff_ffff,
                    ));

                let top_row = div()
                    .w_full()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .overflow_hidden()
                    .child(art_box)
                    .child(
                        vcol(0.0)
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                txt_w(10.5, gpui::FontWeight::SEMIBOLD, fg, title)
                                    .whitespace_nowrap()
                                    .overflow_hidden(),
                            )
                            .when(!artist.is_empty(), |col| {
                                col.child(
                                    txt(9.0, sub, artist).whitespace_nowrap().overflow_hidden(),
                                )
                            }),
                    )
                    .when(time_left.is_some(), |row| {
                        row.child(
                            txt(9.0, sub, time_left.clone().unwrap_or_default())
                                .whitespace_nowrap()
                                .flex_shrink_0(),
                        )
                    })
                    .child(
                        hrow(4.0)
                            .flex_shrink_0()
                            .child(icon_glyph("\u{E892}", 10.0, fg))
                            .child(
                                div()
                                    .size(px(20.0))
                                    .rounded(px(6.0))
                                    .bg(c_rgba(accent_rgb, 0x38))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon_glyph(
                                        if playing_preview {
                                            "\u{E769}"
                                        } else {
                                            "\u{E768}"
                                        },
                                        10.5,
                                        crate::design::gpui_rgba(accent_rgb, 0xff),
                                    )),
                            )
                            .child(icon_glyph("\u{E893}", 10.0, fg)),
                    );

                let mut foreground = div()
                    .relative()
                    .w_full()
                    .h_full()
                    .px(px(8.0))
                    .py(px(3.0))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .child(top_row);

                if has_timeline {
                    let bar_pct = (progress.clamp(0.0, 1.0) * 100.0).round();
                    foreground = foreground.child(
                        div()
                            .w_full()
                            .h(px(11.0))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .child(txt(8.5, sub, position_text).flex_shrink_0())
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(2.5))
                                    .rounded(px(1.25))
                                    .bg(rgba(track_bg))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .w(gpui::relative(bar_pct / 100.0))
                                            .h_full()
                                            .rounded(px(1.25))
                                            .bg(c_rgba(accent_rgb, 0xff)),
                                    ),
                            )
                            .child(txt(8.5, sub, duration_text).flex_shrink_0()),
                    );
                } else if is_live {
                    foreground = foreground.child(
                        hrow(4.0)
                            .h(px(11.0))
                            .child(
                                div()
                                    .size(px(5.0))
                                    .rounded(px(2.5))
                                    .bg(c_rgba(pal.danger, 0xf2)),
                            )
                            .child(txt(8.5, sub, position_text)),
                    );
                }

                card.child(foreground).into_any_element()
            }
            WidgetChipSpec::Audio { volume, muted } => {
                let silent = muted || volume == 0;
                let glyph = if silent {
                    "\u{E74F}"
                } else if volume < 50 {
                    "\u{E993}"
                } else {
                    "\u{E995}"
                };
                let display_pct = if muted { 0 } else { volume };
                let col = if silent { sub } else { fg };
                chip(hrow(6.0).child(icon_glyph(glyph, 13.0, col)).child(txt_w(
                    12.0,
                    gpui::FontWeight::SEMIBOLD,
                    col,
                    loc::t_fmt("OpacityPercent", &[&display_pct.to_string()]),
                )))
            }
            WidgetChipSpec::QuickSettings { pills } => chip(hrow(4.0).children(
                pills.into_iter().enumerate().map(|(i, (glyph, active))| {
                    let is_night = i == 2;
                    let bg = if !active {
                        0x00000000
                    } else if is_night {
                        if is_dark { 0xfbbf2428 } else { 0xd9770624 }
                    } else if is_dark {
                        0xffffff24
                    } else {
                        0x18181b1a
                    };
                    let pill_fg = if !active {
                        if is_dark { 0xf4f4f55c } else { 0x18181b5c }
                    } else if is_night {
                        if is_dark { 0xfcd34dff } else { 0xb45309ff }
                    } else {
                        fg
                    };
                    div()
                        .size(px(30.0))
                        .rounded(px(15.0))
                        .bg(rgba(bg))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            txt(13.5, pill_fg, glyph)
                                .font_family(crate::design::icons::icon_font_family())
                                .font_weight(gpui::FontWeight::NORMAL),
                        )
                }),
            )),
            WidgetChipSpec::Keyboard { code } => chip(
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(txt_w(12.0, gpui::FontWeight::BOLD, fg, code)),
            ),
            WidgetChipSpec::AiDual {
                provider_id,
                brand_color,
                rows,
                ..
            } => {
                let dot_col =
                    brand_color.unwrap_or_else(|| widgets::ai_provider_color(provider_id));
                chip(
                    hrow(8.0)
                        .child(ai_brand_badge(provider_id, dot_col, is_dark))
                        .child(vcol(3.0).children(rows.into_iter().take(2).map(
                            |(lbl, used, col, reset)| {
                                hrow(5.0)
                                    .child(txt(9.0, sub, lbl).w(px(18.0)))
                                    .child(quota_bar(used, col, 48.0))
                                    .child(txt(9.0, sub, reset))
                            },
                        ))),
                )
            }
            WidgetChipSpec::AiOpenCode { columns } => chip(
                hrow(8.0)
                    .child(ai_brand_badge(
                        "aiusage_opencode",
                        widgets::ai_provider_color_for_theme("aiusage_opencode", is_dark),
                        is_dark,
                    ))
                    .child(hrow(7.0).children(columns.into_iter().take(3).map(
                        |(lbl, val, used, col, _)| {
                            vcol(2.0)
                                .child(
                                    hrow(3.0)
                                        .w(px(40.0))
                                        .justify_between()
                                        .child(txt(8.5, sub, lbl))
                                        .child(txt_w(9.0, gpui::FontWeight::SEMIBOLD, fg, val)),
                                )
                                .child(quota_bar(used, col, 40.0))
                        },
                    ))),
            ),
            WidgetChipSpec::AiCopilot {
                value_text,
                meta_text,
                used,
                bar_color,
            } => chip(
                hrow(8.0)
                    .child(ai_brand_badge("aiusage_copilot", bar_color, is_dark))
                    .child(
                        vcol(3.0)
                            .child(txt_w(11.0, gpui::FontWeight::SEMIBOLD, fg, value_text))
                            .child(quota_bar(used, bar_color, 48.0)),
                    )
                    .child(txt(9.5, fg, meta_text)),
            ),
            WidgetChipSpec::AiBalance {
                provider_id,
                name,
                value_text,
                ..
            } => chip(
                hrow(7.0)
                    .child(ai_brand_badge(
                        provider_id,
                        widgets::ai_provider_color_for_theme(provider_id, is_dark),
                        is_dark,
                    ))
                    .child(vdiv())
                    .child(vcol(0.0).child(txt(9.0, sub, name.to_owned())).child(txt_w(
                        11.0,
                        gpui::FontWeight::SEMIBOLD,
                        fg,
                        value_text,
                    ))),
            ),
            WidgetChipSpec::Simple {
                icon_color,
                top,
                bottom,
                ..
            } => chip(
                hrow(7.0)
                    .child(icon_glyph(
                        widget_glyph(id),
                        13.0,
                        crate::design::gpui_rgba(icon_color, 0xff),
                    ))
                    .child(
                        vcol(0.0)
                            .child(txt_w(11.0, gpui::FontWeight::SEMIBOLD, fg, top))
                            .child(txt(9.0, sub, bottom)),
                    ),
            ),
            WidgetChipSpec::Icon { icon, icon_color } => {
                let tint = crate::design::gpui_rgba(icon_color, 0xff);
                let icon_node: AnyElement = match icon {
                    WidgetIcon::Glyph(code) => icon_glyph_owned(
                        char::from_u32(u32::from(code))
                            .unwrap_or('\u{E8FE}')
                            .to_string(),
                        14.0,
                        tint,
                    )
                    .into_any_element(),
                    WidgetIcon::Asset(path) => {
                        img(SharedString::from(path.to_string_lossy().into_owned()))
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded(px(2.0))
                            .flex_shrink_0()
                            .into_any_element()
                    }
                    WidgetIcon::PathData(data) => path_data_canvas(&data, icon_color, 14.0)
                        .map_or_else(
                            || icon_glyph(widget_glyph(id), 14.0, tint).into_any_element(),
                            IntoElement::into_any_element,
                        ),
                };
                chip(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_node),
                )
            }
            WidgetChipSpec::Custom {
                label,
                value,
                color,
                ratio,
                icon,
                details,
            } => {
                let tint = crate::design::gpui_rgba(color, 0xff);
                let icon_node: AnyElement = match icon {
                    WidgetIcon::Glyph(code) => icon_glyph_owned(
                        char::from_u32(u32::from(code))
                            .unwrap_or('\u{E81E}')
                            .to_string(),
                        13.0,
                        tint,
                    )
                    .into_any_element(),
                    WidgetIcon::Asset(path) => {
                        img(SharedString::from(path.to_string_lossy().into_owned()))
                            .w(px(13.0))
                            .h(px(13.0))
                            .rounded(px(2.0))
                            .flex_shrink_0()
                            .into_any_element()
                    }
                    WidgetIcon::PathData(data) => path_data_canvas(&data, color, 13.0).map_or_else(
                        || icon_glyph("\u{E81E}", 13.0, tint).into_any_element(),
                        IntoElement::into_any_element,
                    ),
                };
                let mut column = vcol(0.0)
                    .child(txt_w(11.0, gpui::FontWeight::SEMIBOLD, fg, value))
                    .child(txt(9.0, sub, label));
                if let Some((_, detail)) = details.first() {
                    column = column.child(txt(9.0, sub, detail.clone()));
                }
                let mut inner = hrow(7.0).child(icon_node).child(column);
                if let Some(ratio) = ratio {
                    inner = inner.child(mini_bar(ratio, color, 24.0));
                }
                chip(inner)
            }
        };
        if sample {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.0))
                .child(preview)
                .child(
                    div()
                        .text_size(px(fonts::scaled_size(9.0)))
                        .text_color(rgba(t.dock_preview_sub))
                        .child(loc::t("WidgetPreviewSampleData")),
                )
                .into_any_element()
        } else {
            preview
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_fixture_does_not_replace_valid_zero_telemetry() {
        let zero_stat = crate::dock::dcomp::SystemStatColumn {
            label: "CPU".to_owned(),
            value_text: "0%".to_owned(),
            ratio: 0.0,
            bar_color: (0, 0, 0),
            warm_text: false,
        };
        assert!(!stats_preview_needs_fixture(&[zero_stat]));
        assert!(!net_preview_needs_fixture("0 B/s", "0 B/s", true));
    }

    #[test]
    fn preview_fixture_fills_missing_stats_and_network_data() {
        assert!(stats_preview_needs_fixture(&[]));
        let unavailable = loc::t("SystemDataUnavailable");
        assert!(net_preview_needs_fixture(&unavailable, &unavailable, true));
        assert!(!net_preview_needs_fixture(
            &unavailable,
            &unavailable,
            false
        ));
    }

    #[test]
    fn preview_width_uses_the_rendered_spec_not_cached_runtime_counts() {
        use crate::dock::dcomp::{SystemStatColumn, WidgetChipSpec};
        use opentaskbar_core::settings::DockSettings;

        let settings = DockSettings::default();
        let columns = ["CPU", "RAM", "GPU", "GPU °C"]
            .into_iter()
            .map(|label| SystemStatColumn {
                label: label.to_owned(),
                value_text: "100%".to_owned(),
                ratio: 1.0,
                bar_color: (0, 0, 0),
                warm_text: false,
            })
            .collect();
        let stats = WidgetChipSpec::SystemStats { columns };
        // Cached `stats_col_count` is 2 while settings can render four meters.
        assert_eq!(
            preview_width_for_spec(&stats, 114.0, &settings, 1.0),
            widgets::stats_width_dips(4)
        );
        let bluetooth = WidgetChipSpec::Bluetooth {
            devices: vec![
                (
                    widgets::telemetry::BluetoothDeviceKind::Mouse,
                    84,
                    false,
                    false,
                ),
                (
                    widgets::telemetry::BluetoothDeviceKind::Generic,
                    62,
                    false,
                    false,
                ),
            ],
        };
        assert_eq!(
            preview_width_for_spec(&bluetooth, 78.0, &settings, 1.0),
            widgets::bluetooth_width_dips(2)
        );
    }

    #[test]
    fn compact_weather_preview_uses_the_compact_width_and_hides_the_range() {
        use opentaskbar_core::settings::DockSettings;

        let mut settings = DockSettings::default();
        settings
            .extra
            .insert("WeatherCompactMode".into(), serde_json::Value::Bool(true));
        let spec = WidgetChipSpec::Weather {
            sky_time: crate::dock::dynamic_island::SkyTime::default(),
            available: true,
            icon_color: (0, 0, 0),
            kind: crate::widgets::WeatherKind::Clear,
            temp: "22°".to_owned(),
            place: "Istanbul".to_owned(),
            condition: "Clear".to_owned(),
            today_range: Some("18° / 24°".to_owned()),
        };
        let width = preview_width_for_spec(&spec, 196.0, &settings, 1.0);
        assert_eq!(width, widgets::weather_width_dips(true));
        assert!(!widgets::weather_show_range(width));
    }
}
