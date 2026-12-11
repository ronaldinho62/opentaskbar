// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::redundant_closure_for_method_calls, clippy::unreadable_literal)]
use std::path::PathBuf;

use crate::ui::settings::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CustomWidgetAction {
    OpenFolder,
    Edit,
    Remove,
}

impl CustomWidgetAction {
    const ALL: [Self; 3] = [Self::OpenFolder, Self::Edit, Self::Remove];

    fn suffix(self) -> &'static str {
        match self {
            Self::OpenFolder => "wfolder",
            Self::Edit => "wedit",
            Self::Remove => "wremove",
        }
    }

    fn log_name(self) -> &'static str {
        match self {
            Self::OpenFolder => "open folder",
            Self::Edit => "open editor",
            Self::Remove => "remove folder",
        }
    }

    fn label(self) -> String {
        match self {
            Self::OpenFolder => loc::t("OpenFolder"),
            Self::Edit => loc::t("Edit"),
            Self::Remove => loc::t("WidgetRemove"),
        }
    }

    fn button_variant(self) -> ButtonVariant {
        match self {
            Self::OpenFolder | Self::Edit => ButtonVariant::Secondary,
            Self::Remove => ButtonVariant::DangerSubtle,
        }
    }

    fn error_message(self) -> String {
        match self {
            Self::OpenFolder => loc::t("ErrorWidgetOpenFolder"),
            Self::Edit => loc::t("ErrorWidgetOpenEditor"),
            Self::Remove => loc::t("ErrorWidgetRemove"),
        }
    }

    fn target_path(self, dir: &Path) -> PathBuf {
        match self {
            Self::Edit => dir.join("widget.json"),
            Self::OpenFolder | Self::Remove => dir.to_path_buf(),
        }
    }
}

/// Drops cached custom-widget action errors for widgets that were removed externally
/// or replaced with a different manifest under the same ID.
pub(crate) fn prune_stale_custom_widget_errors(
    errors: &mut HashMap<&'static str, (Option<String>, String)>,
    mut current_hash: impl FnMut(&str) -> Option<String>,
) {
    errors.retain(|wid, (recorded_hash, _)| {
        current_hash(wid).is_some_and(|live| recorded_hash.as_deref() == Some(live.as_str()))
    });
}

#[allow(clippy::too_many_arguments)]
fn run_custom_widget_action_with<FOpen, FEdit, FRemove, FReload>(
    wid: &'static str,
    action: CustomWidgetAction,
    widget_dir: Option<PathBuf>,
    manifest_hash: Option<String>,
    errors: &mut HashMap<&'static str, (Option<String>, String)>,
    open_folder: FOpen,
    open_editor: FEdit,
    remove_dir: FRemove,
    reload_widgets: FReload,
) -> bool
where
    FOpen: FnOnce(&Path) -> std::io::Result<()>,
    FEdit: FnOnce(&Path) -> std::io::Result<()>,
    FRemove: FnOnce(&Path) -> std::io::Result<()>,
    FReload: FnOnce(),
{
    let Some(dir) = widget_dir else {
        opentaskbar_core::log::warn(format!(
            "Custom widget '{}' {} failed: widget directory could not be resolved.",
            wid,
            action.log_name()
        ));
        errors.insert(wid, (manifest_hash, action.error_message()));
        return false;
    };
    let target = action.target_path(&dir);
    let result = match action {
        CustomWidgetAction::OpenFolder => {
            if !target.is_dir() {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "widget folder does not exist",
                ))
            } else {
                open_folder(&target)
            }
        }
        CustomWidgetAction::Edit => {
            if !target.is_file() {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "widget.json does not exist",
                ))
            } else {
                open_editor(&target)
            }
        }
        CustomWidgetAction::Remove => remove_dir(&target),
    };
    match result {
        Ok(()) => {
            errors.remove(wid);
            if action == CustomWidgetAction::Remove {
                reload_widgets();
            }
            true
        }
        Err(err) => {
            opentaskbar_core::log::warn(format!(
                "Custom widget '{}' {} failed for '{}': {err}",
                wid,
                action.log_name(),
                target.display()
            ));
            errors.insert(wid, (manifest_hash, action.error_message()));
            false
        }
    }
}

fn spawn_command_checked(program: &str, path: &Path) -> std::io::Result<()> {
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(|_| ())
}

