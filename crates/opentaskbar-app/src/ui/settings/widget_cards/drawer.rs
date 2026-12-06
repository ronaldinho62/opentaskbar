// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or, clippy::redundant_closure_for_method_calls)]
use crate::ui::components::setting_row;
use crate::ui::settings::*;

impl SettingsView {
    /// Shared Dynamic Island placement dropdown used by both widget drawers and the Displays page.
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
        let choices =
            widget_placement_choices(&self.display_monitors, &self.display_friendly_names);
        let place_opts: Vec<DropdownOption> = choices
            .into_iter()
            .map(|(target, label)| {
                let selected = match (&current_placement, &target) {
                    (None, None) => true,
                    (Some(cur), Some(tgt)) => cur.eq_ignore_ascii_case(tgt),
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

    pub(crate) fn render_widget_shared_drawer_rows(
        &self,
        wid: &'static str,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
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

        rows.push(
            setting_row_desc(
                t,
                Some("\u{E8A1}"),
                loc::t("DynamicIslandWidgetLocation"),
                loc::t("SettingDescDynamicIslandWidgetLocation"),
                self.render_widget_placement_dropdown(format!("w-di-place-{wid}"), wid, t, cx),
            )
            .into_any_element(),
        );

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
            "prayer" => self.render_prayer_picker(t, cx),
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
                    "DateStyleDayShort",
                    t,
                    Some("\u{E787}"),
                    loc::t("DateStyleDayShort"),
                    ios_switch(
                        "sw-weekday",
                        t,
                        self.settings.date_style == ClockDateStyle::DayAndShortDate,
                        cx.listener(|this, _, _, cx| {
                            this.settings.date_style =
                                if this.settings.date_style == ClockDateStyle::DayAndShortDate {
                                    ClockDateStyle::ShortDateOnly
                                } else {
                                    ClockDateStyle::DayAndShortDate
                                };
                            this.auto_save(cx);
                        }),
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
                self.target_row(
                    "NetSpeedTestServer",
                    t,
                    Some("\u{EC4A}"),
                    loc::t("NetSpeedTestServer"),
                    self.speedtest_server_dropdown(t, cx),
                ),
            ],
            "storage" => vec![self.target_row(
                "StorageCompactMode",
                t,
                Some("\u{EDA2}"),
                loc::t("StorageCompactMode"),
                self.widget_bool_switch("sw-storage-compact", t, "StorageCompactMode", cx),
            )],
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

                vec![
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
                    )
                    .into_any_element(),
                    disabled_hint(
                        SharedString::from("hint-drawer-1"),
                        t,
                        !adaptive_on || !animated_on,
                        if !adaptive_on {
                            loc::t_fmt(
                                "DisabledReasonEnableAbove",
                                &[&loc::t("MediaAdaptiveBackground")],
                            )
                        } else {
                            loc::t_fmt(
                                "DisabledReasonEnableAbove",
                                &[&loc::t("MediaAnimatedGradient")],
                            )
                        },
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
                    )
                    .into_any_element(),
                    disabled_hint(
                        SharedString::from("hint-drawer-3"),
                        t,
                        !adaptive_on || !animated_on,
                        if !adaptive_on {
                            loc::t_fmt(
                                "DisabledReasonEnableAbove",
                                &[&loc::t("MediaAdaptiveBackground")],
                            )
                        } else {
                            loc::t_fmt(
                                "DisabledReasonEnableAbove",
                                &[&loc::t("MediaAnimatedGradient")],
                            )
                        },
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
                ]
            }
            "quicksettings" => vec![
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
                setting_row_desc(
                    t,
                    Some("\u{E767}"),
                    loc::t("QuickSettingsWheelVolume"),
                    loc::t("QuickSettingsWheelVolumeDescription"),
                    self.extra_bool_switch(
                        "sw-quick-wheel-volume",
                        t,
                        widgets::QUICK_SETTINGS_WHEEL_VOLUME_SETTING,
                        false,
                        cx,
                    ),
                )
                .into_any_element(),
            ],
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
}

impl SettingsView {
    /// NetSpeed test server picker: automatic (lowest ping), Cloudflare, then
    /// the public LibreSpeed servers, fetched the first time the picker opens.
    fn speedtest_server_dropdown(&self, t: &UiTheme, cx: &mut Context<Self>) -> gpui::Div {
        const ID: &str = "netspeed-test-server";
        let current = widgets::SpeedTestChoice::from_setting(
            widgets::setting_value(&self.settings, widgets::NET_SPEED_TEST_SERVER_SETTING).as_ref(),
        );
        let ranked = &self.speedtest_servers;
        let fetched: Vec<widgets::SpeedTestServer> =
            ranked.iter().map(|entry| entry.server.clone()).collect();
        let choices = widgets::speedtest::server_choices(&current, &fetched);
        let entity = cx.entity().downgrade();
        let options = choices
            .into_iter()
            .map(|choice| {
                let entity = entity.clone();
                DropdownOption {
                    label: SharedString::from(choice.label_with_ping(ranked)),
                    flag_path: None,
                    glyph: None,
                    selected: choice == current,
                    on_select: std::rc::Rc::new(move |_win, app| {
                        let _ = entity.update(app, |this, cx| {
                            this.open_dropdown = None;
                            widgets::set_setting(
                                &mut this.settings,
                                widgets::NET_SPEED_TEST_SERVER_SETTING,
                                choice.setting_value(),
                            );
                            this.auto_save(cx);
                        });
                    }),
                }
            })
            .collect();
        let entity = cx.entity().downgrade();
        dropdown(
            ID,
            t,
            self.open_dropdown.as_deref() == Some(ID),
            options,
            move |_win, app| {
                let _ = entity.update(app, |this, cx| {
                    if this.open_dropdown.as_deref() == Some(ID) {
                        this.open_dropdown = None;
                    } else {
                        this.open_dropdown = Some(ID.to_owned());
                        this.load_speedtest_servers(cx);
                    }
                    cx.notify();
                });
            },
        )
    }

    fn load_speedtest_servers(&mut self, cx: &mut Context<Self>) {
        if self.speedtest_servers_loading || !self.speedtest_servers.is_empty() {
            return;
        }
        self.speedtest_servers_loading = true;
        cx.spawn(async move |this, cx| {
            let servers = cx
                .background_executor()
                .spawn(async { widgets::speedtest::fetch_ranked_servers() })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.speedtest_servers_loading = false;
                view.speedtest_servers = servers;
                cx.notify();
            });
        })
        .detach();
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
