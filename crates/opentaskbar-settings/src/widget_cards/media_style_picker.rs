//! Appearance radio group with real previews and title-width control for the Media widget
//! modal.

use std::rc::Rc;

use super::appearance_pickers::AppearanceOption;
use crate::components::DisabledReasons;
use crate::*;
use opentaskbar_core::settings::{MediaChipStyle, MediaTitleWidth};

impl SettingsView {
    /// Renders the Appearance section (the shared picker with real offscreen-rendered
    /// Media chip previews) plus the Title Width setting row.
    pub(crate) fn render_media_appearance_controls(
        &self,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let selected_style = self.settings.media_chip_style();

        let active_index = MediaChipStyle::ALL
            .iter()
            .position(|&style| style == selected_style)
            .unwrap_or(0);
        let options = MediaChipStyle::ALL
            .into_iter()
            .map(|style| AppearanceOption {
                key: style.title_locale_key(),
                title: loc::t(style.title_locale_key()).to_owned(),
                description: loc::t(style.description_locale_key()).to_owned(),
                preview: self.render_media_style_preview(style),
            })
            .collect();
        let on_select = Rc::new(cx.listener(|this, index: &usize, _, cx| {
            let Some(&style) = MediaChipStyle::ALL.get(*index) else {
                return;
            };
            if this.settings.media_chip_style() != style {
                this.settings.set_media_chip_style(style);
                this.auto_save(cx);
                cx.notify();
            }
        }));
        let picker = self.render_appearance_options(
            loc::t("MediaAppearance").to_owned(),
            options,
            active_index,
            true,
            on_select,
            t,
            cx,
        );

        let appearance_block = div()
            .w_full()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgba(t.border))
            .child(self.setting_row(
                Some("MediaAppearance"),
                t,
                Some("\u{E790}"),
                loc::t("MediaAppearance"),
                None,
                picker,
                SettingRowLayout::Stack,
            ))
            .into_any_element();

        let width_supported = !matches!(
            selected_style,
            MediaChipStyle::Original | MediaChipStyle::CompactControls
        );
        let current_width = self.settings.media_title_width();
        let width_options = MediaTitleWidth::ALL
            .into_iter()
            .map(|preset| {
                let entity = cx.entity().downgrade();
                DropdownOption {
                    label: SharedString::from(loc::t(preset.locale_key())),
                    flag_path: None,
                    glyph: None,
                    selected: preset == current_width,
                    on_select: std::rc::Rc::new(move |_win, app| {
                        let _ = entity.update(app, |this, cx| {
                            this.open_dropdown = None;
                            if this.settings.media_title_width() != preset {
                                this.settings.set_media_title_width(preset);
                                this.auto_save(cx);
                            }
                        });
                    }),
                }
            })
            .collect();

        let title_width_row = disabled_hint_with_state(
            SharedString::from("hint-media-title-width"),
            t,
            !width_supported,
            DisabledReasons::from_reasons(
                (!width_supported).then(|| loc::t("MediaTitleWidthDisabledReason")),
            ),
            |enabled, cx| {
                self.setting_row(
                    Some("MediaTitleWidth"),
                    t,
                    Some("\u{E8D2}"),
                    loc::t("MediaTitleWidth"),
                    Some(loc::t("MediaTitleWidthDescription").into()),
                    self.make_dropdown_labeled_with_state(
                        "dd-media-title-width",
                        loc::t(current_width.locale_key()),
                        t,
                        enabled,
                        width_options,
                        cx,
                    ),
                    SettingRowLayout::Inline,
                )
            },
            self.disabled_hint_state(),
            cx,
        )
        .into_any_element();

        vec![appearance_block, title_width_row]
    }
}

impl SettingsView {
    /// Media sources the widget can ignore: the players Windows listed last plus the ones
    /// already hidden, each with a switch that hides it from the chip and the flyout.
    pub(crate) fn render_hidden_media_sources_row(
        &self,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hidden = self.settings.media_excluded_sources();
        let hidden_count = hidden.len();
        let mut sources = hidden;
        for id in widgets::telemetry::list_media_source_ids() {
            if !sources.iter().any(|known| known.eq_ignore_ascii_case(&id)) {
                sources.push(id);
            }
        }
        let description = if sources.is_empty() {
            "MediaHiddenSourcesEmpty"
        } else {
            "MediaHiddenSourcesDescription"
        };
        let mut list = div().w_full().flex().flex_col().gap(px(spacing::MD));
        for (index, id) in sources.into_iter().enumerate() {
            let name = SharedString::from(widgets::media_ext::friendly_source_app_name(&id));
            let is_hidden = index < hidden_count;
            let toggle = crate::a11y::name_scope(
                name.clone(),
                self.bool_switch_with_state(
                    SharedString::from(format!("media-hidden-source-{index}")),
                    t,
                    true,
                    BoolSwitchBinding::Custom {
                        checked: is_hidden,
                        on_toggle: Rc::new(move |this, _, cx| {
                            this.settings.set_media_source_excluded(&id, !is_hidden);
                            this.auto_save(cx);
                            cx.notify();
                        }),
                    },
                    cx,
                ),
            );
            list = list.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(name)
                    .child(toggle),
            );
        }
        self.setting_row(
            None,
            t,
            Some("\u{ED1A}"),
            loc::t("MediaHiddenSources"),
            Some(loc::t(description).into()),
            list,
            SettingRowLayout::Stack,
        )
    }
}