impl SettingsView {
    pub(crate) fn widget_summary(&self, id: &str) -> Option<String> {
        match id {
            "worldclock" => {
                let codes: Vec<&str> = widgets::telemetry::tracked_world_cities(&self.settings)
                    .into_iter()
                    .take(5)
                    .map(|c| c.code)
                    .collect();
                Some(codes.join(" · "))
            }
            "awake" => Some(format!(
                "{} · {}",
                widgets::awake::duration_label(u64::from(self.settings.awake_default_minutes)),
                loc::t(if self.settings.awake_keep_display {
                    "AwakeKeepDisplay"
                } else {
                    "AwakeSystemOnly"
                })
            )),
            "calendar" => Some(
                if widgets::telemetry::has_dpapi_secret(
                    widgets::telemetry::CALENDAR_ICS_URL_SECRET_KEY,
                ) {
                    loc::t("CalendarUrlSaved")
                } else if !self.settings.calendar_ics_path.trim().is_empty() {
                    std::path::Path::new(self.settings.calendar_ics_path.trim())
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map_or_else(
                            || self.settings.calendar_ics_path.trim().to_owned(),
                            str::to_owned,
                        )
                } else {
                    loc::t("CalendarConfigure")
                },
            ),
            "prayer" => Some(if self.settings.prayer_city.is_empty() {
                loc::t("PrayerChooseCity")
            } else {
                self.settings.prayer_city.clone()
            }),
            "markets" => {
                let sym =
                    widgets::telemetry::MarketSymbol::parse(&self.settings.markets_primary_symbol);
                Some(sym.display_ticker().to_owned())
            }
            "clock" => Some(format!(
                "{} · {}",
                short_clock_format_label(&loc::t(if self.settings.clock_24_hour {
                    "ClockFormat24Hour"
                } else {
                    "ClockFormat12Hour"
                })),
                match self.settings.clock_date_layout {
                    ClockDateLayout::Beside | ClockDateLayout::Unknown =>
                        loc::t("ClockDateLayoutBeside"),
                    ClockDateLayout::DateFirst => loc::t("ClockDateLayoutDateFirst"),
                    ClockDateLayout::Below => loc::t("ClockDateLayoutBelow"),
                }
            )),
            "weather" => {
                let city = self
                    .settings
                    .weather_city
                    .split(", ")
                    .next()
                    .filter(|s| !s.is_empty());
                let Some(city) = city else {
                    return Some(loc::t("WeatherCityHint"));
                };
                let unit = match self.settings.weather_unit {
                    TemperatureUnit::Celsius | TemperatureUnit::Unknown => "°C",
                    TemperatureUnit::Fahrenheit => "°F",
                };
                Some(loc::t_fmt("WeatherCityWithUnit", &[city, unit]))
            }
            "stats" => {
                let celsius = self.settings.weather_unit == TemperatureUnit::Celsius;
                let parts: Vec<String> = widgets::stats_meter_order(&self.settings)
                    .into_iter()
                    .filter(|meter| meter.enabled(&self.settings))
                    .map(|meter| match meter {
                        widgets::StatsMeter::Cpu => "CPU".to_owned(),
                        // CPU temperature has no label of its own on the chip either.
                        widgets::StatsMeter::CpuTemperature => format!(
                            "{} {}",
                            loc::t("StatsCpuShort"),
                            if celsius { "°C" } else { "°F" }
                        ),
                        widgets::StatsMeter::Memory => "RAM".to_owned(),
                        widgets::StatsMeter::Gpu => "GPU".to_owned(),
                        widgets::StatsMeter::GpuTemperature => loc::t(if celsius {
                            "GpuCelsius"
                        } else {
                            "GpuFahrenheit"
                        }),
                    })
                    .collect();
                Some(if parts.is_empty() {
                    "—".to_owned()
                } else {
                    parts.join(" · ")
                })
            }
            "bluetoothbattery" => Some(if self.settings.wireless_battery_low_threshold == 0 {
                loc::t("WirelessBatteryAlertOff")
            } else {
                format!("≤ {}%", self.settings.wireless_battery_low_threshold)
            }),
            "brightness" => self
                .settings
                .brightness_unison()
                .then(|| loc::t("BrightnessLinked")),
            id if id.starts_with("aiusage_") => {
                let probe = self.cached_ai_auth_probe(id);
                Some(if probe.env_override {
                    loc::t("AiUsageEnvActive")
                } else if probe.has_token {
                    loc::t("AiUsageAccountConnected")
                } else {
                    loc::t("AiUsageAccountSignInRequired")
                })
            }
            id if widgets::telemetry::analytics_provider_meta(id).is_some() => {
                let has_key = widgets::telemetry::analytics_has_api_key(id);
                if id == "dev_plausible" {
                    let site = widgets::telemetry::plausible_site_id(&self.settings);
                    Some(match (has_key, site.is_empty()) {
                        (true, false) => format!("{site} · {}", loc::t("AnalyticsStatusConnected")),
                        (true, true) => loc::t("AnalyticsSiteMissing"),
                        (false, false) => format!("{site} · {}", loc::t("AnalyticsApiKeyMissing")),
                        (false, true) => loc::t("AnalyticsApiKeyMissing"),
                    })
                } else {
                    Some(if has_key {
                        loc::t("AnalyticsStatusConnected")
                    } else {
                        loc::t("AnalyticsApiKeyMissing")
                    })
                }
            }
            "yt_studio" => Some(if widgets::telemetry::yt_studio_signed_in() {
                loc::t("SocialStatusConnected")
            } else {
                loc::t("SocialStatusConfigure")
            }),
            "social_youtube" => {
                let channel = self.settings.youtube_channel_id.trim();
                let has_key = widgets::telemetry::has_dpapi_secret(
                    widgets::telemetry::SOCIAL_YOUTUBE_SECRET_KEY,
                );
                Some(if !channel.is_empty() && has_key {
                    channel.to_owned()
                } else {
                    loc::t("SocialStatusConfigure")
                })
            }
            "social_twitch" | "social_kick" | "social_instagram" | "social_x" => {
                let raw = match id {
                    "social_twitch" => self.settings.social_twitch_handle.as_str(),
                    "social_kick" => self.settings.social_kick_handle.as_str(),
                    "social_instagram" => self.settings.social_instagram_handle.as_str(),
                    "social_x" => self.settings.social_x_handle.as_str(),
                    _ => "",
                };
                let handle = widgets::telemetry::format_social_handle(raw);
                Some(if handle.is_empty() {
                    loc::t("SocialStatusConfigure")
                } else {
                    handle
                })
            }
            _ => None,
        }
    }

