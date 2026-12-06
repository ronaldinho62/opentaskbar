// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or)]
use crate::dock::dynamic_island::{SkyTime, SurfaceAtmosphere};
use crate::widgets::telemetry::TrafficWindow;
use crate::widgets::*;

/// Stats flyout click id of the system info toggle.
pub(crate) const STATS_SYSTEM_INFO_ID: u32 = 4;

impl WidgetRuntime {
    pub(crate) fn weather_spec(
        snap: &telemetry::WeatherCache,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let dash_or = |s: &str| {
            if s.is_empty() {
                "—".to_owned()
            } else {
                s.to_owned()
            }
        };
        let city = if snap.city.is_empty() {
            settings.weather_city.clone()
        } else {
            snap.city.clone()
        };
        // Chip, flyout and tooltip all use the same effective unit / formatting.
        let (temp, feels, today_range) = weather_display(snap, settings);
        let unit = weather_unit(settings);
        let wind = snap.formatted_wind(unit);
        let atmosphere = (!snap.temp_c.is_empty()).then(|| {
            SurfaceAtmosphere::Weather(
                snap.kind,
                SkyTime::from_minutes(telemetry::local_minutes_of_day()),
            )
        });
        let dark_icon = is_dark
            || (atmosphere.is_some()
                && settings.widget_background
                    == opentaskbar_core::settings::SurfaceBackground::TrueBlack);
        let mut blocks = vec![
            FlyoutBlock::HeroHeader {
                glyph: if atmosphere.is_some_and(SurfaceAtmosphere::is_clear_night) {
                    0xe708
                } else {
                    weather_icon_glyph(snap.kind)
                },
                glyph_color: weather_icon_color(snap.kind, dark_icon),
                title: if city.is_empty() {
                    loc::t("WidgetWeather")
                } else {
                    city.clone()
                },
                subtitle: Some(if snap.condition.is_empty() {
                    loc::t("WidgetWeather")
                } else {
                    snap.condition.clone()
                }),
                right_value: Some(if snap.temp_c.is_empty() {
                    "—".to_owned()
                } else {
                    temp
                }),
            },
            // Balanced 2×2 metric grid (Feels Like, Humidity, Wind, Today Hi/Lo).
            FlyoutBlock::MetricTiles(vec![
                (
                    loc::t("FeelsLikeLabel"),
                    if snap.feels_like.is_empty() {
                        "—".to_owned()
                    } else {
                        feels
                    },
                ),
                (loc::t("WeatherHumidity"), dash_or(&snap.humidity)),
                (loc::t("WeatherWind"), dash_or(&wind)),
                (loc::t("WeatherToday"), dash_or(&today_range)),
            ]),
            FlyoutBlock::StatRow {
                label: loc::t("WeatherSource"),
                value: "Open-Meteo".to_owned(),
            },
        ];
        if !snap.forecast_days.is_empty() {
            blocks.push(FlyoutBlock::Separator);
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("WeatherForecast3Days"),
                value: String::new(),
            });
            for (i, (day, condition, high_low)) in snap.forecast_days.iter().take(3).enumerate() {
                let value = if let Some((Some(hi), Some(lo))) = snap.forecast_hi_lo_c.get(i) {
                    format!(
                        "{} / {}",
                        telemetry::format_temperature(*hi, unit),
                        telemetry::format_temperature(*lo, unit)
                    )
                } else {
                    high_low.clone()
                };
                let kind = snap
                    .forecast_kinds
                    .get(i)
                    .copied()
                    .unwrap_or(WeatherKind::Cloudy);
                blocks.push(FlyoutBlock::GlyphStatRow {
                    glyph: weather_icon_glyph(kind),
                    glyph_color: weather_icon_color(kind, dark_icon),
                    icon: None,
                    label: day.clone(),
                    detail: Some(condition.clone()),
                    value,
                });
            }
        }
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![(
            1,
            loc::t("AiUsageRefresh"),
            false,
        )]));
        FlyoutSpec {
            atmosphere,
            title: String::new(),
            subtitle: None,
            width_dips: 312.0,
            blocks,
        }
    }

    pub(crate) fn prayer_flyout(&self, settings: &DockSettings) -> FlyoutSpec {
        let mut blocks = Vec::new();
        let mut buttons = Vec::new();
        if let Some(cache) = self.prayer_cache(settings)
            && let Some(moment) = self.prayer_moment(settings)
        {
            let day = &cache.days[moment.next_day_index];
            let format = |period| {
                let (utc, offset) = day.event(period);
                telemetry::format_prayer_time(utc, offset, settings.clock_24_hour)
            };
            blocks.push(FlyoutBlock::Hero {
                value: format(moment.next),
                caption: Some(format!(
                    "{} · {}",
                    loc::t("PrayerNext"),
                    moment.next.localized()
                )),
                right_meta: Some(telemetry::prayer_remaining_text(
                    settings,
                    moment.remaining_min,
                )),
                centered: false,
                large: true,
            });
            let day_label = loc::t(if moment.next_day_index == 0 {
                "Today"
            } else {
                "WeatherTomorrow"
            });
            blocks.push(FlyoutBlock::Note(format!("{day_label} · {}", day.d)));
            for period in telemetry::PrayerPeriod::ALL {
                blocks.push(FlyoutBlock::StatRow {
                    label: period.localized(),
                    value: format(period),
                });
            }
            if let Some(key) = telemetry::prayer_method_key(cache.m) {
                blocks.push(FlyoutBlock::StatRow {
                    label: loc::t("PrayerMethodLabel"),
                    value: loc::t(key),
                });
            }
        }
        if settings.prayer_location().is_some() {
            let status = if self.prayer_fetching() {
                Some("PrayerStatusFetching")
            } else if self.prayer_error_status_key().is_some() && !blocks.is_empty() {
                Some("PrayerStatusCached")
            } else if blocks.is_empty() {
                Some("PrayerUnavailable")
            } else if self
                .prayer
                .lock()
                .ok()
                .and_then(|g| g.cooldown_until)
                .is_some_and(|at| at > std::time::Instant::now())
            {
                Some("PrayerStatusCooldown")
            } else {
                None
            };
            if let Some(key) = status {
                blocks.push(FlyoutBlock::Note(loc::t(key)));
            }
            buttons.push((1, loc::t("AiUsageRefresh"), true));
            buttons.push((2, loc::t("Settings"), false));
        } else {
            buttons.push((2, loc::t("PrayerChooseCity"), true));
        }
        blocks.push(FlyoutBlock::ButtonBar(buttons));
        FlyoutSpec {
            atmosphere: self.prayer_period(settings).map(SurfaceAtmosphere::Prayer),
            title: widget_name("prayer"),
            subtitle: Some(settings.prayer_city.clone()),
            width_dips: 320.0,
            blocks,
        }
    }

    /// Maps a clicked calendar grid cell (`day_id_base + cell`, `0..42`) to a date.
    /// The leading blanks come from the culture's first day of week, matching the
    /// flyout grid; a hard-coded Monday offset silently shifted every click in
    /// Sunday-first (en-US) and Saturday-first (Arabic) cultures.
    pub(crate) fn calendar_cell_date(
        year: i32,
        month: u32,
        cell: i32,
        first_day_of_week: u32,
    ) -> (i32, u32, u32) {
        let first_wd = telemetry::weekday_of(year, month, 1);
        let leading = telemetry::calendar_leading_blanks(first_day_of_week, first_wd) as i32;
        let prev_m = if month == 1 { 12 } else { month - 1 };
        let prev_y = if month == 1 { year - 1 } else { year };
        let prev_days = telemetry::days_in_month(prev_y, prev_m) as i32;
        let cur_days = telemetry::days_in_month(year, month) as i32;
        let next_m = if month == 12 { 1 } else { month + 1 };
        let next_y = if month == 12 { year + 1 } else { year };
        let d_idx = cell - leading + 1;
        if d_idx < 1 {
            (prev_y, prev_m, (prev_days + d_idx) as u32)
        } else if d_idx > cur_days {
            (next_y, next_m, (d_idx - cur_days) as u32)
        } else {
            (year, month, d_idx as u32)
        }
    }

    pub(crate) fn compact_tz_badge(tz_name: &str, tz_label: &str) -> String {
        let offset = tz_label.trim();
        if !offset.is_empty() {
            return offset.to_owned();
        }
        let name = tz_name.trim();
        if !name.is_empty() && name.chars().count() <= 10 {
            name.to_owned()
        } else {
            "UTC".to_owned()
        }
    }

    pub(crate) fn friendly_app_session_name(app_name: &str) -> String {
        let trimmed = app_name.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("SystemSounds")
            || trimmed.eq_ignore_ascii_case("System Sounds")
        {
            loc::t("SystemSounds")
        } else {
            trimmed.to_owned()
        }
    }

    /// The clock flyout with the reminder panel of the selected day.
    pub(crate) fn calendar_spec(
        &mut self,
        shown_y: i32,
        shown_m: u32,
        selected: Option<(i32, u32, u32)>,
        panel: &reminders::ReminderPanel,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let book = self.reminders.book();
        let panel_blocks =
            selected.map(|day| panel.blocks(day, book, settings.clock_24_hour, is_dark));
        Self::build_calendar_spec(shown_y, shown_m, selected, book, panel_blocks)
    }

    pub(crate) fn build_calendar_spec(
        shown_y: i32,
        shown_m: u32,
        selected: Option<(i32, u32, u32)>,
        book: &reminders::ReminderBook,
        panel: Option<Vec<FlyoutBlock>>,
    ) -> FlyoutSpec {
        let info = telemetry::local_clock_info();
        let today = (info.year, info.month, info.day);
        let first_day = telemetry::first_day_of_week();
        let marked_cells = (0..42).fold(0u64, |marked, cell| {
            let date = Self::calendar_cell_date(shown_y, shown_m, cell, first_day);
            if book.has_on(date) {
                marked | 1 << cell
            } else {
                marked
            }
        });
        let mut blocks = vec![
            FlyoutBlock::Hero {
                value: info.time_hm,
                caption: Some(info.full_date.clone()),
                centered: false,
                large: false,
                right_meta: Some(Self::compact_tz_badge(&info.tz_name, &info.tz_label)),
            },
            FlyoutBlock::Separator,
            FlyoutBlock::CalendarGrid {
                year: shown_y,
                month: shown_m,
                today,
                selected,
                prev_year_id: 1,
                prev_month_id: 2,
                title_id: 3,
                next_month_id: 4,
                next_year_id: 5,
                day_id_base: 100,
                marked_cells,
            },
            FlyoutBlock::Separator,
        ];
        if let Some(panel) = panel {
            blocks.extend(panel);
            blocks.push(FlyoutBlock::Separator);
        }
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t_fmt("TodayDate", &[&info.full_date]),
            value: String::new(),
        });
        blocks.push(FlyoutBlock::ButtonBar(vec![
            (10, loc::t("GoToToday"), false),
            (11, loc::t("LauncherDateTime"), false),
        ]));
        FlyoutSpec {
            atmosphere: Some(SurfaceAtmosphere::Clock(SkyTime::from_minutes(
                info.hour * 60 + info.minute,
            ))),
            title: String::new(),
            subtitle: None,
            width_dips: 316.0,
            blocks,
        }
    }

    pub(crate) fn build_audio_mixer_spec(&self) -> FlyoutSpec {
        self.build_audio_mixer_spec_with_picker(None)
    }

    pub(crate) fn build_audio_mixer_spec_with_picker(&self, picker: Option<bool>) -> FlyoutSpec {
        let (out_vol, out_muted) = get_audio_state();
        let out_name =
            telemetry::default_audio_device_name(false).unwrap_or_else(|| loc::t("Speakers"));
        let mic = telemetry::get_mic_state();
        let (in_vol, in_muted) = mic.unwrap_or((0, true));
        let in_name =
            telemetry::default_audio_device_name(true).unwrap_or_else(|| loc::t("NoMicDevice"));

        let mut blocks = vec![
            FlyoutBlock::AudioSliderSection {
                label: loc::t("AudioOutput"),
                device_name: out_name.clone(),
                value_text: if out_muted {
                    format_percent(0)
                } else {
                    format_percent(out_vol)
                },
                ratio: out_vol as f32 / 100.0,
                muted: out_muted,
                mute_id: 1,
                device_id: Some(6),
                slider_id: 2,
                icon: None,
                compact: false,
            },
            FlyoutBlock::AudioSliderSection {
                label: loc::t("AudioInput"),
                device_name: in_name.clone(),
                value_text: if mic.is_none() {
                    "-".to_owned()
                } else if in_muted {
                    format_percent(0)
                } else {
                    format_percent(in_vol)
                },
                ratio: if mic.is_some() {
                    in_vol as f32 / 100.0
                } else {
                    0.0
                },
                muted: in_muted || mic.is_none(),
                mute_id: 3,
                device_id: Some(7),
                slider_id: 4,
                icon: None,
                compact: false,
            },
        ];
        if let Some(input) = picker {
            let (devices, base, glyph, active, position) = if input {
                (audio_input_devices(), 300, "\u{E720}", &in_name, 2)
            } else {
                (audio_output_devices(), 200, "\u{E7F5}", &out_name, 1)
            };
            let choices =
                devices
                    .iter()
                    .take(100)
                    .enumerate()
                    .map(|(i, (_, name))| FlyoutBlock::BadgeRow {
                        id: base + i as u32,
                        code: glyph.to_owned(),
                        title: name.clone(),
                        active: name.eq_ignore_ascii_case(active),
                    });
            blocks.splice(position..position, choices);
        }
        // Per-app rows are deduplicated in `diagnostics` and rendered as compact cards with real
        // process icons under a single section header.
        let sessions = media_ext::list_app_sessions();
        if !sessions.is_empty() {
            blocks.push(FlyoutBlock::Separator);
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("AudioApps"),
                value: String::new(),
            });
            for (index, session) in sessions.iter().take(6).enumerate() {
                let icon = session
                    .exe_path
                    .as_deref()
                    .and_then(crate::platform::icon_cache::process_flyout_icon);
                blocks.push(FlyoutBlock::AudioSliderSection {
                    label: String::new(),
                    device_name: Self::friendly_app_session_name(&session.app_name),
                    value_text: if session.muted {
                        loc::t("AudioMuted")
                    } else {
                        format_percent(session.volume)
                    },
                    ratio: session.volume as f32 / 100.0,
                    muted: session.muted,
                    mute_id: 100 + index as u32 * 2,
                    device_id: None,
                    slider_id: 101 + index as u32 * 2,
                    icon,
                    compact: true,
                });
            }
            if sessions.len() > 6 {
                blocks.push(FlyoutBlock::Note(format!("+{}", sessions.len() - 6)));
            }
        }
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("WidgetAudio"),
            subtitle: None,
            width_dips: 314.0,
            blocks,
        }
    }

    pub(crate) fn build_stopwatch_spec(&self) -> FlyoutSpec {
        let mut blocks = vec![
            FlyoutBlock::Hero {
                value: format_mm_ss_cs(self.stopwatch_secs, self.stopwatch_cs),
                caption: Some(loc::t("StopwatchQuickAction")),
                centered: true,
                large: true,
                right_meta: None,
            },
            FlyoutBlock::ButtonBar(vec![(3, loc::t("StopwatchLap"), false)]),
        ];
        if self.stopwatch_laps.is_empty() {
            blocks.push(FlyoutBlock::Note(loc::t("StopwatchNoLaps")));
        } else {
            for (i, &(lap_secs, lap_cs)) in self.stopwatch_laps.iter().rev().take(6).enumerate() {
                let num = self.stopwatch_laps.len() - i;
                blocks.push(FlyoutBlock::StatRow {
                    label: format!("{num:02}"),
                    value: format_mm_ss_cs(lap_secs, lap_cs),
                });
            }
        }
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            (
                1,
                if self.stopwatch_running {
                    loc::t("TimedWidgetPause")
                } else {
                    loc::t("TimedWidgetStart")
                },
                true,
            ),
            (2, loc::t("Reset"), false),
        ]));
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("WidgetStopwatch"),
            subtitle: None,
            width_dips: 300.0,
            blocks,
        }
    }

    pub(crate) fn build_countdown_spec(&self) -> FlyoutSpec {
        let ratio = if self.countdown_total_secs > 0 {
            (self.countdown_remaining_secs as f32 / self.countdown_total_secs as f32)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mins = self.countdown_total_secs / 60;
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("WidgetCountdown"),
            subtitle: None,
            width_dips: 300.0,
            blocks: vec![
                FlyoutBlock::Hero {
                    value: format_mm_secs(self.countdown_remaining_secs),
                    caption: None,
                    centered: true,
                    large: true,
                    right_meta: None,
                },
                FlyoutBlock::ProgressBar {
                    label: String::new(),
                    value_text: String::new(),
                    ratio,
                    tone: BarTone::Accent,
                },
                FlyoutBlock::ButtonBar(vec![
                    (5, loc::t_fmt("CountdownMinutesShort", &["5"]), mins == 5),
                    (10, loc::t_fmt("CountdownMinutesShort", &["10"]), mins == 10),
                ]),
                FlyoutBlock::ButtonBar(vec![
                    (15, loc::t_fmt("CountdownMinutesShort", &["15"]), mins == 15),
                    (30, loc::t_fmt("CountdownMinutesShort", &["30"]), mins == 30),
                ]),
                // `TimedWidgetPanel` custom duration (C2 TextInput, validated 1-1440 minutes).
                FlyoutBlock::TextInput {
                    id: 50,
                    label: loc::t("CountdownCustomMinutes"),
                    value: format!("{mins}"),
                    numeric: true,
                    min: 1.0,
                    max: 1440.0,
                },
                FlyoutBlock::Separator,
                FlyoutBlock::ButtonBar(vec![
                    (
                        1,
                        if self.countdown_running {
                            loc::t("TimedWidgetPause")
                        } else {
                            loc::t("TimedWidgetStart")
                        },
                        true,
                    ),
                    (2, loc::t("Reset"), false),
                ]),
            ],
        }
    }

    /// Unified `SystemStatsWidget` flyout: localized metrics, hysteresis-gated GPU meters,
    /// `Chart`/`Sparkline` series and cached top processes (sampled off the UI thread).
    pub(crate) fn build_stats_spec(&self, settings: &DockSettings, is_dark: bool) -> FlyoutSpec {
        let pal = design::palette(is_dark);
        let top = self
            .stats_top
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let (_, used_gib, total_gib) = telemetry::sample_ram_info();
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as u64)
            .unwrap_or(1);
        let cpu_col = threshold_color(&pal, self.cpu_pct, pal.widget_blue);
        let ram_col = threshold_color(&pal, self.ram_pct, pal.widget_accent);
        let mut blocks = vec![
            FlyoutBlock::Hero {
                value: self.stats_uptime.clone(),
                caption: Some(loc::t("StatsUptime")),
                centered: false,
                large: false,
                right_meta: None,
            },
            FlyoutBlock::StatRow {
                label: loc::t("StatsCpuShort"),
                value: match self.cpu_temp_c {
                    Some(temp) => format!(
                        "{} · {} · {}",
                        format_percent(self.cpu_pct),
                        telemetry::format_temperature(f64::from(temp), weather_unit(settings)),
                        loc::t_fmt("StatsLogicalCores", &[&cores.to_string()])
                    ),
                    None => format!(
                        "{} · {}",
                        format_percent(self.cpu_pct),
                        loc::t_fmt("StatsLogicalCores", &[&cores.to_string()])
                    ),
                },
            },
            FlyoutBlock::StatRow {
                label: loc::t("StatsRamShort"),
                // Used / usable, as Task Manager shows it; the unit follows `format_bytes`.
                value: format!(
                    "{} · {used_gib:.1} / {total_gib:.1} GB",
                    format_percent(self.ram_pct)
                ),
            },
            // C2 `Chart` blocks with named CPU / RAM series (WS-C contract).
            FlyoutBlock::Chart {
                label: loc::t("StatsCpuShort"),
                series: vec![(loc::t("StatsCpuShort"), self.stats.cpu_history.as_vec())],
                accent: cpu_col,
            },
            FlyoutBlock::Chart {
                label: loc::t_fmt(
                    "StatsMemoryChart",
                    &[&format!("{used_gib:.1}"), &format!("{total_gib:.0}")],
                ),
                series: vec![(loc::t("StatsRamShort"), self.stats.ram_history.as_vec())],
                accent: ram_col,
            },
        ];
        let temp_unit = weather_unit(settings);
        if let Some(temp) = self.cpu_temp_c {
            // Right under the CPU chart, as the GPU temperature sits under the GPU's.
            let cpu_chart = blocks
                .iter()
                .position(|block| matches!(block, FlyoutBlock::Chart { .. }))
                .map_or(blocks.len(), |index| index + 1);
            blocks.insert(
                cpu_chart,
                FlyoutBlock::ProgressBar {
                    label: loc::t("CpuTemperature"),
                    value_text: telemetry::format_temperature(f64::from(temp), temp_unit),
                    ratio: (temp as f32 / 100.0).clamp(0.0, 1.0),
                    tone: cpu_temperature_tone(temp),
                },
            );
        }
        if gpu_metrics_visible(self.gpu_samples, self.gpu_misses) {
            let gpu_history = if self.stats.gpu_history.as_vec().is_empty() {
                vec![self.gpu_pct as f32 / 100.0; 45]
            } else {
                self.stats.gpu_history.as_vec()
            };
            blocks.push(FlyoutBlock::Chart {
                label: loc::t("StatsGpuShort"),
                series: vec![(loc::t("StatsGpuShort"), gpu_history)],
                accent: threshold_color(&pal, self.gpu_pct, pal.success),
            });
            if let Some(temp) = self.gpu_temp_c {
                // Hysteresis-gated band: warning turns the bar amber, critical red.
                let tone = match self.gpu_thermal_state {
                    2 => BarTone::Usage,
                    1 => BarTone::Accent,
                    _ => BarTone::Level,
                };
                blocks.push(FlyoutBlock::ProgressBar {
                    label: loc::t("GpuTemperature"),
                    value_text: telemetry::format_temperature(f64::from(temp), temp_unit),
                    ratio: (temp as f32 / 100.0).clamp(0.0, 1.0),
                    tone,
                });
            }
        }
        // Flyout values come from the 1 Hz cache sampled by `tick`, not a second UI-thread
        // probe — chip and flyout now always agree.
        if settings.stats_meters & 16 != 0 && gpu_metrics_visible(self.gpu_samples, self.gpu_misses)
        {
            let value = if let Some(temp) = self.gpu_temp_c {
                format!(
                    "{} · {} · {}",
                    format_percent(self.gpu_pct),
                    telemetry::format_temperature(f64::from(temp), temp_unit),
                    self.gpu_engine_name
                )
            } else {
                format!(
                    "{} · {}",
                    format_percent(self.gpu_pct),
                    self.gpu_engine_name
                )
            };
            blocks.insert(
                3,
                FlyoutBlock::StatRow {
                    label: loc::t("Gpu"),
                    value,
                },
            );
        } else if settings.stats_meters & 32 != 0
            && let Some(temp) = self.gpu_temp_c
        {
            blocks.insert(
                3,
                FlyoutBlock::StatRow {
                    label: loc::t("GpuTemperature"),
                    value: telemetry::format_temperature(f64::from(temp), temp_unit),
                },
            );
        }
        blocks.push(FlyoutBlock::Separator);
        if top.is_empty() {
            // Wait for the background sampler; never do disk/process I/O on the UI thread.
            let sampling = self.stats_top_in_flight.load(Ordering::Relaxed)
                || self
                    .last_stats_top
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(10));
            blocks.push(FlyoutBlock::Note(loc::t(if sampling {
                "StatsSamplingProcesses"
            } else {
                "StatsTopProcessesEmpty"
            })));
        } else {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("StatsTopProcesses"),
                value: String::new(),
            });
            for (name, icon, bytes) in top {
                blocks.push(FlyoutBlock::GlyphStatRow {
                    glyph: 0xE7FC,
                    glyph_color: pal.accent,
                    icon,
                    label: name,
                    detail: None,
                    value: telemetry::format_bytes(bytes),
                });
            }
        }
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::GlyphActionRow {
            id: STATS_SYSTEM_INFO_ID,
            // Chevron up / down.
            glyph: if self.system_info_open {
                0xE70E
            } else {
                0xE70D
            },
            glyph_color: pal.text_secondary,
            title: loc::t("SystemInfo"),
            subtitle: None,
            badge: None,
        });
        if self.system_info_open
            && let Some(info) = &self.system_info
        {
            blocks.extend(info.blocks());
        }
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            (1, loc::t("TaskManager"), false),
            (2, loc::t("ResourceMonitor"), false),
            (3, loc::t("AiUsageRefresh"), false),
        ]));
        blocks.push(FlyoutBlock::Note(loc::t("StatsAvailabilityNote")));
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("WidgetSystemStats"),
            subtitle: None,
            width_dips: 320.0,
            blocks,
        }
    }

    /// Compact Day Progress flyout: current date, elapsed/remaining breakdown, and
    /// Day / Week / Month / Year progress bars.
    pub(crate) fn build_day_progress_spec() -> FlyoutSpec {
        let info = telemetry::local_clock_info();
        let detail = telemetry::day_progress_detail();
        let fmt_hm = |h: u32, m: u32| {
            loc::t_fmt(
                "StatsUptimeHoursFormat",
                &[&h.to_string(), &format!("{m:02}")],
            )
        };
        let elapsed_label = loc::t("WidgetDetailElapsed");
        let remaining_label = loc::t("WidgetDetailRemaining");
        let month_name = telemetry::month_name(info.month);
        let year_label = info.year.to_string();
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("WidgetDayProgress"),
            subtitle: Some(info.full_date.clone()),
            width_dips: 292.0,
            blocks: vec![
                FlyoutBlock::Hero {
                    value: day_progress_percent_text(detail.day_ratio),
                    caption: Some(info.full_date),
                    centered: false,
                    large: false,
                    right_meta: Some(loc::t_fmt(
                        "DayProgressRemaining",
                        &[&detail.remaining_hours.to_string()],
                    )),
                },
                FlyoutBlock::MetricTiles(vec![
                    (
                        elapsed_label,
                        fmt_hm(detail.elapsed_hours, detail.elapsed_mins),
                    ),
                    (
                        remaining_label,
                        fmt_hm(detail.remaining_hours, detail.remaining_mins),
                    ),
                    (
                        month_name.clone(),
                        format!("{}/{}", detail.day_of_month, detail.days_in_month),
                    ),
                    (
                        year_label,
                        format!("{}/{}", detail.day_of_year, detail.days_in_year),
                    ),
                ]),
                FlyoutBlock::Separator,
                FlyoutBlock::ProgressBar {
                    label: loc::t("DayProgressDay"),
                    value_text: day_progress_percent_text(detail.day_ratio),
                    ratio: detail.day_ratio,
                    tone: BarTone::Accent,
                },
                FlyoutBlock::ProgressBar {
                    label: loc::t("DayProgressWeek"),
                    value_text: format!(
                        "{} · {}/7",
                        day_progress_percent_text(detail.week_ratio),
                        detail.week_day_index
                    ),
                    ratio: detail.week_ratio,
                    tone: BarTone::Accent,
                },
                FlyoutBlock::ProgressBar {
                    label: month_name,
                    value_text: format!(
                        "{} · {}/{}",
                        day_progress_percent_text(detail.month_ratio),
                        detail.day_of_month,
                        detail.days_in_month
                    ),
                    ratio: detail.month_ratio,
                    tone: BarTone::Accent,
                },
                FlyoutBlock::ProgressBar {
                    label: loc::t("DayProgressYear"),
                    value_text: format!(
                        "{} · {}/{}",
                        day_progress_percent_text(detail.year_ratio),
                        detail.day_of_year,
                        detail.days_in_year
                    ),
                    ratio: detail.year_ratio,
                    tone: BarTone::Accent,
                },
            ],
        }
    }

    /// Compact Bluetooth Battery flyout: per-device battery bar + icon-kind cycle button
    /// (Auto / Mouse / Headset) persisted in `WirelessBatteryKindOverrides`, plus device
    /// management controls and Windows Bluetooth Settings footer.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build_bluetooth_battery_spec(
        &self,
        cfg: &DockSettings,
        devices: &[BluetoothBatteryDevice],
        selected: Option<&str>,
        rename_value: String,
        feedback: Option<&str>,
        is_dark: bool,
    ) -> FlyoutSpec {
        let pal = design::palette(is_dark);
        let low = setting_i64(cfg, "WirelessBatteryLowThreshold", 20) as u32;
        let interval = wireless_poll_secs(cfg);
        let listen_only = setting_bool(cfg, "WirelessBatteryListenOnly", false);
        let loading = self.bt_battery.lock().is_ok_and(|g| g.loading);
        let kind_overrides = telemetry::parse_bluetooth_kind_overrides(
            setting_value(cfg, "WirelessBatteryKindOverrides").as_ref(),
        );
        let alias_for = |d: &BluetoothBatteryDevice| -> String {
            setting_value(cfg, "WirelessDeviceAliases")
                .and_then(|v| {
                    let map = v.as_object()?.clone();
                    map.iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(&d.id))
                        .or_else(|| map.iter().find(|(key, _)| key.as_str() == d.name))
                        .and_then(|(_, alias)| alias.as_str().map(str::to_owned))
                })
                .unwrap_or_else(|| d.name.clone())
        };

        let mut blocks: Vec<FlyoutBlock> = Vec::new();
        for (i, d) in devices.iter().enumerate() {
            let shown = alias_for(d);
            let stale = !d.is_live()
                || d.sampled_at
                    .is_none_or(|t| t.elapsed().as_secs() > interval * 2);
            let charging = d.charging && !stale;
            let pct_str = format_percent(d.percent);
            let manual_kind = telemetry::lookup_bluetooth_kind_override(d, &kind_overrides);
            let effective_kind = manual_kind.unwrap_or(d.kind);
            let kind_badge = telemetry::bluetooth_kind_override_label(manual_kind);

            let mut detail = if stale {
                loc::t_fmt("WirelessBatteryStale", &[&pct_str])
            } else if charging {
                format!("{} · {}", d.source_label, loc::t("WirelessBatteryCharging"))
            } else {
                d.source_label.clone()
            };
            if let Some(spare) = d.secondary_level {
                let spare_text = loc::t_fmt("WirelessBatterySpareDock", &[&spare.to_string()]);
                detail = format!("{detail} · {spare_text}");
            }

            let is_selected = selected.map_or(i == 0, |id| id == d.id);
            let glyph_color = if is_selected {
                pal.accent
            } else {
                pal.text_secondary
            };

            blocks.push(FlyoutBlock::ProgressBar {
                label: format!("{shown}{}", if charging { " ⚡" } else { "" }),
                value_text: if stale {
                    loc::t_fmt("WirelessBatteryStale", &[&pct_str])
                } else {
                    format!("{pct_str}{}", if charging { " ⚡" } else { "" })
                },
                ratio: (d.percent.min(100) as f32) / 100.0,
                tone: BarTone::Level,
            });
            blocks.push(FlyoutBlock::GlyphActionRow {
                id: 200 + i as u32,
                glyph: effective_kind.fluent_glyph_u16(),
                glyph_color,
                title: shown,
                subtitle: Some(detail),
                badge: Some(kind_badge),
            });
        }
        if blocks.is_empty() {
            blocks.push(FlyoutBlock::Note(loc::t("WirelessBatteryNoDevices")));
        }
        if let Some(note) = feedback {
            blocks.push(FlyoutBlock::Note(note.to_owned()));
        } else if loading {
            blocks.push(FlyoutBlock::Note(loc::t("WirelessBatteryRefresh")));
        }
        blocks.push(FlyoutBlock::Separator);
        // C2 TextInput — device rename (1-64 chars).
        blocks.push(FlyoutBlock::TextInput {
            id: 50,
            label: loc::t("WirelessBatteryRename"),
            value: rename_value,
            numeric: false,
            min: 0.0,
            max: 0.0,
        });
        blocks.push(FlyoutBlock::ToggleGrid(vec![(
            7,
            loc::t("WirelessBatteryListenOnlyLabel"),
            loc::t(if listen_only {
                "WirelessBatteryListenOnlyOn"
            } else {
                "WirelessBatteryListenOnlyOff"
            }),
            listen_only,
        )]));
        blocks.push(FlyoutBlock::ButtonBar(vec![
            (1, loc::t("WirelessBatteryRefresh"), false),
            (2, loc::t("WirelessBatteryHideDevice"), false),
            (3, loc::t("WirelessBatteryRestoreIgnored"), false),
        ]));
        blocks.push(FlyoutBlock::ButtonBar(vec![
            (
                4,
                format!("{} ({interval}s)", loc::t("WirelessBatteryIntervalButton")),
                false,
            ),
            (
                5,
                format!(
                    "{} ({})",
                    loc::t("WirelessBatteryThresholdButton"),
                    format_percent(low)
                ),
                false,
            ),
        ]));
        blocks.push(FlyoutBlock::ButtonBar(vec![
            (6, loc::t("WirelessBatteryCopyDiagnostics"), false),
            (8, loc::t("QuickBluetoothSettings"), true),
        ]));
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("BluetoothBattery"),
            subtitle: Some(loc::t_fmt(
                "WirelessBatterySubtitle",
                &[&interval.to_string(), &low.to_string()],
            )),
            width_dips: 312.0,
            blocks,
        }
    }

    /// WS-1: `open_widget_flyout`'s return value means "persist settings and reload
    /// them live". Only a real `LiveEvent::Click` / `TextCommit` that actually
    /// changed a setting may return `true`; opening a flyout on hover must never
    /// do so (on the dock UI thread that chain blocks the WH_MOUSE_LL hook owner).
    pub(crate) fn flyout_settings_changed(id: &str, live_change: bool) -> bool {
        live_change
            && matches!(
                id,
                "quicksettings" | "bluetoothbattery" | "media" | "netspeed"
            )
    }
}

