use crate::ui::settings::*;

impl SettingsView {
    fn render_github_activity_token_row(
        &self,
        t: &UiTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let secret_key = widgets::telemetry::GITHUB_ACTIVITY_TOKEN_SECRET;
        let is_saved = widgets::telemetry::has_dpapi_secret(secret_key);
        let raw_buf = self.github_activity_secret_buffer.as_str();
        let has_input = !raw_buf.trim().is_empty();
        let settings_writable = self.settings_unreadable.is_none();
        let focus_handle = self.github_activity_secret_focus.clone();
        let is_focused = focus_handle.is_focused(window);
        let input_display = if raw_buf.is_empty() {
            let placeholder = if is_saved {
                loc::t("GitHubActivityTokenStored")
            } else {
                loc::t("GitHubActivityTokenPlaceholder")
            };
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_size(px(fonts::scaled_size(11.5)))
                .text_color(rgba(t.text_secondary))
                .child(placeholder)
        } else {
            let masked = "•".repeat(raw_buf.chars().count());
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
                    line.child(
                        div()
                            .flex_shrink_0()
                            .w(px(1.0))
                            .h(px(13.0))
                            .bg(rgba(t.text_primary)),
                    )
                })
        };
        let focus_for_click = focus_handle.clone();
        let focus_for_keys = focus_handle.clone();
        let secret_input = TextInput::new(
            div()
                .id("github-activity-token-input")
                .track_focus(&focus_handle)
                .tab_index(0)
                .w(px(212.0))
                .min_w(px(140.0))
                .max_w(px(260.0))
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
                .cursor_text()
                .on_click(cx.listener(move |_, _, window, cx| {
                    focus_for_click.focus(window);
                    cx.notify();
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if focus_for_keys.is_focused(window)
                        && this.handle_text_field_key_down(
                            ActiveTextField::GitHubActivitySecret,
                            event,
                            cx,
                        )
                    {
                        cx.stop_propagation();
                    }
                }))
                .child(input_display),
            focus_handle,
            cx.entity(),
        );
        let key_controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .child(secret_input)
            .child(button_with_state(
                "github-activity-token-save",
                t,
                loc::t("GitHubActivityConnectButton"),
                ButtonVariant::Primary,
                has_input && settings_writable,
                cx.listener(move |this, _, _, cx| {
                    if this.settings_unreadable.is_some() {
                        return;
                    }
                    let secret = this.github_activity_secret_buffer.trim().to_owned();
                    if secret.is_empty() {
                        return;
                    }
                    if secret.len() > 4096 || secret.chars().any(char::is_control) {
                        this.github_activity_key_status =
                            Some(loc::t("GitHubActivityTokenTooLong"));
                        cx.notify();
                        return;
                    }
                    let had_saved_key = widgets::telemetry::has_dpapi_secret(secret_key);
                    let previous_key = widgets::telemetry::read_dpapi_secret(secret_key);
                    if had_saved_key && previous_key.is_none() {
                        this.github_activity_key_status = Some(loc::t("ErrorAiUsageApiKey"));
                        cx.notify();
                        return;
                    }
                    if !widgets::telemetry::save_dpapi_secret(secret_key, &secret) {
                        this.github_activity_key_status = Some(loc::t("ErrorAiUsageApiKey"));
                        cx.notify();
                        return;
                    }
                    let pre_action = this.settings.clone();
                    this.settings.mark_github_activity_credentials_changed();
                    this.save_immediately_scoped(&pre_action, cx);
                    if this.save_error.is_some() {
                        match previous_key.as_deref() {
                            Some(previous) => {
                                widgets::telemetry::save_dpapi_secret(secret_key, previous);
                            }
                            None => {
                                widgets::telemetry::clear_dpapi_secret(secret_key);
                            }
                        }
                        this.github_activity_key_status = Some(loc::t("ErrorAiUsageApiKey"));
                        cx.notify();
                        return;
                    }
                    this.github_activity_secret_buffer.clear();
                    this.github_activity_secret_selection = 0..0;
                    this.github_activity_key_status = Some(loc::t("GitHubActivityTokenStored"));
                    cx.notify();
                }),
            ))
            .child(button_with_state(
                "github-activity-token-clear",
                t,
                loc::t("AiUsageApiKeyClear"),
                ButtonVariant::Secondary,
                (is_saved && settings_writable) || has_input,
                cx.listener(move |this, _, _, cx| {
                    if this.settings_unreadable.is_some()
                        && widgets::telemetry::has_dpapi_secret(secret_key)
                    {
                        return;
                    }
                    if widgets::telemetry::has_dpapi_secret(secret_key) {
                        let Some(previous_key) = widgets::telemetry::read_dpapi_secret(secret_key)
                        else {
                            this.github_activity_key_status = Some(loc::t("ErrorAiUsageApiKey"));
                            cx.notify();
                            return;
                        };
                        if !widgets::telemetry::clear_dpapi_secret(secret_key) {
                            this.github_activity_key_status = Some(loc::t("ErrorAiUsageApiKey"));
                            cx.notify();
                            return;
                        }
                        let pre_action = this.settings.clone();
                        this.settings.mark_github_activity_credentials_changed();
                        this.save_immediately_scoped(&pre_action, cx);
                        if this.save_error.is_some() {
                            widgets::telemetry::save_dpapi_secret(secret_key, &previous_key);
                            this.github_activity_key_status = Some(loc::t("ErrorAiUsageApiKey"));
                            cx.notify();
                            return;
                        }
                    }
                    if !widgets::telemetry::has_dpapi_secret(secret_key) {
                        this.github_activity_secret_buffer.clear();
                        this.github_activity_secret_selection = 0..0;
                        this.github_activity_key_status =
                            Some(loc::t("GitHubActivityDisconnected"));
                        cx.notify();
                    }
                }),
            ));
        let description = self
            .github_activity_key_status
            .clone()
            .unwrap_or_else(|| loc::t("GitHubActivityTokenDescription"));
        self.setting_row(
            None,
            t,
            Some("\u{E8D7}"),
            loc::t("GitHubActivityAccount"),
            Some(description.into()),
            key_controls,
            SettingRowLayout::Inline,
        )
        .into_any_element()
    }

    pub(crate) fn render_github_activity_drawer(
        &self,
        t: &UiTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let repository = self.settings.github_activity_repository();
        let repository_label = if repository.is_empty() {
            loc::t("GitHubActivityChooseRepository")
        } else {
            repository.clone()
        };
        let repository_description = self
            .github_activity_repository_status
            .clone()
            .unwrap_or_else(|| {
                if repository.is_empty() {
                    loc::t("GitHubActivityRepositoryDescription")
                } else {
                    loc::t_fmt("GitHubActivityRepositorySelected", &[&repository])
                }
            });
        let repository_button = button(
            "github-activity-repository-picker",
            t,
            repository_label,
            ButtonVariant::Secondary,
            cx.listener(|this, _, _, cx| {
                let current = this.settings.github_activity_repository();
                let title = loc::t("GitHubActivityRepository");
                let hint = loc::t("GitHubActivityRepositoryDescription");
                let is_dark = this.is_dark();
                run_modal_then(
                    cx,
                    move || prompt::ask_name(0, is_dark, &title, &hint, &current),
                    |this, entered, cx| {
                        let Some(entered) = entered else {
                            return;
                        };
                        let Some(repository) = settings::normalized_github_repository(&entered)
                        else {
                            this.github_activity_repository_status =
                                Some(loc::t("GitHubActivityInvalidRepository"));
                            cx.notify();
                            return;
                        };
                        this.settings.set_github_activity_repository(repository);
                        this.github_activity_repository_status = None;
                        this.auto_save(cx);
                    },
                );
            }),
        );
        let refresh_options = [5_u32, 15, 30, 60]
            .into_iter()
            .map(|minutes| (loc::t_fmt("MinutesShort", &[&minutes.to_string()]), minutes))
            .collect();

        vec![
            self.setting_row(
                None,
                t,
                Some("\u{E8B7}"),
                loc::t("GitHubActivityRepository"),
                Some(repository_description.into()),
                repository_button,
                SettingRowLayout::Inline,
            )
            .into_any_element(),
            self.render_github_activity_token_row(t, window, cx),
            self.setting_row(
                None,
                t,
                Some("\u{E895}"),
                loc::t("GitHubActivityRefresh"),
                Some(loc::t("GitHubActivityRefreshDescription").into()),
                self.enum_dropdown(
                    "github-activity-refresh",
                    t,
                    refresh_options,
                    self.settings.github_activity_refresh_minutes(),
                    |this, minutes, cx| {
                        this.settings.set_github_activity_refresh_minutes(minutes);
                        this.auto_save(cx);
                    },
                    cx,
                ),
                SettingRowLayout::Inline,
            )
            .into_any_element(),
            self.setting_row(
                Some("GitHubActivityReviewAlerts"),
                t,
                Some("\u{E7F4}"),
                loc::t("GitHubActivityReviewAlerts"),
                Some(loc::t("GitHubActivityReviewAlertsDescription").into()),
                self.bool_switch(
                    "github-activity-review-alerts",
                    t,
                    BoolSwitchBinding::Custom {
                        checked: self.settings.github_activity_review_alerts(),
                        on_toggle: std::rc::Rc::new(|this, _win, cx| {
                            let enabled = !this.settings.github_activity_review_alerts();
                            this.settings.set_github_activity_review_alerts(enabled);
                            this.auto_save(cx);
                        }),
                    },
                    cx,
                ),
                SettingRowLayout::Inline,
            ),
        ]
    }
}