    pub(crate) fn render_widget_card(
        &self,
        w: &'static widgets::WidgetDescriptor,
        t: &UiTheme,
        is_dark: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wid = w.id;
        let enabled = self.settings.is_widget_enabled(wid);
        let available = widgets::registry::hardware_install_allowed(wid);
        let has_inline = widget_has_card_drawer(wid);
        let is_expanded = has_inline && self.expanded_widget == Some(wid);
        let is_collapsing = has_inline && self.collapsing_widget == Some(wid);
        // Keep the full-width expanded layout while the drawer animates closed so the grid
        // slot and header do not jump out from under the user.
        let expanded = is_expanded || is_collapsing;
        let card_animation = has_inline
            .then(|| self.widget_card_animations.get(wid).copied())
            .flatten();
        let border_col = t.border;
        let card_hover = if expanded { t.surface } else { t.surface_hover };
        let target_id = format!("widget-{wid}");
        let highlighted = self.highlight_row.as_deref() == Some(target_id.as_str());
        let anchor = if highlighted {
            self.scroll_anchor.clone()
        } else {
            None
        };
        let summary = if available {
            self.widget_summary(wid)
        } else {
            Some(loc::t("WidgetUnavailable"))
        };

        let cfg_button = if has_inline {
            Some(card_button(
                SharedString::from(format!("wcfg-{wid}")),
                t,
                Some(if is_expanded { "\u{E70E}" } else { "\u{E713}" }),
                if is_expanded {
                    loc::t("Close")
                } else {
                    loc::t("Settings")
                },
                is_expanded,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_dropdown = None;
                    if this.expanded_widget != Some(wid) {
                        match wid {
                            "weather" => this.ensure_weather_cities_loaded(cx),
                            "prayer" => this.ensure_prayer_cities_loaded(cx),
                            _ => {}
                        }
                    }
                    this.toggle_widget_card(wid, cx);
                    cx.notify();
                }),
            ))
        } else {
            None
        };

        let custom_actions = if widgets::custom_widgets::is_custom(wid) {
            let approved = widgets::custom_widgets::is_approved(wid, &self.settings);
            let mut row = div().flex().flex_wrap().items_center().gap(px(spacing::MD));
            if !approved {
                row = row.child(compact_card_button(
                    SharedString::from(format!("wapprove-{wid}")),
                    t,
                    loc::t("WidgetApprove"),
                    ButtonVariant::Primary,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        widgets::custom_widgets::approve(&mut this.settings, wid);
                        this.auto_save(cx);
                    }),
                ));
            }
            for action in CustomWidgetAction::ALL {
                let suffix = action.suffix();
                row = row.child(compact_card_button(
                    SharedString::from(format!("{suffix}-{wid}")),
                    t,
                    action.label(),
                    action.button_variant(),
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let succeeded = run_custom_widget_action_with(
                            wid,
                            action,
                            widgets::custom_widgets::widget_dir(wid),
                            widgets::custom_widgets::manifest_hash(wid),
                            &mut this.custom_widget_errors,
                            |path| spawn_command_checked("explorer.exe", path),
                            |path| spawn_command_checked("notepad.exe", path),
                            |path| std::fs::remove_dir_all(path),
                            || {
                                let _ = widgets::custom_widgets::reload();
                            },
                        );
                        if succeeded
                            && action == CustomWidgetAction::Remove
                            && this.widget_card_open_id() == Some(wid)
                        {
                            this.expanded_widget = None;
                            this.collapsing_widget = None;
                            this.widget_card_animations.remove(wid);
                            this.widget_card_animation_start.remove(wid);
                            this.widget_card_drawer_heights.remove(wid);
                        }
                        cx.notify();
                    }),
                ));
            }
            Some(row)
        } else {
            None
        };

        let icon_button = if widgets::custom_widgets::is_custom(wid) {
            Some(card_button(
                SharedString::from(format!("wicon-{wid}")),
                t,
                Some("\u{E91B}"),
                loc::t("ThemeSectionIcons"),
                false,
                cx.listener(move |_this, _, _, cx| {
                    cx.stop_propagation();
                    // The icon picker is a blocking Win32 modal: defer it so its message pump
                    // never runs under the `AppCell` borrow this click listener holds.
                    run_modal_then(
                        cx,
                        move || {
                            crate::ui::prompt::open_file(
                                &loc::t("ChooseWidgetIcon"),
                                &loc::t("WidgetIconFilterName"),
                                "*.png",
                            )
                        },
                        move |this, picked, cx| {
                            let Some(path) = picked else {
                                return;
                            };
                            let mut overrides =
                                widgets::setting_value(&this.settings, "CustomWidgetIcons")
                                    .and_then(|v| v.as_object().cloned())
                                    .unwrap_or_default();
                            overrides
                                .insert(wid.to_owned(), serde_json::json!(path.to_string_lossy()));
                            widgets::set_setting(
                                &mut this.settings,
                                "CustomWidgetIcons",
                                serde_json::Value::Object(overrides),
                            );
                            this.auto_save(cx);
                        },
                    );
                }),
            ))
        } else {
            None
        };

        let enable_switch = self.bool_switch(
            SharedString::from(format!("wsw-{wid}")),
            t,
            BoolSwitchBinding::Custom {
                checked: enabled,
                on_toggle: std::rc::Rc::new(move |this, _win, cx| {
                    let next = !this.settings.is_widget_enabled(wid);
                    if next && !widgets::registry::hardware_install_allowed(wid) {
                        return;
                    }
                    if !next {
                        this.settings.set_widget_enabled(wid, false);
                        this.auto_save(cx);
                        return;
                    }
                    // AI providers with a local CLI sign-in ask for consent
                    // first; declining leaves the widget off and asks again on
                    // the next activation attempt.
                    this.with_ai_local_consent(wid, cx, move |this, cx| {
                        if this.settings.focus_mode && wid != "clock" && wid != "focus" {
                            this.settings.focus_mode = false;
                        }
                        this.settings.set_widget_enabled(wid, true);
                        this.auto_save(cx);
                        if widget_has_card_drawer(wid) && this.expanded_widget != Some(wid) {
                            this.toggle_widget_card(wid, cx);
                        }
                    });
                }),
            },
            cx,
        );

        // Only render a live sample while its settings are open. The widget list stays compact.
        let preview_box = expanded.then(|| {
            div()
                .h(px(56.0))
                .px(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .when(expanded, |b| b.min_w(px(260.0)).flex_shrink_0())
                .when(!expanded, |b| b.w_full())
                .child(self.render_widget_preview(wid, t, is_dark))
        });

        let mut meta = div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(widget_card::TEXT_GAP))
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w_0()
                    .child(widget_card_icon(wid, &self.settings, t, is_dark))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(fonts::scaled_size(widget_card::TITLE_SIZE)))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(t.text_primary))
                            .child(widgets::widget_name(w.id)),
                    ),
            );
        if let Some(sub) = summary {
            meta = meta.child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(fonts::scaled_size(widget_card::DESCRIPTION_SIZE)))
                    .text_color(rgba(t.text_secondary))
                    .child(sub),
            );
        }
        if widgets::custom_widgets::is_custom(wid) {
            let action_error = self
                .custom_widget_errors
                .get(wid)
                .map(|(_, msg)| msg.clone());
            let is_action_error = action_error.is_some();
            let status = action_error.or_else(|| {
                if !widgets::custom_widgets::is_approved(wid, &self.settings) {
                    Some(loc::t("ApprovalRequired"))
                } else {
                    widgets::custom_widgets::error(wid)
                }
            });
            if let Some(status) = status {
                meta = meta.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(fonts::scaled_size(widget_card::STATUS_SIZE)))
                        .text_color(rgba(if is_action_error {
                            t.destructive
                        } else {
                            t.text_secondary
                        }))
                        .child(status),
                );
            }
        }

        // Keep custom widget management actions in a wrapped secondary row so they never
        // compress the title or shift the Settings/toggle rail out of column alignment.
        let custom_bar = (custom_actions.is_some() || icon_button.is_some()).then(|| {
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(spacing::MD))
                .when_some(custom_actions, |bar, actions| bar.child(actions))
                .when_some(icon_button, |bar, btn| bar.child(btn))
        });

        // Only flex-grow horizontally when laid out beside the preview in the expanded header;
        // inside the vertical collapsed `head` column, `.flex_1()` would collapse `flex-basis`
        // height to 0 and cause cards to overlap subsequent rows.
        let footer = div()
            .when(expanded, |f| f.flex_1())
            .when(!expanded, |f| f.w_full())
            .min_w_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::LG))
            .child(meta)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(widget_card::ACTION_GAP))
                    .flex_shrink_0()
                    .when_some(cfg_button, |row, b| row.child(b))
                    .child(if available || enabled {
                        enable_switch.into_any_element()
                    } else {
                        div()
                            .opacity(DISABLED_OPACITY)
                            .child(enable_switch)
                            .into_any_element()
                    }),
            );

        let head = if expanded {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(spacing::LG))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(14.0))
                        .children(preview_box)
                        .child(footer),
                )
                .children(custom_bar)
        } else {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(spacing::LG))
                .child(footer)
                .children(custom_bar)
        };

        let mut card = div()
            .when(expanded, |c| c.w_full().flex_shrink_0())
            .when(!expanded, |c| {
                // Collapsed cards fill their equal-width grid slot, match sibling row height
                // via `h_full()`, keep a consistent minimum height for 1-line vs 2-line cards,
                // and center their header vertically without `flex_1()` collapsing height.
                c.w_full()
                    .h_full()
                    .min_w_0()
                    .min_h(px(widget_card::MIN_HEIGHT))
                    .justify_center()
            })
            .flex()
            .flex_col()
            .gap(px(widget_card::GAP))
            .p(px(widget_card::PADDING))
            .rounded(px(widget_card::RADIUS))
            .bg(rgba(t.surface))
            .border_1()
            .border_color(rgba(border_col))
            .hover(move |s| s.bg(rgba(card_hover)))
            .child(head);

        if expanded {
            let rows = self.render_widget_inline_settings(wid, t, window, cx);
            let mut content = div()
                .w_full()
                .pt(px(spacing::LG))
                .border_t_1()
                .border_color(rgba(t.separator))
                .flex()
                .flex_col();
            let count = rows.len();
            for (idx, row) in rows.into_iter().enumerate() {
                content = content.child(row);
                if idx + 1 < count {
                    content =
                        content.child(div().h(px(1.0)).mx(px(spacing::LG)).bg(rgba(t.separator)));
                }
            }
            // Measure the natural drawer height once so subsequent expand/collapse can
            // interpolate it. The callback schedules one update only when the height
            // actually changed, so an archived drawer does not keep requesting frames.
            let entity = cx.entity().downgrade();
            let content = content.on_children_prepainted(move |bounds, window, _| {
                let mut top = f32::INFINITY;
                let mut bottom = f32::NEG_INFINITY;
                for child in bounds {
                    top = top.min(f32::from(child.origin.y));
                    bottom = bottom.max(f32::from(child.origin.y + child.size.height));
                }
                let height = bottom - top + spacing::LG + 1.0;
                if !height.is_finite() || height <= 0.0 {
                    return;
                }
                let entity = entity.clone();
                window.on_next_frame(move |_, cx| {
                    let _ = entity.update(cx, |view, cx| {
                        let changed = view
                            .widget_card_drawer_heights
                            .get(wid)
                            .is_none_or(|current| (current - height).abs() > 0.5);
                        if changed {
                            view.widget_card_drawer_heights.insert(wid, height);
                            cx.notify();
                        }
                    });
                });
            });
            let measured = self.widget_card_drawer_heights.get(wid).copied();
            let animation_from = self
                .widget_card_animation_start
                .get(wid)
                .map_or(0.0, |(_, _, from)| *from);
            let drawer = div().w_full().overflow_hidden().child(content);
            let drawer = if let Some(generation) = card_animation {
                let ms = settings_transition_ms(false);
                let target = if is_collapsing { 0.0 } else { 1.0 };
                drawer
                    .with_animation(
                        SharedString::from(format!("wcard-anim-{wid}-{generation}")),
                        Animation::new(Duration::from_millis(u64::from(ms)))
                            .with_easing(gpui::ease_in_out),
                        move |element, delta| {
                            let progress =
                                widget_card_animation_progress(animation_from, target, delta);
                            match measured {
                                Some(height) => element.h(px(height * progress)).opacity(progress),
                                None => element.opacity(progress),
                            }
                        },
                    )
                    .into_any_element()
            } else {
                drawer.into_any_element()
            };
            card = card.child(drawer);
        }

        let card = if highlighted {
            card.bg(rgba(t.surface_hover))
                .border_color(rgba(t.line_strong))
        } else {
            card
        };

        card.id(SharedString::from(format!("wcard-{wid}")))
            .anchor_scroll(anchor)
            .into_any_element()
    }
}

