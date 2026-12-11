use crate::ui::settings::fork_compat::{setting_row, setting_row_desc};
use crate::ui::settings::*;
use crate::widgets::telemetry;

const WID: &str = telemetry::YT_STUDIO_ID;

impl SettingsView {
    /// YT Studio settings: the user's Google OAuth client, the Google sign-in and the
    /// optional Kick channel.
    pub(crate) fn render_yt_studio_drawer(
        &self,
        t: &UiTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let has_client = telemetry::yt_studio_has_client();
        let signed_in = telemetry::yt_studio_signed_in();
        let busy = self.social_testing.contains(WID);
        let mut rows: Vec<AnyElement> = Vec::new();

        // Sign-in status and actions.
        let status = if signed_in {
            loc::t("SocialStatusConnected")
        } else {
            loc::t("YtStudioSignInNeeded")
        };
        let mut status_controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .child(badge(t, status, signed_in));
        if signed_in {
            status_controls = status_controls.child(button(
                "ytstudio-sign-out",
                t,
                loc::t("YtStudioSignOut"),
                ButtonVariant::Secondary,
                cx.listener(|this, _, _, cx| {
                    telemetry::yt_studio_sign_out();
                    this.social_test_status.remove(WID);
                    notify_docks_reload();
                    cx.notify();
                }),
            ));
        } else {
            status_controls = status_controls.child(button_with_state(
                "ytstudio-sign-in",
                t,
                loc::t("YtStudioSignIn"),
                ButtonVariant::Primary,
                has_client && !busy,
                cx.listener(|this, _, _, cx| {
                    if this.social_testing.contains(WID) {
                        return;
                    }
                    this.social_testing.insert(WID);
                    this.social_test_status
                        .insert(WID, (true, loc::t("YtStudioSignInBrowser")));
                    cx.notify();
                    let done_page = loc::t("YtStudioSignedInPage");
                    cx.spawn(async move |this, cx| {
                        let result = cx
                            .background_executor()
                            .spawn(async move {
                                telemetry::yt_studio_sign_in(
                                    |url| pins::launch(url.to_owned()),
                                    &done_page,
                                )
                            })
                            .await;
                        let _ = this.update(cx, |view, cx| {
                            view.social_testing.remove(WID);
                            let message = match result {
                                Ok(()) => (true, loc::t("YtStudioSignedIn")),
                                Err(err) => (false, loc::t(err.status_key())),
                            };
                            view.social_test_status.insert(WID, message);
                            notify_docks_reload();
                            cx.notify();
                        });
                    })
                    .detach();
                }),
            ));
        }
        rows.push(
            setting_row(
                t,
                Some("\u{E77B}"),
                loc::t("WidgetDetailStatus"),
                status_controls,
            )
            .into_any_element(),
        );
        if let Some((ok, msg)) = self.social_test_status.get(WID) {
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

        // OAuth client ID and secret, kept in DPAPI only.
        for (key, label, desc, masked, icon) in [
            (
                telemetry::YT_STUDIO_CLIENT_ID_KEY,
                "YtStudioClientId",
                "YtStudioClientIdDesc",
                false,
                "\u{E8D7}",
            ),
            (
                telemetry::YT_STUDIO_CLIENT_SECRET_KEY,
                "YtStudioClientSecret",
                "YtStudioClientSecretDesc",
                true,
                "\u{E8D7}",
            ),
        ] {
            let saved = telemetry::has_dpapi_secret(key);
            let placeholder = if saved {
                loc::t("AiUsageApiKeySaved")
            } else {
                loc::t(label)
            };
            let can_save = !self
                .text_field_ref(ActiveTextField::WidgetInput(key))
                .0
                .trim()
                .is_empty();
            let controls = div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(self.render_widget_text_field(key, placeholder, masked, t, window, cx))
                .child(button_with_state(
                    SharedString::from(format!("ytstudio-save-{key}")),
                    t,
                    loc::t("AiUsageApiKeySave"),
                    ButtonVariant::Primary,
                    can_save,
                    cx.listener(move |this, _, _, cx| {
                        let value = this
                            .text_field_ref(ActiveTextField::WidgetInput(key))
                            .0
                            .trim()
                            .to_owned();
                        if value.is_empty() {
                            return;
                        }
                        let ok = telemetry::save_dpapi_secret(key, &value);
                        this.widget_input_buffers.remove(key);
                        this.widget_input_selections.remove(key);
                        if !ok {
                            this.social_test_status
                                .insert(WID, (false, loc::t("ErrorAiUsageApiKey")));
                        }
                        notify_docks_reload();
                        cx.notify();
                    }),
                ));
            rows.push(self.target_row_desc(
                label,
                t,
                Some(icon),
                loc::t(label),
                loc::t(desc),
                controls,
            ));
        }

        // Top content rows: open YouTube, or expand their details in the flyout.
        rows.push(
            setting_row_desc(
                t,
                Some("\u{E71B}"),
                loc::t("YtStudioOpenLinks"),
                loc::t("YtStudioOpenLinksDesc"),
                self.extra_bool_switch(
                    "sw-ytstudio-open-links",
                    t,
                    telemetry::YT_STUDIO_OPEN_LINKS_SETTING,
                    false,
                    cx,
                ),
            )
            .into_any_element(),
        );

        // Optional own Kick channel.
        let kick_now = crate::widgets::yt_studio_kick_slug(&self.settings);
        let kick_placeholder = if kick_now.is_empty() {
            loc::t("YtStudioKickPlaceholder")
        } else {
            kick_now.clone()
        };
        let can_save_kick = !self
            .text_field_ref(ActiveTextField::WidgetInput(
                telemetry::YT_STUDIO_KICK_SETTING,
            ))
            .0
            .trim()
            .is_empty();
        let kick_controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .child(self.render_widget_text_field(
                telemetry::YT_STUDIO_KICK_SETTING,
                kick_placeholder,
                false,
                t,
                window,
                cx,
            ))
            .child(button_with_state(
                "ytstudio-kick-save",
                t,
                loc::t("KickSave"),
                ButtonVariant::Primary,
                can_save_kick,
                cx.listener(|this, _, _, cx| {
                    let raw = this
                        .text_field_ref(ActiveTextField::WidgetInput(
                            telemetry::YT_STUDIO_KICK_SETTING,
                        ))
                        .0
                        .to_owned();
                    let slug = telemetry::normalize_kick_channel(&raw).unwrap_or_default();
                    crate::widgets::set_setting(
                        &mut this.settings,
                        telemetry::YT_STUDIO_KICK_SETTING,
                        serde_json::json!(slug),
                    );
                    this.widget_input_buffers
                        .remove(telemetry::YT_STUDIO_KICK_SETTING);
                    this.widget_input_selections
                        .remove(telemetry::YT_STUDIO_KICK_SETTING);
                    this.auto_save(cx);
                }),
            ))
            .child(button_with_state(
                "ytstudio-kick-clear",
                t,
                loc::t("KickClear"),
                ButtonVariant::Secondary,
                !kick_now.is_empty(),
                cx.listener(|this, _, _, cx| {
                    crate::widgets::set_setting(
                        &mut this.settings,
                        telemetry::YT_STUDIO_KICK_SETTING,
                        serde_json::json!(""),
                    );
                    this.auto_save(cx);
                }),
            ));
        rows.push(self.target_row_desc(
            "YtStudioKick",
            t,
            Some("\u{E7C4}"),
            loc::t("YtStudioKick"),
            loc::t("YtStudioKickDesc"),
            kick_controls,
        ));

        // Setup steps for the Google OAuth client.
        rows.push(
            setting_row_desc(
                t,
                Some("\u{E946}"),
                loc::t("YtStudioSetupTitle"),
                loc::t("YtStudioSetupSteps"),
                button(
                    "ytstudio-open-console",
                    t,
                    loc::t("YtStudioOpenConsole"),
                    ButtonVariant::Secondary,
                    cx.listener(|_, _, _, _| {
                        pins::launch(
                            "https://console.cloud.google.com/apis/credentials".to_owned(),
                        );
                    }),
                ),
            )
            .into_any_element(),
        );
        rows
    }
}
