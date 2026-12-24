use crate::*;

impl SettingsView {
    /// Kick & Twitch Drops settings: channels, sign-ins and hidden Twitch games.
    pub(crate) fn render_kick_loot_drawer(
        &self,
        t: &UiTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let key = widgets::kick_loot::KICK_LOOT_CHANNELS_SETTING;
        let current = widgets::kick_loot::channels(&self.settings);
        let placeholder = if current.is_empty() {
            loc::t("KickLootChannelsPlaceholder").to_owned()
        } else {
            current.join(", ")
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
                SharedString::from("kick-loot-save"),
                t,
                loc::t("KickLootSave"),
                ButtonVariant::Primary,
                can_save,
                cx.listener(move |this, _, _, cx| {
                    let raw = this
                        .text_field_ref(ActiveTextField::WidgetInput(key))
                        .0
                        .to_owned();
                    // The typed list replaces the old one, in the typed order.
                    let channels =
                        widgets::telemetry::kick_channels_from_value(Some(&serde_json::json!(raw)));
                    widgets::set_setting(&mut this.settings, key, serde_json::json!(channels));
                    this.widget_input_buffers.remove(key);
                    this.widget_input_selections.remove(key);
                    this.auto_save(cx);
                }),
            ))
            .child(button_with_state(
                SharedString::from("kick-loot-clear"),
                t,
                loc::t("KickLootClear"),
                ButtonVariant::Secondary,
                can_clear,
                cx.listener(move |this, _, _, cx| {
                    widgets::set_setting(&mut this.settings, key, serde_json::json!([]));
                    this.widget_input_buffers.remove(key);
                    this.widget_input_selections.remove(key);
                    this.auto_save(cx);
                }),
            ));
        let account = div()
            .flex()
            .items_center()
            .justify_end()
            .child(button_with_state(
                SharedString::from("kick-loot-login"),
                t,
                loc::t("KickLootLogin"),
                ButtonVariant::Secondary,
                true,
                cx.listener(|_, _, _, _| widgets::kick_loot::open_login()),
            ));
        let twitch_account = div()
            .flex()
            .items_center()
            .justify_end()
            .child(button_with_state(
                SharedString::from("twitch-drops-login"),
                t,
                loc::t("TwitchDropsLogin"),
                ButtonVariant::Secondary,
                true,
                cx.listener(|_, _, _, _| widgets::twitch_drops::open_login()),
            ));
        // Hidden Twitch games: one button per game shows it again.
        let hidden = widgets::twitch_drops::hidden_games();
        let mut hidden_list = div().flex().flex_wrap().items_center().gap(px(6.0));
        if hidden.is_empty() {
            hidden_list = hidden_list.child(
                div()
                    .text_color(rgba(t.text_secondary))
                    .child(loc::t("TwitchDropsNoHidden")),
            );
        } else {
            for (index, game) in hidden.iter().enumerate() {
                let game = game.clone();
                hidden_list = hidden_list.child(button_with_state(
                    SharedString::from(format!("twitch-hidden-{index}")),
                    t,
                    format!("{game}  \u{2715}"),
                    ButtonVariant::Secondary,
                    true,
                    cx.listener(move |_, _, _, cx| {
                        widgets::twitch_drops::set_game_hidden(&game, false);
                        cx.notify();
                    }),
                ));
            }
            hidden_list = hidden_list.child(button_with_state(
                SharedString::from("twitch-hidden-all"),
                t,
                loc::t("TwitchDropsShowAll"),
                ButtonVariant::Primary,
                true,
                cx.listener(|_, _, _, cx| {
                    widgets::twitch_drops::show_all_games();
                    cx.notify();
                }),
            ));
        }
        vec![
            self.setting_row(
                Some("KickLootChannels"),
                t,
                Some("\u{E7FC}"),
                loc::t("KickLootChannelsLabel"),
                Some(loc::t("SettingDescKickLootChannels").into()),
                controls,
                SettingRowLayout::Inline,
            ),
            self.setting_row(
                Some("KickLootAccount"),
                t,
                Some("\u{E77B}"),
                loc::t("KickLootAccountLabel"),
                Some(loc::t("SettingDescKickLootAccount").into()),
                account,
                SettingRowLayout::Inline,
            ),
            self.setting_row(
                Some("TwitchDropsAccount"),
                t,
                Some("\u{E77B}"),
                loc::t("TwitchDropsAccountLabel"),
                Some(loc::t("SettingDescTwitchDropsAccount").into()),
                twitch_account,
                SettingRowLayout::Inline,
            ),
            self.setting_row(
                Some("TwitchDropsHiddenGames"),
                t,
                Some("\u{ED1A}"),
                loc::t("TwitchDropsHiddenGamesLabel"),
                Some(loc::t("SettingDescTwitchDropsHiddenGames").into()),
                hidden_list,
                SettingRowLayout::Stack,
            ),
        ]
    }
}