/// NetSpeed flyout click id of the Windows network settings button; the speed
/// test owns 1, 2, 4 and 6.
pub(crate) const NETWORK_SETTINGS_ID: u32 = 5;
/// NetSpeed flyout click ids of the per-application section.
pub(crate) const NET_APPS_NOW_ID: u32 = 20;
pub(crate) const NET_APPS_LAST_HOUR_ID: u32 = 21;
pub(crate) const NET_APPS_ENABLE_ID: u32 = 22;
/// Applications listed in the NetSpeed flyout.
const NET_APPS_LIMIT: usize = 5;

impl WidgetRuntime {
    /// The NetSpeed flyout: live throughput and session totals, the
    /// per-application list when its setting is on, then the speed test.
    pub(crate) fn netspeed_flyout(
        &self,
        settings: &DockSettings,
        is_dark: bool,
        panel: speedtest::SpeedTestPanel,
        server_choices: &[speedtest::RankedServer],
    ) -> FlyoutSpec {
        let net = &self.net;
        let mut blocks = vec![FlyoutBlock::MetricTiles(vec![
            (loc::t("NetworkDownload"), network_speed_text(net.rx_bps)),
            (loc::t("NetworkUpload"), network_speed_text(net.tx_bps)),
            (
                loc::t("NetworkSessionReceived"),
                network_total_text(net.session_rx, net.rx_bps.is_some()),
            ),
            (
                loc::t("NetworkSessionSent"),
                network_total_text(net.session_tx, net.tx_bps.is_some()),
            ),
        ])];
        if let Some(since) = self.net_session_since {
            blocks.push(FlyoutBlock::Note(loc::t_fmt(
                "NetworkSessionSince",
                &[&time_of_day_text(since, settings.clock_24_hour)],
            )));
        }
        blocks.push(FlyoutBlock::Separator);
        if setting_bool(settings, NET_SPEED_PER_APP_SETTING, false) {
            blocks.append(&mut self.net_apps_blocks(is_dark));
            blocks.push(FlyoutBlock::Separator);
        }
        let server = SpeedTestServer::from_setting(
            setting_value(settings, NET_SPEED_TEST_SERVER_SETTING).as_ref(),
        );
        blocks.append(&mut speedtest::speedtest_blocks(
            self.speedtest.state(),
            self.speedtest.result(),
            &speedtest::SpeedTestView {
                panel,
                server: &server,
                choices: server_choices,
                servers: &self.speedtest_servers,
                is_dark,
            },
        ));
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![(
            NETWORK_SETTINGS_ID,
            loc::t("NetworkSettings"),
            false,
        )]));
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("NetworkUsageTitle"),
            subtitle: (!net.adapter_name.is_empty())
                .then(|| loc::t_fmt("NetworkAdapterLabel", &[&net.adapter_name])),
            width_dips: 340.0,
            blocks,
        }
    }

    /// Per-application section of the NetSpeed flyout (shown while its widget
    /// setting is on): the busiest apps while the network monitor runs,
    /// otherwise what it is doing or a way to retry the setup.
    pub(crate) fn net_apps_blocks(&self, is_dark: bool) -> Vec<FlyoutBlock> {
        let pal = design::palette(is_dark);
        let monitor = &self.net_monitor;
        let status = monitor.status();
        let rows = monitor.rows(NET_APPS_LIMIT);
        let (status_label, status_color) = match status {
            NetMonitorStatus::Running => (
                loc::t_fmt("NetworkAppsActive", &[&rows.len().to_string()]),
                pal.success,
            ),
            NetMonitorStatus::Idle
            | NetMonitorStatus::Checking
            | NetMonitorStatus::Starting
            | NetMonitorStatus::Configuring(_) => {
                (loc::t("NetworkAppsStarting"), pal.text_secondary)
            }
            NetMonitorStatus::NotInstalled => (loc::t("WidgetDetailOff"), pal.text_secondary),
            NetMonitorStatus::NeedsUpdate => (loc::t("NetworkAppsNeedsUpdate"), pal.warning),
            NetMonitorStatus::Failed => (loc::t("NetworkAppsFailed"), pal.danger),
        };
        let mut blocks = vec![FlyoutBlock::StatusHeader {
            title: loc::t("NetworkAppsTitle"),
            status_label,
            status_color,
            action_id: None,
            action_label: None,
        }];
        match status {
            NetMonitorStatus::Running => {
                let window = monitor.window();
                blocks.push(FlyoutBlock::ButtonBar(vec![
                    (
                        NET_APPS_NOW_ID,
                        loc::t("NetworkAppsNow"),
                        window == TrafficWindow::Now,
                    ),
                    (
                        NET_APPS_LAST_HOUR_ID,
                        loc::t("NetworkAppsLastHour"),
                        window == TrafficWindow::LastHour,
                    ),
                ]));
                // The list always takes NET_APPS_LIMIT rows, so apps coming and
                // going every second do not move the speed test below it.
                let blank_rows = NET_APPS_LIMIT - rows.len().max(1);
                if rows.is_empty() {
                    blocks.push(FlyoutBlock::GlyphStatRow {
                        glyph: 0xE7FC,
                        glyph_color: pal.text_secondary,
                        icon: None,
                        label: loc::t(match window {
                            TrafficWindow::Now => "NetworkAppsIdleNow",
                            TrafficWindow::LastHour => "NetworkAppsIdleHour",
                        }),
                        detail: None,
                        value: String::new(),
                    });
                }
                for row in rows {
                    let (received, sent) = match window {
                        TrafficWindow::Now => (
                            telemetry::format_speed(row.received.round() as u64),
                            telemetry::format_speed(row.sent.round() as u64),
                        ),
                        TrafficWindow::LastHour => (
                            telemetry::format_bytes(row.received.round() as u64),
                            telemetry::format_bytes(row.sent.round() as u64),
                        ),
                    };
                    blocks.push(FlyoutBlock::GlyphStatRow {
                        glyph: 0xE7FC,
                        glyph_color: pal.accent,
                        icon: row
                            .exe_path
                            .as_deref()
                            .and_then(crate::platform::icon_cache::process_flyout_icon),
                        label: row.name,
                        detail: None,
                        value: loc::t_fmt("NetworkAppTraffic", &[&received, &sent]),
                    });
                }
                if blank_rows > 0 {
                    blocks.push(FlyoutBlock::BlankRows(blank_rows));
                }
            }
            NetMonitorStatus::NotInstalled | NetMonitorStatus::Failed => {
                blocks.push(FlyoutBlock::GlyphActionRow {
                    id: NET_APPS_ENABLE_ID,
                    glyph: 0xE774,
                    glyph_color: pal.accent,
                    title: loc::t("NetworkAppsEnable"),
                    subtitle: Some(loc::t("NetworkAppsAdminOnce")),
                    badge: None,
                });
            }
            NetMonitorStatus::NeedsUpdate => {
                blocks.push(FlyoutBlock::GlyphActionRow {
                    id: NET_APPS_ENABLE_ID,
                    glyph: 0xE777,
                    glyph_color: pal.warning,
                    title: loc::t("NetworkAppsUpdate"),
                    subtitle: Some(loc::t("NetworkAppsAdminOnce")),
                    badge: None,
                });
            }
            _ => {}
        }
        blocks
    }
}

/// CPU temperature at which its bar turns amber, then red. Desktop processors
/// run up to about 95 °C by design, so the warning starts well below that.
const CPU_TEMPERATURE_WARNING_C: u32 = 80;
const CPU_TEMPERATURE_CRITICAL_C: u32 = 90;

fn cpu_temperature_tone(celsius: u32) -> BarTone {
    if celsius >= CPU_TEMPERATURE_CRITICAL_C {
        BarTone::Usage
    } else if celsius >= CPU_TEMPERATURE_WARNING_C {
        BarTone::Accent
    } else {
        BarTone::Level
    }
}

#[cfg(test)]
mod cpu_temperature_tests {
    use super::*;

    #[test]
    fn the_cpu_temperature_bar_warns_at_80_and_alarms_at_90() {
        assert_eq!(cpu_temperature_tone(45), BarTone::Level);
        assert_eq!(cpu_temperature_tone(79), BarTone::Level);
        assert_eq!(cpu_temperature_tone(80), BarTone::Accent);
        assert_eq!(cpu_temperature_tone(89), BarTone::Accent);
        assert_eq!(cpu_temperature_tone(90), BarTone::Usage);
    }
}
