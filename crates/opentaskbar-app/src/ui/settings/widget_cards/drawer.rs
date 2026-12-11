// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or, clippy::redundant_closure_for_method_calls)]
use crate::ui::components::DisabledReasons;
use crate::ui::components::setting_row;
use crate::ui::settings::*;

impl SettingsView {
    /// Media sources the widget can ignore: every player Windows lists now plus the ones
    /// already hidden, each with a switch that hides it from the chip and the flyout.
    fn media_source_rows(&self, t: &UiTheme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hidden = self.settings.media_excluded_sources();
        let mut sources = hidden.clone();
        for id in widgets::telemetry::list_media_source_ids() {
            if !sources.iter().any(|known| known.eq_ignore_ascii_case(&id)) {
                sources.push(id);
            }
        }
        let mut rows = Vec::with_capacity(sources.len() + 1);
        rows.push(
            setting_row_desc(
                t,
                Some("\u{ED1A}"),
                loc::t("MediaHiddenSources"),
                loc::t(if sources.is_empty() {
                    "MediaHiddenSourcesEmpty"
                } else {
                    "MediaHiddenSourcesDescription"
                }),
                div(),
            )
            .into_any_element(),
        );
        for (index, id) in sources.into_iter().enumerate() {
            let is_hidden = hidden.iter().any(|known| known.eq_ignore_ascii_case(&id));
            let name = widgets::media_ext::friendly_source_app_name(&id);
            rows.push(
                setting_row_desc(
                    t,
                    None,
                    name,
                    id.clone(),
                    ios_switch(
                        SharedString::from(format!("sw-media-hidden-source-{index}")),
                        t,
                        is_hidden,
                        cx.listener(move |this, _, _, cx| {
                            let now_hidden = this
                                .settings
                                .media_excluded_sources()
                                .iter()
                                .any(|known| known.eq_ignore_ascii_case(&id));
                            this.settings.set_media_source_excluded(&id, !now_hidden);
                            this.auto_save(cx);
                        }),
                    ),
                )
                .into_any_element(),
            );
        }
        rows
    }

    /// Widget placement control used by the central Widgets page.
    pub(crate) fn render_widget_placement_dropdown(
        &self,
        id: String,
        wid: &'static str,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current_placement = self
            .settings
            .dynamic_island_placements
            .iter()
            .find(|(k, _)| dynamic_island::same_widget_id(k, wid))
            .map(|(_, v)| v.clone());
        let mut choices =
            widget_placement_choices(&self.display_monitors, &self.display_friendly_names);
        preserve_unavailable_widget_placement(&mut choices, current_placement.as_deref());
        let place_opts: Vec<DropdownOption> = choices
            .into_iter()
            .map(|(target, label)| {
                let selected = match (&current_placement, &target) {
                    (None, None) => true,
                    (Some(cur), Some(tgt)) => widget_placement_matches(cur, tgt),
                    _ => false,
                };
                let entity = cx.entity().downgrade();
                DropdownOption {
                    label: SharedString::from(label),
                    flag_path: None,
                    glyph: None,
                    selected,
                    on_select: std::rc::Rc::new(move |_win, app| {
                        let _ = entity.update(app, |this, cx| {
                            this.open_dropdown = None;
                            if !apply_widget_island_placement(
                                &mut this.settings,
                                wid,
                                target.as_deref(),
                            ) {
                                cx.notify();
                                return;
                            }
                            this.auto_save(cx);
                        });
                    }),
                }
            })
            .collect();
        self.make_dropdown(id, t, place_opts, cx).into_any_element()
    }

    /// Per-widget density control used by the central Widgets page when the density scope is
    /// per-widget. `Auto` follows the current global density.
    pub(crate) fn render_widget_density_dropdown(
        &self,
        wid: &'static str,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let canonical = settings::canonical_widget_setting_id(wid);
        let current = read_density_override(&self.settings, &canonical);
        let canonical_for_write = canonical;
        self.enum_dropdown(
            format!("widget-density-{wid}"),
            t,
            vec![
                (loc::t("WidgetDensityFollowGlobal"), WidgetDensityMode::Auto),
                (loc::t("WidgetDensityCompact"), WidgetDensityMode::Compact),
                (loc::t("WidgetDensityFull"), WidgetDensityMode::Full),
            ],
            current,
            move |this, value, cx| {
                write_density_override(&mut this.settings, &canonical_for_write, value);
                this.auto_save(cx);
            },
            cx,
        )
        .into_any_element()
    }

    pub(crate) fn render_widget_shared_drawer_rows(
        &self,
        wid: &'static str,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        if !self.settings.widget_density_per_widget() {
            return rows;
        }
        let canonical_id = settings::canonical_widget_setting_id(wid);
        let current_density = read_density_override(&self.settings, &canonical_id);
        let canonical_for_write = canonical_id.clone();
        let density_control = self.enum_dropdown(
            format!("w-density-{wid}"),
            t,
            vec![
                (loc::t("WidgetDensityAuto"), WidgetDensityMode::Auto),
                (loc::t("WidgetDensityCompact"), WidgetDensityMode::Compact),
                (loc::t("WidgetDensityFull"), WidgetDensityMode::Full),
            ],
            current_density,
            move |this, value, cx| {
                write_density_override(&mut this.settings, &canonical_for_write, value);
                this.auto_save(cx);
            },
            cx,
        );
        let density_target = match wid {
            "clock" => Some("WidgetDensityOverrideClock"),
            "weather" => Some("WidgetDensityOverrideWeather"),
            "stats" => Some("WidgetDensityOverrideStats"),
            _ => None,
        };
        rows.push(if let Some(target_id) = density_target {
            self.target_row(
                target_id,
                t,
                Some("\u{E80A}"),
                loc::t("WidgetDensity"),
                density_control,
            )
        } else {
            setting_row_desc(
                t,
                Some("\u{E80A}"),
                loc::t("WidgetDensity"),
                loc::t("SettingDescWidgetDensity"),
                density_control,
            )
            .into_any_element()
        });