#[cfg(test)]
mod custom_widget_action_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn make_temp_widget_dir(tag: &str, with_manifest: bool) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ot_custom_widget_action_{tag}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp widget dir");
        if with_manifest {
            std::fs::write(dir.join("widget.json"), r#"{"id":"demo"}"#)
                .expect("write temp widget.json");
        }
        dir
    }

    #[test]
    fn open_folder_success_clears_previous_error() {
        let dir = make_temp_widget_dir("open_ok", true);
        let mut errors = HashMap::from([(
            "custom_demo",
            (Some("hash-v1".to_owned()), "stale".to_owned()),
        )]);
        let mut opened = None;
        let ok = run_custom_widget_action_with(
            "custom_demo",
            CustomWidgetAction::OpenFolder,
            Some(dir.clone()),
            Some("hash-v1".to_owned()),
            &mut errors,
            |p| {
                opened = Some(p.to_path_buf());
                Ok(())
            },
            |_| unreachable!("edit must not run"),
            |_| unreachable!("remove must not run"),
            || unreachable!("reload must not run"),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ok);
        assert_eq!(opened, Some(dir));
        assert!(!errors.contains_key("custom_demo"));
    }

    #[test]
    fn open_folder_spawn_failure_records_localized_error() {
        let dir = make_temp_widget_dir("open_err", true);
        let mut errors = HashMap::new();
        let ok = run_custom_widget_action_with(
            "custom_demo",
            CustomWidgetAction::OpenFolder,
            Some(dir.clone()),
            Some("hash-v1".to_owned()),
            &mut errors,
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "blocked",
                ))
            },
            |_| unreachable!("edit must not run"),
            |_| unreachable!("remove must not run"),
            || unreachable!("reload must not run"),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!ok);
        assert_eq!(
            errors.get("custom_demo").map(|(_, msg)| msg.as_str()),
            Some(loc::t("ErrorWidgetOpenFolder").as_str())
        );
    }

    #[test]
    fn open_folder_missing_dir_fails_without_spawning() {
        let missing = std::env::temp_dir().join(format!(
            "ot_custom_widget_missing_folder_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&missing);
        let mut errors = HashMap::new();
        let ok = run_custom_widget_action_with(
            "custom_demo",
            CustomWidgetAction::OpenFolder,
            Some(missing),
            Some("hash-v1".to_owned()),
            &mut errors,
            |_| unreachable!("explorer must not spawn for missing dir"),
            |_| unreachable!("edit must not run"),
            |_| unreachable!("remove must not run"),
            || unreachable!("reload must not run"),
        );
        assert!(!ok);
        assert_eq!(
            errors.get("custom_demo").map(|(_, msg)| msg.as_str()),
            Some(loc::t("ErrorWidgetOpenFolder").as_str())
        );
    }

    #[test]
    fn edit_success_targets_widget_json_and_clears_previous_error() {
        let dir = make_temp_widget_dir("edit_ok", true);
        let mut errors = HashMap::from([(
            "custom_demo",
            (Some("hash-v1".to_owned()), "stale".to_owned()),
        )]);
        let mut edited = None;
        let ok = run_custom_widget_action_with(
            "custom_demo",
            CustomWidgetAction::Edit,
            Some(dir.clone()),
            Some("hash-v1".to_owned()),
            &mut errors,
            |_| unreachable!("open must not run"),
            |p| {
                edited = Some(p.to_path_buf());
                Ok(())
            },
            |_| unreachable!("remove must not run"),
            || unreachable!("reload must not run"),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ok);
        assert_eq!(edited, Some(dir.join("widget.json")));
        assert!(!errors.contains_key("custom_demo"));
    }

    #[test]
    fn edit_missing_manifest_fails_without_spawning() {
        let dir = make_temp_widget_dir("edit_missing_json", false);
        let mut errors = HashMap::new();
        let ok = run_custom_widget_action_with(
            "custom_demo",
            CustomWidgetAction::Edit,
            Some(dir.clone()),
            Some("hash-v1".to_owned()),
            &mut errors,
            |_| unreachable!("open must not run"),
            |_| unreachable!("editor must not spawn when widget.json is missing"),
            |_| unreachable!("remove must not run"),
            || unreachable!("reload must not run"),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!ok);
        assert_eq!(
            errors.get("custom_demo").map(|(_, msg)| msg.as_str()),
            Some(loc::t("ErrorWidgetOpenEditor").as_str())
        );
    }

    #[test]
    fn edit_spawn_failure_records_localized_error() {
        let dir = make_temp_widget_dir("edit_err", true);
        let mut errors = HashMap::new();
        let ok = run_custom_widget_action_with(
            "custom_demo",
            CustomWidgetAction::Edit,
            Some(dir.clone()),
            Some("hash-v1".to_owned()),
            &mut errors,
            |_| unreachable!("open must not run"),
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "no notepad",
                ))
            },
            |_| unreachable!("remove must not run"),
            || unreachable!("reload must not run"),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!ok);
        assert_eq!(
            errors.get("custom_demo").map(|(_, msg)| msg.as_str()),
            Some(loc::t("ErrorWidgetOpenEditor").as_str())
        );
    }

    #[test]
    fn remove_success_reloads_widgets_and_clears_error() {
        let dir = make_temp_widget_dir("remove_ok", true);
        let mut errors = HashMap::from([(
            "custom_demo",
            (Some("hash-v1".to_owned()), "stale".to_owned()),
        )]);
        let reloads = AtomicUsize::new(0);
        let ok = run_custom_widget_action_with(
            "custom_demo",
            CustomWidgetAction::Remove,
            Some(dir.clone()),
            Some("hash-v1".to_owned()),
            &mut errors,
            |_| unreachable!("open must not run"),
            |_| unreachable!("edit must not run"),
            |path| std::fs::remove_dir_all(path),
            || {
                reloads.fetch_add(1, Ordering::Relaxed);
            },
        );
        assert!(ok);
        assert!(!dir.exists());
        assert_eq!(reloads.load(Ordering::Relaxed), 1);
        assert!(!errors.contains_key("custom_demo"));
    }

    #[test]
    fn remove_failure_does_not_reload_widgets_and_records_localized_error() {
        let dir = make_temp_widget_dir("remove_err", true);
        let mut errors = HashMap::new();
        let reloads = AtomicUsize::new(0);
        let ok = run_custom_widget_action_with(
            "custom_demo",
            CustomWidgetAction::Remove,
            Some(dir.clone()),
            Some("hash-v1".to_owned()),
            &mut errors,
            |_| unreachable!("open must not run"),
            |_| unreachable!("edit must not run"),
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "file locked",
                ))
            },
            || {
                reloads.fetch_add(1, Ordering::Relaxed);
            },
        );
        let still_exists = dir.exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!ok);
        assert!(still_exists);
        assert_eq!(reloads.load(Ordering::Relaxed), 0);
        assert_eq!(
            errors.get("custom_demo").map(|(_, msg)| msg.as_str()),
            Some(loc::t("ErrorWidgetRemove").as_str())
        );
    }

    #[test]
    fn missing_widget_dir_records_error_without_invoking_handlers_or_reload() {
        for action in CustomWidgetAction::ALL {
            let mut errors = HashMap::new();
            let ok = run_custom_widget_action_with(
                "custom_demo",
                action,
                None,
                None,
                &mut errors,
                |_| unreachable!("open must not run"),
                |_| unreachable!("edit must not run"),
                |_| unreachable!("remove must not run"),
                || unreachable!("reload must not run"),
            );
            assert!(!ok);
            assert_eq!(
                errors.get("custom_demo").map(|(_, msg)| msg.as_str()),
                Some(action.error_message().as_str())
            );
        }
    }

    /// Source-order contract for the AI local-credential consent gate:
    /// enabling an AI widget from its card switch or its placement dropdown
    /// must ask for consent before the widget is enabled, and declining
    /// (the helper's `if accepted` branch) must not enable anything.
    #[test]
    fn ai_widget_activation_asks_for_consent_before_enabling() {
        let card = include_str!("card.rs");
        let enable_gate = card
            .find("with_ai_local_consent(wid, cx")
            .expect("card switch must route activation through the consent gate");
        let enable = card
            .find("set_widget_enabled(wid, true)")
            .expect("card switch must enable the widget after consent");
        assert!(
            enable_gate < enable,
            "consent must be requested before the widget is enabled"
        );
        let disable = card
            .find("set_widget_enabled(wid, false)")
            .expect("disabling must stay ungated");
        assert!(
            disable < enable_gate,
            "the disable path must not go through the consent dialog"
        );

        let drawer = include_str!("drawer.rs");
        let placement_gate = drawer
            .find("with_ai_local_consent(wid, cx")
            .expect("placement dropdown must route activation through the consent gate");
        assert!(
            drawer[placement_gate..].contains("apply_widget_island_placement("),
            "the placement must be applied only inside the consent-approved callback"
        );

        let helpers = include_str!("../model/helpers.rs");
        let accepted = helpers
            .find("if accepted {")
            .expect("the consent helper must branch on the dialog answer");
        let record = helpers[accepted..]
            .find("record_ai_local_consent(&mut this.settings, wid)")
            .map(|offset| accepted + offset)
            .expect("accepting must record the consent");
        let then = helpers[accepted..]
            .find("then(this, cx);")
            .map(|offset| accepted + offset)
            .expect("the gated action must run after acceptance");
        assert!(record < then, "consent is recorded before the action runs");
    }

    #[test]
    fn prune_removes_error_when_widget_is_removed_externally() {
        let mut errors = HashMap::from([
            (
                "custom_removed",
                (Some("hash-v1".to_owned()), loc::t("ErrorWidgetRemove")),
            ),
            (
                "custom_kept",
                (
                    Some("hash-keep".to_owned()),
                    loc::t("ErrorWidgetOpenFolder"),
                ),
            ),
        ]);
        prune_stale_custom_widget_errors(&mut errors, |wid| match wid {
            "custom_kept" => Some("hash-keep".to_owned()),
            _ => None,
        });
        assert!(!errors.contains_key("custom_removed"));
        assert!(errors.contains_key("custom_kept"));
    }

    #[test]
    fn prune_removes_error_when_widget_id_is_recreated_with_new_manifest_hash() {
        let mut errors = HashMap::from([(
            "custom_demo",
            (Some("hash-v1".to_owned()), loc::t("ErrorWidgetRemove")),
        )]);
        prune_stale_custom_widget_errors(&mut errors, |_| Some("hash-v2".to_owned()));
        assert!(!errors.contains_key("custom_demo"));
    }

    #[test]
    fn prune_retains_error_while_same_widget_instance_is_present() {
        let mut errors = HashMap::from([(
            "custom_demo",
            (Some("hash-v1".to_owned()), loc::t("ErrorWidgetOpenEditor")),
        )]);
        prune_stale_custom_widget_errors(&mut errors, |_| Some("hash-v1".to_owned()));
        assert_eq!(
            errors.get("custom_demo").map(|(_, msg)| msg.as_str()),
            Some(loc::t("ErrorWidgetOpenEditor").as_str())
        );
    }
}