        rows
    }

    pub(crate) fn render_widget_inline_settings(
        &self,
        wid: &'static str,
        t: &UiTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = match wid {
            "aiusage_claude" | "aiusage_codex" | "aiusage_opencode" | "aiusage_copilot"
            | "aiusage_deepseek" | "aiusage_kimi" | "aiusage_ollama" | "aiusage_openrouter"
            | "aiusage_cursor" => self.render_ai_provider_drawer(wid, t, window, cx),
            id if let Some(widget) = widgets::telemetry::DeveloperWidget::from_id(id) => {
                self.render_developer_drawer(widget, t, window, cx)
            }
            "dev_plausible" | "dev_datafast" | "dev_dub" => {
                self.render_analytics_provider_drawer(wid, t, window, cx)
            }
            "social_youtube" => self.render_social_widget_drawer(wid, t, window, cx),
            "yt_studio" => self.render_yt_studio_drawer(t, window, cx),
            id if let Some(widget) = widgets::telemetry::FinanceWidget::from_id(id) => {
                self.render_finance_drawer(widget, t, window, cx)
            }
            "calendar" => self.render_calendar_drawer(t, window, cx),
            "prayer" => self.render_prayer_picker(t, cx),
            "email" => self.render_email_drawer(t, window, cx),
            "worldclock" => self.render_worldclock_watchlist(t, cx),
            "markets" => {
                let current =
                    widgets::telemetry::MarketSymbol::parse(&self.settings.markets_primary_symbol);
                let choices: Vec<(String, widgets::telemetry::MarketSymbol)> =
                    widgets::telemetry::MarketSymbol::ALL
                        .into_iter()
                        .map(|sym| (sym.display_name(), sym))
                        .collect();
                vec![
                    self.target_row(
                        "MarketsPrimarySymbol",
                        t,
                        Some("\u{EB05}"),
                        loc::t("MarketsPrimarySymbol"),
                        self.enum_dropdown(
                            "markets-primary-symbol",
                            t,
                            choices,
                            current,
                            |this, sym, cx| {
                                sym.code()
                                    .clone_into(&mut this.settings.markets_primary_symbol);
                                this.auto_save(cx);
                            },
                            cx,
                        ),
                    ),
                    div()
                        .px(px(12.0))
                        .py(px(6.0))
                        .text_size(px(fonts::scaled_size(11.0)))
                        .text_color(rgba(t.text_secondary))
                        .child(loc::t("MarketsRefreshNote"))
                        .into_any_element(),
                ]
            }
            "privacy" => vec![self.target_row(
                "PrivacyGuardCompactMode",
                t,
                Some("\u{E720}"),
                loc::t("PrivacyGuardCompactMode"),
                self.widget_bool_switch("sw-privacy-compact", t, "PrivacyCompactMode", cx),
            )],
            "clock" => vec![
                self.target_row(
                    "ClockFormat24Hour",
                    t,
                    Some("\u{E823}"),
                    loc::t("ClockFormat24Hour"),
                    self.bool_switch(
                        "sw-24h",
                        t,
                        self.settings.clock_24_hour,
                        |s| &mut s.clock_24_hour,
                        cx,
                    ),
                ),
                self.target_row(
                    "ClockShowSeconds",
                    t,
                    Some("\u{E916}"),
                    loc::t("ClockShowSeconds"),
                    self.bool_switch(
                        "sw-seconds",
                        t,
                        self.settings.clock_show_seconds,
                        |s| &mut s.clock_show_seconds,
                        cx,
                    ),
                ),
                self.target_row(
                    "ClockReligiousDays",
                    t,
                    Some("\u{E708}"),
                    loc::t("ClockReligiousDays"),
                    self.bool_switch(
                        "sw-religious-days",
                        t,
                        self.settings.clock_religious_days,
                        |s| &mut s.clock_religious_days,
                        cx,
                    ),
                ),
                self.target_row(
                    "ClockNationalDays",
                    t,
                    Some("\u{E7C1}"),
                    loc::t("ClockNationalDays"),
                    self.bool_switch(
                        "sw-national-days",
                        t,
                        self.settings.clock_national_days,
                        |s| &mut s.clock_national_days,
                        cx,
                    ),
                ),
                self.target_row(
                    "ClockWorldDays",
                    t,
                    Some("\u{E735}"),
                    loc::t("ClockWorldDays"),
                    self.bool_switch(
                        "sw-world-days",
                        t,
                        self.settings.clock_world_days,
                        |s| &mut s.clock_world_days,
                        cx,
                    ),
                ),
                self.target_row(
                    "DateStyleDayShort",
                    t,
                    Some("\u{E787}"),
                    loc::t("ClockDateStyleLabel"),
                    self.enum_dropdown(
                        "clock-date-style",
                        t,
                        vec![
                            (loc::t("DateStyleDayShort"), ClockDateStyle::DayAndShortDate),
                            (loc::t("DateStyleShort"), ClockDateStyle::ShortDateOnly),
                            (
                                loc::t("DateStyleMonthDayWeekday"),
                                ClockDateStyle::MonthDayWeekday,
                            ),
                            (loc::t("DateStyleNumeric"), ClockDateStyle::NumericDate),
                            (loc::t("DateStyleHidden"), ClockDateStyle::Hidden),
                        ],
                        self.settings.date_style,
                        |this, style, cx| {
                            this.settings.date_style = style;
                            this.auto_save(cx);
                        },
                        cx,
                    ),
                ),
                self.target_row(
                    "ClockDateLayout",
                    t,
                    Some("\u{E8A1}"),
                    loc::t("ClockDateLayout"),
                    self.enum_dropdown(
                        "clock-date-layout",
                        t,
                        vec![
                            (loc::t("ClockDateLayoutBeside"), ClockDateLayout::Beside),
                            (
                                loc::t("ClockDateLayoutDateFirst"),
                                ClockDateLayout::DateFirst,
                            ),
                            (loc::t("ClockDateLayoutBelow"), ClockDateLayout::Below),
                        ],
                        self.settings.clock_date_layout,
                        |this, layout, cx| {
                            this.settings.clock_date_layout = layout;
                            this.auto_save(cx);
                        },
                        cx,
                    ),
                ),
                self.target_row(
                    "ClockDateFormat",
                    t,
                    Some("\u{E8BF}"),
                    loc::t("ClockDateFormat"),
                    self.enum_dropdown(
                        "clock-date-format",
                        t,
                        vec![
                            (loc::t("DateFormatSystem"), ClockDateFormat::System),
                            (loc::t("DateFormatDdMmYyyy"), ClockDateFormat::DdMmYyyy),
                            (loc::t("DateFormatYyyyMmDd"), ClockDateFormat::YyyyMmDd),
                        ],
                        self.settings.date_format,
                        |this, fmt, cx| {
                            this.settings.date_format = fmt;
                            this.auto_save(cx);
                        },
                        cx,
                    ),
                ),
            ],
            "weather" => {
                let mut weather_rows = self.render_weather_picker(t, cx);
                weather_rows.push(self.target_row(
                    "WeatherCompactMode",
                    t,
                    Some("\u{E753}"),
                    loc::t("WeatherCompactMode"),
                    self.widget_bool_switch("sw-weather-compact", t, "WeatherCompactMode", cx),
                ));
                weather_rows
            }
            "stats" => widgets::stats_meter_order(&self.settings)
                .into_iter()
                .map(|meter| self.stats_meter_row(meter, t, cx))
                .collect(),
            "bluetoothbattery" => {
                let extra_ignored = self
                    .settings
                    .extra
                    .get("IgnoredWirelessDevices")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                let ignored_count = self
                    .settings
                    .ignored_wireless_devices
                    .len()
                    .max(extra_ignored);
                vec![
                    self.target_row(
                        "WirelessBatteryLowThreshold",
                        t,
                        Some("\u{E850}"),
                        loc::t("WirelessBatteryAlertLabel"),
                        self.enum_dropdown(
                            "bt-low-threshold",
                            t,
                            vec![
                                (loc::t("WirelessBatteryAlertOff"), 0),
                                ("10%".to_owned(), 10),
                                ("20%".to_owned(), 20),
                                ("30%".to_owned(), 30),
                            ],
                            self.settings.wireless_battery_low_threshold,
                            |this, threshold, cx| {
                                this.settings.wireless_battery_low_threshold = threshold;
                                this.auto_save(cx);
                            },
                            cx,
                        ),
                    ),
                    self.target_row(
                        "WirelessBatteryPollSeconds",
                        t,
                        Some("\u{E916}"),
                        loc::t_fmt(
                            "WirelessBatteryPollInterval",
                            &[&self.settings.wireless_battery_poll_seconds.to_string()],
                        ),
                        self.enum_dropdown(
                            "bt-poll-interval",
                            t,
                            [15, 30, 60, 120, 300]
                                .into_iter()
                                .map(|secs| {
                                    (loc::t_fmt("SecondsValue", &[&secs.to_string()]), secs)
                                })
                                .collect(),
                            self.settings.wireless_battery_poll_seconds,
                            |this, secs, cx| {
                                this.settings.wireless_battery_poll_seconds = secs;
                                this.auto_save(cx);
                            },
                            cx,
                        ),
                    ),
                    self.target_row(
                        "WirelessBatteryListenOnly",
                        t,
                        Some("\u{E702}"),
                        loc::t_fmt(
                            "WirelessBatteryListenOnly",
                            &[&loc::t(if self.settings.wireless_battery_listen_only {
                                "WirelessBatteryListenOnlyOn"
                            } else {
                                "WirelessBatteryListenOnlyOff"
                            })],
                        ),
                        self.bool_switch(
                            "sw-bt-listen-only",
                            t,
                            self.settings.wireless_battery_listen_only,
                            |s| &mut s.wireless_battery_listen_only,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "RestoreIgnoredDevices",
                        t,
                        Some("\u{E777}"),
                        loc::t("RestoreIgnoredDevices"),
                        button_with_state(
                            "btn-bt-restore-ignored",
                            t,
                            if ignored_count > 0 {
                                loc::t_fmt(
                                    "RestoreIgnoredCount",
                                    &[&loc::t("Restore"), &ignored_count.to_string()],
                                )
                            } else {
                                loc::t("Restore")
                            },
                            ButtonVariant::Secondary,
                            ignored_count > 0,
                            cx.listener(|this, _, _, cx| {
                                this.settings.ignored_wireless_devices.clear();
                                this.settings.extra.remove("IgnoredWirelessDevices");
                                this.auto_save(cx);
                            }),
                        ),
                    ),
                    self.target_row(
                        "WirelessMultiBrandEnabled",
                        t,
                        Some("\u{E702}"),
                        loc::t("WirelessMultiBrandEnabled"),
                        ios_switch(
                            "sw-bt-multi-brand",
                            t,
                            self.settings.wireless_multi_brand_enabled(),
                            cx.listener(|this, _, _, cx| {
                                let next = !this.settings.wireless_multi_brand_enabled();
                                this.settings.set_wireless_multi_brand_enabled(next);
                                this.auto_save(cx);
                            }),
                        ),
                    ),
                ]
            }
            "netspeed" => vec![
                self.target_row(
                    "NetSpeedCompactMode",
                    t,
                    Some("\u{E8A9}"),
                    loc::t("NetSpeedCompactMode"),
                    self.widget_bool_switch("sw-netspeed-compact", t, "NetSpeedCompactMode", cx),
                ),
                self.target_row(
                    "NetSpeedPerAppUsage",
                    t,
                    Some("\u{E7FC}"),
                    loc::t("NetSpeedPerAppUsage"),
                    self.widget_bool_switch("sw-netspeed-per-app", t, "NetSpeedPerAppUsage", cx),
                ),
            ],
            "storage" => vec![self.target_row(
                "StorageCompactMode",
                t,
                Some("\u{EDA2}"),
                loc::t("StorageCompactMode"),
                self.widget_bool_switch("sw-storage-compact", t, "StorageCompactMode", cx),
            )],
            "uptime" => self.render_uptime_drawer(t, window, cx),
            "media" => {
                let adaptive_on = self.settings.media_adaptive_background_enabled();
                let animated_on = self.settings.media_animated_gradient_enabled();
                let speed = self.settings.media_animation_speed();
                let intensity = self.settings.media_color_intensity();
                let pause_idle = self.settings.media_pause_animation_when_idle();
                let speed_label = if (speed - speed.round()).abs() < 1e-4 {
                    format!("{speed:.0}x")
                } else if ((speed * 10.0) - (speed * 10.0).round()).abs() < 1e-4 {
                    format!("{speed:.1}x")
                } else {
                    format!("{speed:.2}x")
                };
                let speed_ratio = ((speed - DockSettings::MEDIA_ANIMATION_SPEED_MIN)
                    / (DockSettings::MEDIA_ANIMATION_SPEED_MAX
                        - DockSettings::MEDIA_ANIMATION_SPEED_MIN))
                    as f32;
                let intensity_ratio = intensity as f32 / 100.0;
                let source_rows = self.media_source_rows(t, cx);

                let mut rows = vec![
                    self.target_row(
                        "ShowMedia",
                        t,
                        Some("\u{E8D6}"),
                        loc::t("WidgetShowInDockMedia"),
                        ios_switch(
                            "sw-show-media",
                            t,
                            self.settings.show_media,
                            cx.listener(|this, _, _, cx| {
                                let next = !this.settings.show_media;
                                this.settings.show_media = next;
                                if next && this.settings.focus_mode {
                                    this.settings.focus_mode = false;
                                }
                                this.settings.set_widget_enabled("media", next);
                                this.auto_save(cx);
                            }),
                        ),
                    ),
                    self.target_row_desc(
                        "MediaAdaptiveBackground",
                        t,
                        Some("\u{E790}"),
                        loc::t("MediaAdaptiveBackground"),
                        loc::t("MediaAdaptiveBackgroundDescription"),
                        ios_switch(
                            "sw-media-adaptive-bg",
                            t,
                            adaptive_on,
                            cx.listener(|this, _, _, cx| {
                                let next = !this.settings.media_adaptive_background_enabled();
                                this.settings.set_media_adaptive_background_enabled(next);
                                this.auto_save(cx);
                            }),
                        ),
                    ),
                    disabled_hint(
                        SharedString::from("hint-drawer-0"),
                        t,
                        !adaptive_on,
                        loc::t_fmt(
                            "DisabledReasonEnableAbove",
                            &[&loc::t("MediaAdaptiveBackground")],
                        ),
                        self.target_row_desc(
                            "MediaAnimatedGradient",
                            t,
                            Some("\u{E945}"),
                            loc::t("MediaAnimatedGradient"),
                            loc::t("MediaAnimatedGradientDescription"),
                            ios_switch(
                                "sw-media-animated-gradient",
                                t,
                                animated_on,
                                cx.listener(|this, _, _, cx| {
                                    if !this.settings.media_adaptive_background_enabled() {
                                        return;
                                    }
                                    let next = !this.settings.media_animated_gradient_enabled();
                                    this.settings.set_media_animated_gradient_enabled(next);
                                    this.auto_save(cx);
                                }),
                            ),
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    disabled_hint(
                        SharedString::from("hint-drawer-1"),
                        t,
                        !adaptive_on || !animated_on,
                        DisabledReasons::from_iter(
                            [
                                (!adaptive_on).then(|| {
                                    loc::t_fmt(
                                        "DisabledReasonEnableAbove",
                                        &[&loc::t("MediaAdaptiveBackground")],
                                    )
                                }),
                                (!animated_on).then(|| {
                                    loc::t_fmt(
                                        "DisabledReasonEnableAbove",
                                        &[&loc::t("MediaAnimatedGradient")],
                                    )
                                }),
                            ]
                            .into_iter()
                            .flatten(),
                        ),
                        self.target_row_desc(
                            "MediaAnimationSpeed",
                            t,
                            Some("\u{EC4A}"),
                            loc::t("MediaAnimationSpeed"),
                            loc::t("MediaAnimationSpeedDescription"),
                            self.setting_slider(
                                "sl-media-anim-speed",
                                t,
                                speed_ratio,
                                12,
                                speed_label,
                                |this, i, _, cx| {
                                    if !this.settings.media_adaptive_background_enabled()
                                        || !this.settings.media_animated_gradient_enabled()
                                    {
                                        return;
                                    }
                                    let next = DockSettings::MEDIA_ANIMATION_SPEED_MIN
                                        + (i as f64) * DockSettings::MEDIA_ANIMATION_SPEED_STEP;
                                    if (this.settings.media_animation_speed() - next).abs() > 1e-4 {
                                        this.settings.set_media_animation_speed(next);
                                        this.auto_save(cx);
                                    }
                                },
                                cx,
                            ),
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    disabled_hint(
                        SharedString::from("hint-drawer-2"),
                        t,
                        !adaptive_on,
                        loc::t_fmt(
                            "DisabledReasonEnableAbove",
                            &[&loc::t("MediaAdaptiveBackground")],
                        ),
                        self.target_row_desc(
                            "MediaColorIntensity",
                            t,
                            Some("\u{E7B3}"),
                            loc::t("MediaColorIntensity"),
                            loc::t("MediaColorIntensityDescription"),
                            self.setting_slider(
                                "sl-media-color-intensity",
                                t,
                                intensity_ratio,
                                21,
                                loc::t_fmt("OpacityPercent", &[&intensity.to_string()]),
                                |this, i, _, cx| {
                                    if !this.settings.media_adaptive_background_enabled() {
                                        return;
                                    }
                                    let next =
                                        (i as u32) * DockSettings::MEDIA_COLOR_INTENSITY_STEP;
                                    if this.settings.media_color_intensity() != next {
                                        this.settings.set_media_color_intensity(next);
                                        this.auto_save(cx);
                                    }
                                },
                                cx,
                            ),
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    disabled_hint(
                        SharedString::from("hint-drawer-3"),
                        t,
                        !adaptive_on || !animated_on,
                        DisabledReasons::from_iter(
                            [
                                (!adaptive_on).then(|| {
                                    loc::t_fmt(
                                        "DisabledReasonEnableAbove",
                                        &[&loc::t("MediaAdaptiveBackground")],
                                    )
                                }),
                                (!animated_on).then(|| {
                                    loc::t_fmt(
                                        "DisabledReasonEnableAbove",
                                        &[&loc::t("MediaAnimatedGradient")],
                                    )
                                }),
                            ]
                            .into_iter()
                            .flatten(),
                        ),
                        self.target_row_desc(
                            "MediaPauseWhenIdle",
                            t,
                            Some("\u{E769}"),
                            loc::t("MediaPauseWhenIdle"),
                            loc::t("MediaPauseWhenIdleDescription"),
                            ios_switch(
                                "sw-media-pause-idle",
                                t,
                                pause_idle,
                                cx.listener(|this, _, _, cx| {
                                    if !this.settings.media_adaptive_background_enabled()
                                        || !this.settings.media_animated_gradient_enabled()
                                    {
                                        return;
                                    }
                                    let next = !this.settings.media_pause_animation_when_idle();
                                    this.settings.set_media_pause_animation_when_idle(next);
                                    this.auto_save(cx);
                                }),
                            ),
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    self.target_row(
                        "MediaWaveformEnabled",
                        t,
                        Some("\u{E9D2}"),
                        loc::t("MediaWaveformEnabled"),
                        ios_switch(
                            "sw-media-waveform",
                            t,
                            self.settings.media_waveform_enabled(),
                            cx.listener(|this, _, _, cx| {
                                let next = !this.settings.media_waveform_enabled();
                                this.settings.set_media_waveform_enabled(next);
                                this.auto_save(cx);
                            }),
                        ),
                    ),
                    self.target_row(
                        "MediaLyricsEnabled",
                        t,
                        Some("\u{E8D6}"),
                        loc::t("MediaLyricsEnabled"),
                        ios_switch(
                            "sw-media-lyrics",
                            t,
                            self.settings.media_lyrics_enabled(),
                            cx.listener(|this, _, _, cx| {
                                let next = !this.settings.media_lyrics_enabled();
                                this.settings.set_media_lyrics_enabled(next);
                                this.auto_save(cx);
                            }),
                        ),
                    ),
                    self.target_row(
                        "MediaLyricsPillEnabled",
                        t,
                        Some("\u{E8A1}"),
                        loc::t("MediaLyricsPillEnabled"),
                        ios_switch(
                            "sw-media-lyrics-pill",
                            t,
                            self.settings.media_lyrics_pill_enabled(),
                            cx.listener(|this, _, _, cx| {
                                let next = !this.settings.media_lyrics_pill_enabled();
                                this.settings.set_media_lyrics_pill_enabled(next);
                                this.auto_save(cx);
                            }),
                        ),
                    ),
                    setting_row_desc(
                        t,
                        Some("\u{E8A7}"),
                        loc::t("MediaPlayerFlyout"),
                        loc::t("MediaPlayerFlyoutDescription"),
                        self.extra_bool_switch(
                            "sw-media-player-flyout",
                            t,
                            widgets::MEDIA_PLAYER_FLYOUT_SETTING,
                            false,
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{ED1A}"),
                        loc::t("MediaHideWhenIdle"),
                        loc::t("MediaHideWhenIdleDescription"),
                        self.extra_bool_switch(
                            "sw-media-hide-idle",
                            t,
                            widgets::MEDIA_HIDE_WHEN_IDLE_SETTING,
                            false,
                            cx,
                        ),
                    )
                    .into_any_element(),
                    self.target_row(
                        "ResetMediaAmbient",
                        t,
                        Some("\u{E777}"),
                        loc::t("ResetDefaults"),
                        button(
                            "btn-reset-media-ambient",
                            t,
                            loc::t("Reset"),
                            ButtonVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                this.settings.reset_media_ambient_settings();
                                this.auto_save(cx);
                            }),
                        ),
                    ),
                ];
                // Keep the reset button last.
                let reset_at = rows.len().saturating_sub(1);
                rows.splice(reset_at..reset_at, source_rows);
                rows
            }
            "quicksettings" => {
                let mut rows = vec![
                    self.target_row(
                        "QuickPowerActionsEnabled",
                        t,
                        Some("\u{E7E8}"),
                        loc::t("QuickPowerActionsEnabled"),
                        ios_switch(
                            "sw-quick-power-actions",
                            t,
                            self.settings.quick_power_actions_enabled(),
                            cx.listener(|this, _, _, cx| {
                                let next = !this.settings.quick_power_actions_enabled();
                                this.settings.set_quick_power_actions_enabled(next);
                                this.auto_save(cx);
                            }),
                        ),
                    ),
                    setting_row(
                        t,
                        Some("\u{E765}"),
                        loc::t("QuickSettingsKeyboardLayout"),
                        self.extra_bool_switch(
                            "sw-quick-keyboard-layout",
                            t,
                            widgets::QUICK_SETTINGS_KEYBOARD_LAYOUT_SETTING,
                            true,
                            cx,
                        ),
                    )
                    .into_any_element(),
                ];
                // Fork: which controls the chip shows, at most three, in flyout order.
                rows.push(
                    setting_row_desc(
                        t,
                        Some("\u{E713}"),
                        loc::t("QuickSettingsChipItems"),
                        loc::t("QuickSettingsChipItemsDescription"),
                        div(),
                    )
                    .into_any_element(),
                );
                const SWITCH_IDS: [&str; 9] = [
                    "sw-qs-chip-wifi",
                    "sw-qs-chip-bluetooth",
                    "sw-qs-chip-nightlight",
                    "sw-qs-chip-airplane",
                    "sw-qs-chip-focus",
                    "sw-qs-chip-hotspot",
                    "sw-qs-chip-project",
                    "sw-qs-chip-accessibility",
                    "sw-qs-chip-microphone",
                ];
                let mask = widgets::quick_settings_chip_mask(&self.settings);
                for (item, switch_id) in crate::dock::layout::QuickChipItem::ALL
                    .into_iter()
                    .zip(SWITCH_IDS)
                {
                    rows.push(
                        setting_row(
                            t,
                            Some(item.glyph_str()),
                            loc::t(item.label_key()),
                            ios_switch(
                                switch_id,
                                t,
                                mask & item.bit() != 0,
                                cx.listener(move |this, _, _, cx| {
                                    let next = widgets::quick_settings_chip_mask(&this.settings)
                                        ^ item.bit();
                                    let count = next.count_ones() as usize;
                                    if count == 0
                                        || count > crate::dock::layout::QuickChipItem::MAX_ON_CHIP
                                    {
                                        return;
                                    }
                                    widgets::set_quick_settings_chip_mask(&mut this.settings, next);
                                    this.auto_save(cx);
                                }),
                            ),
                        )
                        .into_any_element(),
                    );
                }
                rows
            }
            "audio" => vec![
                setting_row_desc(
                    t,
                    Some("\u{E767}"),
                    loc::t("WheelVolume"),
                    loc::t("WheelVolumeDescription"),
                    self.extra_bool_switch(
                        "sw-audio-wheel-volume",
                        t,
                        widgets::AUDIO_WHEEL_VOLUME_SETTING,
                        true,
                        cx,
                    ),
                )
                .into_any_element(),
                setting_row(
                    t,
                    Some("\u{E767}"),
                    loc::t("VolumeWheelStep"),
                    self.number_stepper_with_suffix(
                        "audio-wheel-step",
                        t,
                        widgets::volume_wheel_step(&self.settings) as i32,
                        "%",
                        1,
                        widgets::VOLUME_WHEEL_STEP_MAX as i32,
                        1,
                        |s| widgets::volume_wheel_step(s) as i32,
                        |s, value| {
                            widgets::set_setting(
                                s,
                                widgets::VOLUME_WHEEL_STEP_SETTING,
                                serde_json::json!(value),
                            );
                        },
                        cx,
                    ),
                )
                .into_any_element(),
            ],
            "brightness" => vec![
                self.target_row_desc(
                    "BrightnessUnison",
                    t,
                    Some("\u{E71B}"),
                    loc::t("BrightnessUnison"),
                    loc::t("BrightnessUnisonDescription"),
                    ios_switch(
                        "sw-brightness-unison",
                        t,
                        self.settings.brightness_unison(),
                        cx.listener(|this, _, _, cx| {
                            let next = !this.settings.brightness_unison();
                            this.settings.set_brightness_unison(next);
                            this.auto_save(cx);
                        }),
                    ),
                ),
                self.target_row_desc(
                    "BrightnessShowPercent",
                    t,
                    Some("\u{E706}"),
                    loc::t("BrightnessShowPercent"),
                    loc::t("BrightnessShowPercentDescription"),
                    ios_switch(
                        "sw-brightness-show-percent",
                        t,
                        self.settings.brightness_show_percent(),
                        cx.listener(|this, _, _, cx| {
                            let next = !this.settings.brightness_show_percent();
                            this.settings.set_brightness_show_percent(next);
                            this.auto_save(cx);
                        }),
                    ),
                ),
                self.target_row_desc(
                    "BrightnessWheelEnabled",
                    t,
                    Some("\u{E962}"),
                    loc::t("BrightnessWheel"),
                    loc::t("BrightnessWheelDescription"),
                    ios_switch(
                        "sw-brightness-wheel-enabled",
                        t,
                        self.settings.brightness_wheel_enabled(),
                        cx.listener(|this, _, _, cx| {
                            let next = !this.settings.brightness_wheel_enabled();
                            this.settings.set_brightness_wheel_enabled(next);
                            this.auto_save(cx);
                        }),
                    ),
                ),
                self.target_row(
                    "BrightnessWheelStep",
                    t,
                    Some("\u{E706}"),
                    loc::t("BrightnessWheelStep"),
                    self.number_stepper_with_suffix(
                        "brightness-wheel-step",
                        t,
                        self.settings.brightness_wheel_step() as i32,
                        "%",
                        DockSettings::BRIGHTNESS_WHEEL_STEP_MIN as i32,
                        DockSettings::BRIGHTNESS_WHEEL_STEP_MAX as i32,
                        1,
                        |s| s.brightness_wheel_step() as i32,
                        |s, value| {
                            s.set_brightness_wheel_step(
                                u32::try_from(value)
                                    .unwrap_or(DockSettings::BRIGHTNESS_WHEEL_STEP_DEFAULT),
                            );
                        },
                        cx,
                    ),
                ),
            ],
            "focus" => vec![
                self.target_row(
                    "FocusMinutes",
                    t,
                    Some("\u{E7C8}"),
                    loc::t("FocusMinutesLabel"),
                    self.number_stepper(
                        "focus-minutes",
                        t,
                        self.settings.focus_minutes,
                        1,
                        FOCUS_MINUTES_MAX,
                        |s| s.focus_minutes,
                        |s, value| s.focus_minutes = value,
                        cx,
                    ),
                ),
                self.target_row(
                    "FocusBreakMinutes",
                    t,
                    Some("\u{E7C8}"),
                    loc::t("FocusBreakMinutesLabel"),
                    self.number_stepper(
                        "focus-break-minutes",
                        t,
                        self.settings.focus_break_minutes,
                        1,
                        FOCUS_BREAK_MINUTES_MAX,
                        |s| s.focus_break_minutes,
                        |s, value| s.focus_break_minutes = value,
                        cx,
                    ),
                ),
                self.target_row(
                    "FocusSessions",
                    t,
                    Some("\u{E7C8}"),
                    loc::t("FocusSessionsLabel"),
                    self.number_stepper(
                        "focus-sessions",
                        t,
                        self.settings.focus_sessions,
                        1,
                        FOCUS_SESSIONS_MAX,
                        |s| s.focus_sessions,
                        |s, value| s.focus_sessions = value,
                        cx,
                    ),
                ),
            ],
            "releases" => {
                let key = widgets::telemetry::RELEASE_REPOS_SETTING;
                let current = crate::widgets::releases_widget::release_repos(&self.settings);
                let placeholder = if current.is_empty() {
                    loc::t("ReleasesReposPlaceholder")
                } else {
                    current
                        .iter()
                        .map(widgets::telemetry::RepoRef::setting_text)
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let can_save = !self
                    .text_field_ref(ActiveTextField::WidgetInput(key))
                    .0
                    .trim()
                    .is_empty();
                let can_clear = !current.is_empty();
                let controls = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .child(self.render_widget_text_field(key, placeholder, false, t, window, cx))
                    .child(button_with_state(
                        SharedString::from("releases-save"),
                        t,
                        loc::t("ReleasesSave"),
                        ButtonVariant::Primary,
                        can_save,
                        cx.listener(move |this, _, _, cx| {
                            let raw = this
                                .text_field_ref(ActiveTextField::WidgetInput(key))
                                .0
                                .to_owned();
                            // Saving adds to the list, so repositories can be pasted one
                            // at a time.
                            let mut repos =
                                crate::widgets::releases_widget::release_repos(&this.settings);
                            for repo in widgets::telemetry::repo_refs_from_value(Some(
                                &serde_json::json!(raw),
                            )) {
                                if !repos.iter().any(|known| known.key() == repo.key()) {
                                    repos.push(repo);
                                }
                            }
                            repos.truncate(widgets::telemetry::RELEASES_MAX_REPOS);
                            let texts: Vec<String> = repos
                                .iter()
                                .map(widgets::telemetry::RepoRef::setting_text)
                                .collect();
                            widgets::set_setting(&mut this.settings, key, serde_json::json!(texts));
                            this.widget_input_buffers.remove(key);
                            this.widget_input_selections.remove(key);
                            this.auto_save(cx);
                        }),
                    ))
                    .child(button_with_state(
                        SharedString::from("releases-clear"),
                        t,
                        loc::t("ReleasesClear"),
                        ButtonVariant::Secondary,
                        can_clear,
                        cx.listener(move |this, _, _, cx| {
                            widgets::set_setting(&mut this.settings, key, serde_json::json!([]));
                            this.widget_input_buffers.remove(key);
                            this.widget_input_selections.remove(key);
                            this.auto_save(cx);
                        }),
                    ));
                let mut rows = vec![self.target_row_desc(
                    "ReleaseRepos",
                    t,
                    Some("\u{E8EC}"),
                    loc::t("ReleasesReposLabel"),
                    loc::t("SettingDescReleaseRepos"),
                    controls,
                )];
                for (index, repo) in current.iter().enumerate() {
                    let remove_key = repo.key();
                    let script = crate::widgets::releases_widget::release_update_script(
                        &self.settings,
                        repo,
                    );
                    let title = match &script {
                        Some(path) => format!(
                            "{} · {}",
                            repo.setting_text(),
                            std::path::Path::new(path)
                                .file_name()
                                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned())
                        ),
                        None => repo.setting_text(),
                    };
                    let pick_key = repo.key();
                    let mut controls =
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(button_with_state(
                                SharedString::from(format!("releases-script-{index}")),
                                t,
                                loc::t("ReleasesUpdateScript"),
                                ButtonVariant::Secondary,
                                true,
                                cx.listener(move |_, _, _, cx| {
                                    let key = pick_key.clone();
                                    let title = loc::t("ReleasesUpdateScriptPick");
                                    let filter = loc::t("ReleasesUpdateScriptFilter");
                                    run_modal_then(
                                        cx,
                                        move || {
                                            crate::ui::prompt::open_file(
                                                &title,
                                                &filter,
                                                "*.ps1;*.cmd;*.bat;*.exe",
                                            )
                                        },
                                        move |this, picked, cx| {
                                            let Some(path) = picked else {
                                                return;
                                            };
                                            set_release_update_script(
                                                this,
                                                &key,
                                                Some(path.to_string_lossy().into_owned()),
                                            );
                                            this.auto_save(cx);
                                        },
                                    );
                                }),
                            ));
                    if script.is_some() {
                        let clear_key = repo.key();
                        controls = controls.child(button_with_state(
                            SharedString::from(format!("releases-script-clear-{index}")),
                            t,
                            loc::t("ReleasesUpdateScriptClear"),
                            ButtonVariant::Secondary,
                            true,
                            cx.listener(move |this, _, _, cx| {
                                set_release_update_script(this, &clear_key, None);
                                this.auto_save(cx);
                            }),
                        ));
                    }
                    controls = controls.child(button_with_state(
                        SharedString::from(format!("releases-remove-{index}")),
                        t,
                        loc::t("ReleasesRemove"),
                        ButtonVariant::Secondary,
                        true,
                        cx.listener(move |this, _, _, cx| {
                            let texts: Vec<String> =
                                crate::widgets::releases_widget::release_repos(&this.settings)
                                    .iter()
                                    .filter(|r| r.key() != remove_key)
                                    .map(widgets::telemetry::RepoRef::setting_text)
                                    .collect();
                            widgets::set_setting(&mut this.settings, key, serde_json::json!(texts));
                            set_release_update_script(this, &remove_key, None);
                            this.auto_save(cx);
                        }),
                    ));
                    rows.push(setting_row(t, Some("\u{E8EC}"), title, controls).into_any_element());
                }
                rows
            }
            "twitch" => {
                let current = widgets::twitch_channels(&self.settings);
                let placeholder = if current.is_empty() {
                    loc::t("TwitchChannelsPlaceholder")
                } else {
                    current.join(", ")
                };
                let can_save = !self
                    .text_field_ref(ActiveTextField::WidgetInput(
                        widgets::TWITCH_CHANNELS_SETTING,
                    ))
                    .0
                    .trim()
                    .is_empty();
                let can_clear = !current.is_empty();
                let controls = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .child(self.render_widget_text_field(
                        widgets::TWITCH_CHANNELS_SETTING,
                        placeholder,
                        false,
                        t,
                        window,
                        cx,
                    ))
                    .child(button_with_state(
                        SharedString::from("twitch-save"),
                        t,
                        loc::t("TwitchSave"),
                        ButtonVariant::Primary,
                        can_save,
                        cx.listener(|this, _, _, cx| {
                            let raw = this
                                .text_field_ref(ActiveTextField::WidgetInput(
                                    widgets::TWITCH_CHANNELS_SETTING,
                                ))
                                .0
                                .to_owned();
                            let channels = widgets::telemetry::twitch_channels_from_value(Some(
                                &serde_json::json!(raw),
                            ));
                            widgets::set_setting(
                                &mut this.settings,
                                widgets::TWITCH_CHANNELS_SETTING,
                                serde_json::json!(channels),
                            );
                            this.widget_input_buffers.remove("TwitchChannels");
                            this.widget_input_selections.remove("TwitchChannels");
                            this.auto_save(cx);
                        }),
                    ))
                    .child(button_with_state(
                        SharedString::from("twitch-clear"),
                        t,
                        loc::t("TwitchClear"),
                        ButtonVariant::Secondary,
                        can_clear,
                        cx.listener(|this, _, _, cx| {
                            widgets::set_setting(
                                &mut this.settings,
                                widgets::TWITCH_CHANNELS_SETTING,
                                serde_json::json!([]),
                            );
                            this.widget_input_buffers.remove("TwitchChannels");
                            this.widget_input_selections.remove("TwitchChannels");
                            this.auto_save(cx);
                        }),
                    ));
                vec![self.target_row_desc(
                    "TwitchChannels",
                    t,
                    Some("\u{E7C4}"),
                    loc::t("TwitchChannelsLabel"),
                    loc::t("SettingDescTwitchChannels"),
                    controls,
                )]
            }
            "quicknotes" => vec![
                setting_row_desc(
                    t,
                    Some("\u{E8A5}"),
                    loc::t("QuickNotesShowTitle"),
                    loc::t("QuickNotesShowTitleDescription"),
                    self.extra_bool_switch(
                        "sw-quicknotes-show-title",
                        t,
                        "QuickNotesShowTitle",
                        true,
                        cx,
                    ),
                )
                .into_any_element(),
            ],
            "filedrop" => vec![
                setting_row_desc(
                    t,
                    Some("\u{E9E9}"),
                    loc::t("ShelfMaxItems"),
                    loc::t("FileDropMaxItemsDescription"),
                    self.number_stepper(
                        "filedrop-max-items",
                        t,
                        self.settings.shelf_max_items() as i32,
                        4,
                        32,
                        |s| s.shelf_max_items() as i32,
                        |s, value| s.set_shelf_max_items(value.clamp(4, 32) as usize),
                        cx,
                    ),
                )
                .into_any_element(),
                setting_row_desc(
                    t,
                    Some("\u{E73A}"),
                    loc::t("FileDropConfirmClear"),
                    loc::t("FileDropConfirmClearDescription"),
                    self.extra_bool_switch(
                        "sw-filedrop-confirm-clear",
                        t,
                        "ShelfConfirmClear",
                        true,
                        cx,
                    ),
                )
                .into_any_element(),
            ],
            "clipboardhistory" => {
                let excluded_apps = self.settings.clipboard_excluded_apps();
                let excluded_summary = if excluded_apps.is_empty() {
                    loc::t("ClipboardExcludedAppsDescription")
                } else {
                    format!(
                        "{}: {}",
                        loc::t("ClipboardExcludedAppsDescription"),
                        excluded_apps.join(", ")
                    )
                };
                vec![
                    setting_row_desc(
                        t,
                        Some("\u{E8C8}"),
                        loc::t("ClipboardCollection"),
                        loc::t("ClipboardConsentBody"),
                        self.extra_bool_switch(
                            "sw-clipboard-history-collection",
                            t,
                            "ClipboardHistoryEnabled",
                            false,
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E8D7}"),
                        loc::t("ClipboardRetention"),
                        loc::t("ClipboardRetentionDescription"),
                        self.number_stepper_with_suffix(
                            "clipboard-retention-days",
                            t,
                            self.settings.clipboard_retention_days() as i32,
                            &loc::t("ClipboardDaysSuffix"),
                            1,
                            30,
                            1,
                            |s| s.clipboard_retention_days() as i32,
                            |s, value| s.set_clipboard_retention_days(value.clamp(1, 30) as u32),
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E9D2}"),
                        loc::t("ClipboardMaxItems"),
                        loc::t("ClipboardMaxItemsDescription"),
                        self.number_stepper(
                            "clipboard-max-items",
                            t,
                            self.settings.clipboard_max_items() as i32,
                            5,
                            50,
                            |s| s.clipboard_max_items() as i32,
                            |s, value| s.set_clipboard_max_items(value.clamp(5, 50) as usize),
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E8D7}"),
                        loc::t("ClipboardExcludedApps"),
                        excluded_summary,
                        button(
                            "clipboard-excluded-apps-manage",
                            t,
                            loc::t("ClipboardManageExcludedApps"),
                            ButtonVariant::Secondary,
                            cx.listener(|_this, _, _, cx| {
                                let title = loc::t("ClipboardSelectExcludedApp");
                                let filter_name = loc::t("Application");
                                run_modal_then(
                                    cx,
                                    move || prompt::open_file(&title, &filter_name, "*.exe"),
                                    |this, picked, cx| {
                                        let Some(name) = picked
                                            .and_then(|path| {
                                                path.file_name().map(|name| name.to_owned())
                                            })
                                            .and_then(|name| name.to_str().map(str::to_owned))
                                        else {
                                            return;
                                        };
                                        let mut excluded = this.settings.clipboard_excluded_apps();
                                        if let Some(index) = excluded
                                            .iter()
                                            .position(|app| app.eq_ignore_ascii_case(&name))
                                        {
                                            excluded.remove(index);
                                        } else {
                                            excluded.push(name);
                                        }
                                        this.settings.set_clipboard_excluded_apps(excluded);
                                        this.auto_save(cx);
                                    },
                                );
                            }),
                        ),
                    )
                    .into_any_element(),
                ]
            }
            "currency" => {
                let currencies = widgets::telemetry::ECB_REFERENCE_CURRENCIES;
                let base = self.settings.currency_base();
                let quote = self.settings.currency_quote();
                let base_index = currencies
                    .iter()
                    .position(|code| *code == base && *code != quote)
                    .or_else(|| currencies.iter().position(|code| *code != quote))
                    .unwrap_or(0);
                let quote_index = currencies
                    .iter()
                    .position(|code| *code == quote && *code != base)
                    .or_else(|| currencies.iter().position(|code| *code != base))
                    .unwrap_or(0);
                let currency_options = |except: &str| {
                    currencies
                        .iter()
                        .enumerate()
                        .filter(|(_, code)| **code != except)
                        .map(|(index, code)| ((*code).to_owned(), index))
                        .collect::<Vec<_>>()
                };
                vec![
                    setting_row_desc(
                        t,
                        Some("\u{E8C7}"),
                        loc::t("CurrencyBase"),
                        loc::t("CurrencyPairDescription"),
                        self.enum_dropdown(
                            "currency-base",
                            t,
                            currency_options(&quote),
                            base_index,
                            move |this, index, cx| {
                                if let Some(code) = currencies.get(index) {
                                    this.settings.set_currency_base((*code).to_owned());
                                    this.auto_save(cx);
                                }
                            },
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E8C7}"),
                        loc::t("CurrencyQuote"),
                        loc::t("CurrencyPairDescription"),
                        self.enum_dropdown(
                            "currency-quote",
                            t,
                            currency_options(&base),
                            quote_index,
                            move |this, index, cx| {
                                if let Some(code) = currencies.get(index) {
                                    this.settings.set_currency_quote((*code).to_owned());
                                    this.auto_save(cx);
                                }
                            },
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E895}"),
                        loc::t("CurrencyRefresh"),
                        loc::t("CurrencyRefreshDescription"),
                        self.enum_dropdown(
                            "currency-refresh",
                            t,
                            [15_u32, 30, 60, 120]
                                .into_iter()
                                .map(|minutes| {
                                    (
                                        loc::t_fmt("CurrencyRefreshEvery", &[&minutes.to_string()]),
                                        minutes,
                                    )
                                })
                                .collect(),
                            self.settings.currency_refresh_minutes(),
                            |this, minutes, cx| {
                                this.settings.set_currency_refresh_minutes(minutes);
                                this.auto_save(cx);
                            },
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E73E}"),
                        loc::t("CurrencyShowChange"),
                        loc::t("CurrencyShowChangeDescription"),
                        self.extra_bool_switch(
                            "sw-currency-show-change",
                            t,
                            "CurrencyShowChange",
                            true,
                            cx,
                        ),
                    )
                    .into_any_element(),
                ]
            }
            "crypto" => {
                let watchlist = self.settings.crypto_watchlist();
                let watchlist_summary = if watchlist.len() > 2 {
                    loc::t_fmt("CryptoWatchlistSelected", &[&watchlist.len().to_string()])
                } else {
                    watchlist.join(", ")
                };
                let entity = cx.entity().downgrade();
                let watchlist_options = opentaskbar_core::settings::CRYPTO_ASSET_SYMBOLS
                    .iter()
                    .map(|symbol| {
                        let symbol = (*symbol).to_owned();
                        let selected = watchlist.iter().any(|item| item == &symbol);
                        let entity = entity.clone();
                        let selected_symbol = symbol.clone();
                        DropdownOption {
                            label: SharedString::from(symbol),
                            flag_path: None,
                            glyph: None,
                            selected,
                            on_select: std::rc::Rc::new(move |_win, app| {
                                let selected_symbol = selected_symbol.clone();
                                let _ = entity.update(app, |this, cx| {
                                    this.open_dropdown = None;
                                    let mut watchlist = this.settings.crypto_watchlist();
                                    let changed = if let Some(index) =
                                        watchlist.iter().position(|item| item == &selected_symbol)
                                    {
                                        if watchlist.len() > 1 {
                                            watchlist.remove(index);
                                            true
                                        } else {
                                            false
                                        }
                                    } else {
                                        watchlist.push(selected_symbol);
                                        true
                                    };
                                    if changed {
                                        this.settings.set_crypto_watchlist(watchlist);
                                        this.auto_save(cx);
                                    }
                                    cx.notify();
                                });
                            }),
                        }
                    })
                    .collect();
                let quotes: Vec<String> = opentaskbar_core::settings::CRYPTO_QUOTE_SYMBOLS
                    .iter()
                    .map(|quote| (*quote).to_owned())
                    .collect();
                let quote = self.settings.crypto_quote();
                let quote_index = quotes
                    .iter()
                    .position(|option| option == &quote)
                    .unwrap_or(0);
                vec![
                    setting_row_desc(
                        t,
                        Some("\u{E945}"),
                        loc::t("CryptoWatchlist"),
                        loc::t("CryptoWatchlistDescription"),
                        self.make_dropdown_labeled(
                            "crypto-watchlist",
                            SharedString::from(watchlist_summary),
                            t,
                            watchlist_options,
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E8C7}"),
                        loc::t("CryptoQuote"),
                        loc::t("CryptoQuoteDescription"),
                        self.enum_dropdown(
                            "crypto-quote",
                            t,
                            quotes
                                .iter()
                                .cloned()
                                .enumerate()
                                .map(|(index, value)| (value, index))
                                .collect(),
                            quote_index,
                            move |this, index, cx| {
                                if let Some(quote) = quotes.get(index) {
                                    this.settings.set_crypto_quote(quote.clone());
                                    this.auto_save(cx);
                                }
                            },
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E895}"),
                        loc::t("CryptoRefresh"),
                        loc::t("CryptoRefreshDescription"),
                        self.enum_dropdown(
                            "crypto-refresh",
                            t,
                            [5_u32, 15, 30, 60]
                                .into_iter()
                                .map(|minutes| {
                                    (loc::t_fmt("MinutesShort", &[&minutes.to_string()]), minutes)
                                })
                                .collect(),
                            self.settings.crypto_refresh_minutes(),
                            |this, minutes, cx| {
                                this.settings.set_crypto_refresh_minutes(minutes);
                                this.auto_save(cx);
                            },
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E823}"),
                        loc::t("CryptoPeriod"),
                        loc::t("CryptoPeriodDescription"),
                        self.enum_dropdown(
                            "crypto-period",
                            t,
                            [
                                (loc::t("CryptoPeriodHour"), 1_u32),
                                (loc::t("CryptoPeriodDay"), 24),
                                (loc::t("CryptoPeriodWeek"), 168),
                            ]
                            .to_vec(),
                            self.settings.crypto_period_hours(),
                            |this, period, cx| {
                                this.settings.set_crypto_period_hours(period);
                                this.auto_save(cx);
                            },
                            cx,
                        ),
                    )
                    .into_any_element(),
                ]
            }
            "gitstatus" => self.render_git_status_drawer(t, cx),
            "githubactivity" => self.render_github_activity_drawer(t, window, cx),
            "stockmarket" => self.render_stock_market_drawer(t, window, cx),
            "awake" => {
                let options = opentaskbar_core::settings::AWAKE_DURATION_PRESETS
                    .iter()
                    .map(|&minutes| {
                        let label = if minutes == 0 {
                            loc::t("AwakeIndefinite")
                        } else {
                            widgets::awake::duration_label(u64::from(minutes))
                        };
                        (label, minutes)
                    })
                    .collect();
                vec![
                    self.target_row(
                        "AwakeKeepDisplay",
                        t,
                        Some("\u{E7F4}"),
                        loc::t("AwakeKeepDisplay"),
                        self.bool_switch(
                            "sw-awake-display",
                            t,
                            self.settings.awake_keep_display,
                            |s| &mut s.awake_keep_display,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "AwakeDefaultMinutes",
                        t,
                        Some(widgets::awake::AWAKE_GLYPH_STR),
                        loc::t("AwakeDefaultDuration"),
                        self.enum_dropdown(
                            "awake-default-minutes",
                            t,
                            options,
                            self.settings.awake_default_minutes,
                            |view, minutes, cx| {
                                view.settings.awake_default_minutes = minutes;
                                view.auto_save(cx);
                            },
                            cx,
                        ),
                    ),
                ]
            }
            "kick" => {
                let current = widgets::kick_channels(&self.settings);
                let placeholder = if current.is_empty() {
                    loc::t("KickChannelsPlaceholder")
                } else {
                    current.join(", ")
                };
                let can_save = !self
                    .text_field_ref(ActiveTextField::WidgetInput(widgets::KICK_CHANNELS_SETTING))
                    .0
                    .trim()
                    .is_empty();
                let can_clear = !current.is_empty();
                let controls = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .child(self.render_widget_text_field(
                        widgets::KICK_CHANNELS_SETTING,
                        placeholder,
                        false,
                        t,
                        window,
                        cx,
                    ))
                    .child(button_with_state(
                        SharedString::from("kick-save"),
                        t,
                        loc::t("KickSave"),
                        ButtonVariant::Primary,
                        can_save,
                        cx.listener(|this, _, _, cx| {
                            let raw = this
                                .text_field_ref(ActiveTextField::WidgetInput(
                                    widgets::KICK_CHANNELS_SETTING,
                                ))
                                .0
                                .to_owned();
                            let channels = widgets::telemetry::kick_channels_from_value(Some(
                                &serde_json::json!(raw),
                            ));
                            widgets::set_setting(
                                &mut this.settings,
                                widgets::KICK_CHANNELS_SETTING,
                                serde_json::json!(channels),
                            );
                            this.widget_input_buffers
                                .remove(widgets::KICK_CHANNELS_SETTING);
                            this.widget_input_selections
                                .remove(widgets::KICK_CHANNELS_SETTING);
                            this.auto_save(cx);
                        }),
                    ))
                    .child(button_with_state(
                        SharedString::from("kick-clear"),
                        t,
                        loc::t("KickClear"),
                        ButtonVariant::Secondary,
                        can_clear,
                        cx.listener(|this, _, _, cx| {
                            widgets::set_setting(
                                &mut this.settings,
                                widgets::KICK_CHANNELS_SETTING,
                                serde_json::json!([]),
                            );
                            this.widget_input_buffers
                                .remove(widgets::KICK_CHANNELS_SETTING);
                            this.widget_input_selections
                                .remove(widgets::KICK_CHANNELS_SETTING);
                            this.auto_save(cx);
                        }),
                    ));
                vec![self.target_row_desc(
                    "KickChannels",
                    t,
                    Some("\u{E7C4}"),
                    loc::t("KickChannelsLabel"),
                    loc::t("SettingDescKickChannels"),
                    controls,
                )]
            }
            "countdown" => vec![self.target_row(
                "CountdownDefaultMinutes",
                t,
                Some("\u{EA8F}"),
                loc::t("CountdownDefaultMinutes"),
                self.number_stepper_with_suffix(
                    "countdown-default-minutes",
                    t,
                    self.settings.countdown_default_minutes() as i32,
                    &loc::t("MinutesSuffix"),
                    1,
                    180,
                    1,
                    |s| s.countdown_default_minutes() as i32,
                    |s, value| s.set_countdown_default_minutes(value.clamp(1, 180) as u32),
                    cx,
                ),
            )],
            _ => Vec::new(),
        };
        rows.extend(self.render_widget_shared_drawer_rows(wid, t, cx));
        rows
    }

    fn render_worldclock_watchlist(&self, t: &UiTheme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tracked = widgets::telemetry::tracked_world_cities(&self.settings);
        let tracked_ids: Vec<&'static str> = tracked.iter().map(|c| c.id).collect();
        let reset_btn = button(
            "btn-worldclock-reset",
            t,
            loc::t("WorldClockResetDefaults"),
            ButtonVariant::Secondary,
            cx.listener(|this, _, _, cx| {
                this.settings.worldclock_cities.clear();
                this.auto_save(cx);
            }),
        );
        let header = self.target_row(
            "WorldClockWatchlist",
            t,
            Some("\u{E774}"),
            loc::t("WorldClockWatchlist"),
            reset_btn,
        );
        let mut grid = div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .pt(px(2.0))
            .pb(px(4.0));
        for city in widgets::telemetry::WORLD_CITIES {
            let active = tracked_ids.contains(&city.id);
            let city_id = city.id;
            let pill = div()
                .id(SharedString::from(format!("wc-city-{city_id}")))
                .px(px(9.0))
                .py(px(4.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(rgba(if active { t.accent } else { t.border }))
                .bg(rgba(if active {
                    t.accent_soft
                } else {
                    t.surface_muted
                }))
                .text_size(px(fonts::scaled_size(11.0)))
                .font_weight(if active {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .text_color(rgba(if active { t.accent } else { t.text_primary }))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(t.surface_hover)))
                .child(format!("{} · {}", city.code, city.name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let mut list: Vec<String> =
                        widgets::telemetry::tracked_world_cities(&this.settings)
                            .into_iter()
                            .map(|c| c.id.to_owned())
                            .collect();
                    if let Some(pos) = list.iter().position(|id| id == city_id) {
                        if list.len() > 1 {
                            list.remove(pos);
                        }
                    } else {
                        list.push(city_id.to_owned());
                    }
                    this.settings.worldclock_cities = list;
                    this.auto_save(cx);
                }));
            grid = grid.child(pill);
        }
        vec![header, grid.into_any_element()]
    }
}

impl SettingsView {
    pub(crate) fn render_social_widget_drawer(
        &self,
        wid: &'static str,
        t: &UiTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let secret_key = widgets::telemetry::SOCIAL_YOUTUBE_SECRET_KEY;
        let id_placeholder_key = "SocialYoutubeChannelPlaceholder";
        let secret_placeholder_key = "SocialYoutubeApiKeyPlaceholder";
        let saved_target = self.settings.youtube_channel_id.trim();
        let has_secret = widgets::telemetry::has_dpapi_secret(secret_key);
        let configured = !saved_target.is_empty() && has_secret;
        let is_testing = self.social_testing.contains(wid);

        let mut rows: Vec<AnyElement> = Vec::new();

        let status_label = if configured {
            loc::t("SocialStatusConnected")
        } else {
            loc::t("SocialStatusConfigure")
        };
        let status_controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .child(badge(t, status_label, configured))
            .child(button_with_state(
                SharedString::from(format!("social-test-{wid}")),
                t,
                loc::t("AiUsageTestConnection"),
                ButtonVariant::Secondary,
                configured && !is_testing,
                cx.listener(move |this, _, _, cx| {
                    if this.social_testing.contains(wid) {
                        return;
                    }
                    let target = this.settings.youtube_channel_id.trim().to_owned();
                    this.social_testing.insert(wid);
                    this.social_test_status.remove(wid);
                    cx.notify();
                    cx.spawn(async move |this, cx| {
                        let result = cx
                            .background_executor()
                            .spawn(async move {
                                widgets::telemetry::test_social_connection(wid, &target)
                            })
                            .await;
                        let _ = this.update(cx, |view, cx| {
                            view.social_testing.remove(wid);
                            view.social_test_status.insert(wid, result);
                            cx.notify();
                        });
                    })
                    .detach();
                }),
            ));
        rows.push(
            setting_row(
                t,
                Some("\u{E774}"),
                loc::t("WidgetDetailStatus"),
                status_controls,
            )
            .into_any_element(),
        );

        if let Some((ok, msg)) = self.social_test_status.get(wid) {
            rows.push(
                div()
                    .w_full()
                    .px(px(14.0))
                    .py(px(6.0))
                    .child(
                        div()
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(rgba(if *ok {
                                t.accent_soft
                            } else {
                                t.destructive_soft
                            }))
                            .text_size(px(fonts::scaled_size(11.5)))
                            .text_color(rgba(if *ok { t.accent } else { t.destructive }))
                            .child(msg.clone()),
                    )
                    .into_any_element(),
            );
        }

        if let Some(id_focus) = self.social_id_focus.get(wid).cloned() {
            let raw_id = self
                .social_id_buffers
                .get(wid)
                .map(String::as_str)
                .unwrap_or("");
            let is_focused = id_focus.is_focused(window);
            let dirty = raw_id.trim() != saved_target;

            let id_display = if !raw_id.is_empty() {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_size(px(fonts::scaled_size(12.0)))
                            .text_color(rgba(t.text_primary))
                            .child(raw_id.to_owned()),
                    )
                    .when(is_focused, |line| {
                        line.child(crate::ui::text_input::blinking_caret(
                            SharedString::from(format!("social-id-caret-{wid}")),
                            t.text_primary,
                            is_focused,
                        ))
                    })
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_size(px(fonts::scaled_size(11.5)))
                    .text_color(rgba(t.text_secondary))
                    .child(loc::t(id_placeholder_key))
            };

            let focus_for_click = id_focus.clone();
            let focus_for_keys = id_focus.clone();
            let id_inner = apply_focus_ring(
                div()
                    .id(SharedString::from(format!("social-id-input-{wid}")))
                    .track_focus(&id_focus)
                    .tab_index(0)
                    .w(px(190.0))
                    .min_w(px(140.0))
                    .max_w(px(220.0))
                    .h(px(28.0))
                    .px(px(9.0))
                    .flex()
                    .items_center()
                    .rounded(px(7.0))
                    .bg(rgba(t.surface))
                    .border_1()
                    .border_color(rgba(if is_focused {
                        t.focus_indicator
                    } else {
                        t.border
                    }))
                    .cursor_text(),
                t,
                FocusPolicy::Always,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                focus_for_click.focus(window);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if !focus_for_keys.is_focused(window) {
                    return;
                }
                if this.handle_text_field_key_down(ActiveTextField::SocialId(wid), event, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(id_display);

            let id_input = TextInput::new(id_inner, id_focus, cx.entity());
            let id_controls = div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(id_input)
                .child(button_with_state(
                    SharedString::from(format!("social-id-save-{wid}")),
                    t,
                    loc::t("AiUsageApiKeySave"),
                    ButtonVariant::Primary,
                    dirty,
                    cx.listener(move |this, _, _, cx| {
                        let next: String = this
                            .social_id_buffers
                            .get(wid)
                            .map(|s| s.trim().chars().take(128).collect())
                            .unwrap_or_default();
                        this.settings.youtube_channel_id.clone_from(&next);
                        let len = next.encode_utf16().count();
                        this.social_id_buffers.insert(wid, next);
                        this.social_id_selections.insert(wid, len..len);
                        this.social_test_status.remove(wid);
                        this.auto_save(cx);
                    }),
                ));

            rows.push(self.target_row(
                "SocialYoutubeChannelLabel",
                t,
                Some("\u{E77B}"),
                loc::t("SocialYoutubeChannelLabel"),
                id_controls,
            ));
        }

        if let Some(secret_focus) = self.social_secret_focus.get(wid).cloned() {
            let raw_secret = self
                .social_secret_buffers
                .get(wid)
                .map(String::as_str)
                .unwrap_or("");
            let is_focused = secret_focus.is_focused(window);
            let has_input = !raw_secret.trim().is_empty();

            let secret_display = if !raw_secret.is_empty() {
                let masked = "•".repeat(raw_secret.chars().count());
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_size(px(fonts::scaled_size(12.0)))
                            .text_color(rgba(t.text_primary))
                            .child(masked),
                    )
                    .when(is_focused, |line| {
                        line.child(crate::ui::text_input::blinking_caret(
                            SharedString::from(format!("social-secret-caret-{wid}")),
                            t.text_primary,
                            is_focused,
                        ))
                    })
            } else {
                let placeholder = if has_secret {
                    loc::t("AiUsageApiKeySaved")
                } else {
                    loc::t(secret_placeholder_key)
                };
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_size(px(fonts::scaled_size(11.5)))
                    .text_color(rgba(t.text_secondary))
                    .child(placeholder)
            };

            let focus_for_click = secret_focus.clone();
            let focus_for_keys = secret_focus.clone();
            let secret_inner = apply_focus_ring(
                div()
                    .id(SharedString::from(format!("social-secret-input-{wid}")))
                    .track_focus(&secret_focus)
                    .tab_index(0)
                    .w(px(190.0))
                    .min_w(px(140.0))
                    .max_w(px(220.0))
                    .h(px(28.0))
                    .px(px(9.0))
                    .flex()
                    .items_center()
                    .rounded(px(7.0))
                    .bg(rgba(t.surface))
                    .border_1()
                    .border_color(rgba(if is_focused {
                        t.focus_indicator
                    } else {
                        t.border
                    }))
                    .cursor_text(),
                t,
                FocusPolicy::Always,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                focus_for_click.focus(window);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if !focus_for_keys.is_focused(window) {
                    return;
                }
                if this.handle_text_field_key_down(ActiveTextField::SocialSecret(wid), event, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(secret_display);

            let secret_input = TextInput::new(secret_inner, secret_focus, cx.entity());
            let secret_controls = div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(secret_input)
                .child(button_with_state(
                    SharedString::from(format!("social-secret-save-{wid}")),
                    t,
                    loc::t("AiUsageApiKeySave"),
                    ButtonVariant::Primary,
                    has_input && !is_testing,
                    cx.listener(move |this, _, _, cx| {
                        let trimmed = this
                            .social_secret_buffers
                            .get(wid)
                            .map(|s| s.trim().to_owned())
                            .unwrap_or_default();
                        if trimmed.is_empty() {
                            return;
                        }
                        if widgets::telemetry::save_dpapi_secret(secret_key, &trimmed) {
                            this.social_secret_buffers.remove(wid);
                            this.social_secret_selections.remove(wid);
                            this.social_test_status.remove(wid);
                            notify_docks_reload();
                            let target = this.settings.youtube_channel_id.trim().to_owned();
                            if !target.is_empty() {
                                this.social_testing.insert(wid);
                                cx.notify();
                                cx.spawn(async move |this, cx| {
                                    let result = cx
                                        .background_executor()
                                        .spawn(async move {
                                            widgets::telemetry::test_social_connection(wid, &target)
                                        })
                                        .await;
                                    let _ = this.update(cx, |view, cx| {
                                        view.social_testing.remove(wid);
                                        view.social_test_status.insert(wid, result);
                                        notify_docks_reload();
                                        cx.notify();
                                    });
                                })
                                .detach();
                            } else {
                                cx.notify();
                            }
                        } else {
                            this.social_test_status
                                .insert(wid, (false, loc::t("ErrorAiUsageApiKey")));
                            cx.notify();
                        }
                    }),
                ))
                .child(button_with_state(
                    SharedString::from(format!("social-secret-clear-{wid}")),
                    t,
                    loc::t("AiUsageApiKeyClear"),
                    ButtonVariant::DangerSubtle,
                    has_secret || !raw_secret.is_empty(),
                    cx.listener(move |this, _, _, cx| {
                        widgets::telemetry::clear_dpapi_secret(secret_key);
                        this.social_secret_buffers.remove(wid);
                        this.social_secret_selections.remove(wid);
                        this.social_test_status.remove(wid);
                        notify_docks_reload();
                        cx.notify();
                    }),
                ));

            rows.push(self.target_row(
                "SocialYoutubeApiKeyLabel",
                t,
                Some("\u{E8D7}"),
                loc::t("SocialYoutubeApiKeyLabel"),
                secret_controls,
            ));
        }

        rows
    }

    /// Site Uptime drawer: URL input + Add, one Remove row per monitored endpoint.
    /// No URL is stored until it passes the shared `http(s)` endpoint validation,
    /// and the list is capped at `UPTIME_MAX_URLS` entries.
    pub(super) fn render_uptime_drawer(
        &self,
        t: &UiTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        use crate::ui::components::setting_row_desc;
        const UPTIME_URL_INPUT: &str = "uptime_url";
        let draft = self
            .text_field_ref(ActiveTextField::WidgetInput(UPTIME_URL_INPUT))
            .0
            .trim()
            .to_owned();
        let valid_draft = opentaskbar_core::settings::is_valid_uptime_url(&draft);
        let already_configured = self
            .settings
            .uptime_urls
            .iter()
            .any(|kept| kept.eq_ignore_ascii_case(&draft));
        let at_capacity =
            self.settings.uptime_urls.len() >= opentaskbar_core::settings::UPTIME_MAX_URLS;
        let can_add = valid_draft && !already_configured && !at_capacity;
        let mut rows = Vec::new();
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .child(self.render_widget_text_field(
                UPTIME_URL_INPUT,
                loc::t("UptimeAddUrl"),
                false,
                t,
                window,
                cx,
            ))
            .child(button_with_state(
                SharedString::from("uptime-add-url"),
                t,
                loc::t("UptimeAddUrl"),
                ButtonVariant::Primary,
                can_add,
                cx.listener(move |this, _, _, cx| {
                    let value = this
                        .text_field_ref(ActiveTextField::WidgetInput(UPTIME_URL_INPUT))
                        .0
                        .trim()
                        .to_owned();
                    if opentaskbar_core::settings::is_valid_uptime_url(&value)
                        && !this
                            .settings
                            .uptime_urls
                            .iter()
                            .any(|kept| kept.eq_ignore_ascii_case(&value))
                        && this.settings.uptime_urls.len()
                            < opentaskbar_core::settings::UPTIME_MAX_URLS
                    {
                        this.settings.uptime_urls.push(value);
                        this.settings.normalize_uptime_urls();
                        this.auto_save(cx);
                    }
                    this.widget_input_buffers.remove(UPTIME_URL_INPUT);
                    this.widget_input_selections.remove(UPTIME_URL_INPUT);
                    cx.notify();
                }),
            ));
        let description = loc::t(if already_configured {
            "UptimeDuplicateUrl"
        } else if at_capacity {
            "UptimeUrlsFull"
        } else if !draft.is_empty() && !valid_draft {
            "UptimeInvalidUrl"
        } else {
            "UptimeDrawerHelp"
        });
        let controls_row = setting_row_desc(
            t,
            Some("\u{E95E}"),
            loc::t("UptimeUrlLabel"),
            description,
            controls,
        );
        rows.push(
            self.mark_target("UptimeUrlLabel", t, controls_row)
                .into_any_element(),
        );
        for (index, url) in self.settings.uptime_urls.iter().enumerate() {
            let row = setting_row_desc(
                t,
                Some("\u{E7F4}"),
                url.clone(),
                loc::t("UptimeRemoveUrl"),
                button_with_state(
                    SharedString::from(format!("uptime-remove-{index}")),
                    t,
                    loc::t("UptimeRemoveUrl"),
                    ButtonVariant::DangerSubtle,
                    true,
                    cx.listener({
                        let url = url.clone();
                        move |this, _, _, cx| {
                            this.settings
                                .uptime_urls
                                .retain(|kept| !kept.eq_ignore_ascii_case(&url));
                            this.auto_save(cx);
                            cx.notify();
                        }
                    }),
                ),
            );
            rows.push(row.into_any_element());
        }
        rows
    }
}

impl SettingsView {
    /// One System Stats meter row: its switch and buttons that move it in the
    /// chip's order (the drawer lists the meters in that order).
    fn stats_meter_row(
        &self,
        meter: widgets::StatsMeter,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use widgets::StatsMeter;
        let control = self.stats_meter_control(meter, t, cx);
        match meter {
            StatsMeter::Cpu => self.target_row("Cpu", t, Some("\u{E950}"), loc::t("Cpu"), control),
            StatsMeter::CpuTemperature => self.target_row_desc(
                "CpuTemperature",
                t,
                Some("\u{E9CA}"),
                loc::t("CpuTemperature"),
                loc::t("StatsAvailabilityNote"),
                control,
            ),
            StatsMeter::Memory => {
                self.target_row("Memory", t, Some("\u{E964}"), loc::t("Memory"), control)
            }
            StatsMeter::Gpu => self.target_row("Gpu", t, Some("\u{E7F4}"), loc::t("Gpu"), control),
            StatsMeter::GpuTemperature => self.target_row_desc(
                "GpuTemperature",
                t,
                Some("\u{E9CA}"),
                loc::t("GpuTemperature"),
                loc::t("StatsAvailabilityNote"),
                control,
            ),
        }
    }

    fn stats_meter_control(
        &self,
        meter: widgets::StatsMeter,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let enabled = meter.enabled(&self.settings);
        let switch = ios_switch(
            SharedString::from(format!("sw-meter-{}", meter.id())),
            t,
            enabled,
            cx.listener(move |this, _, _, cx| {
                match meter.flag() {
                    Some(flag) => this.settings.stats_meters ^= flag,
                    None => widgets::set_setting(
                        &mut this.settings,
                        widgets::STATS_CPU_TEMPERATURE_SETTING,
                        serde_json::Value::Bool(!enabled),
                    ),
                }
                this.auto_save(cx);
            }),
        );
        let move_button = |up: bool| {
            card_button(
                SharedString::from(format!(
                    "meter-{}-{}",
                    meter.id(),
                    if up { "up" } else { "down" }
                )),
                t,
                Some(if up { "\u{E70E}" } else { "\u{E70D}" }),
                "",
                false,
                cx.listener(move |this, _, _, cx| {
                    let order =
                        widgets::moved(widgets::stats_meter_order(&this.settings), meter, up);
                    widgets::set_setting(
                        &mut this.settings,
                        widgets::STATS_METER_ORDER_SETTING,
                        widgets::order_setting_value(&order),
                    );
                    this.auto_save(cx);
                }),
            )
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(move_button(true))
            .child(move_button(false))
            .child(switch)
    }
}

/// Sets (or with `None` removes) the update script of the repository `key`.
fn set_release_update_script(view: &mut SettingsView, key: &str, path: Option<String>) {
    let setting = crate::widgets::releases_widget::RELEASE_UPDATE_SCRIPTS_SETTING;
    let mut map = widgets::setting_value(&view.settings, setting)
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    match path {
        Some(path) => {
            map.insert(key.to_owned(), serde_json::Value::String(path));
        }
        None => {
            map.remove(key);
        }
    }
    widgets::set_setting(&mut view.settings, setting, serde_json::Value::Object(map));
}
