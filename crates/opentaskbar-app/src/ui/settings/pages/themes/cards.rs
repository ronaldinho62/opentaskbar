// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::assigning_clones, clippy::redundant_closure_for_method_calls)]
use crate::ui::settings::*;

use crate::ui::settings::pages::themes::ThemeCardSpec;

impl SettingsView {
    pub(crate) fn render_theme_card(
        &self,
        t: &UiTheme,
        spec: ThemeCardSpec,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ThemeCardSpec {
            id,
            title,
            is_built_in,
            swatches,
        } = spec;
        let active = match &id {
            None => self.settings.theme_pack.trim().is_empty(),
            Some(pack_id) => self.settings.theme_pack.eq_ignore_ascii_case(pack_id),
        };
        let card_id = id.as_deref().unwrap_or("windows-default").to_owned();
        let card_hover = t.surface_hover;

        // Actual palette samples, without a decorative mock dock or nested preview card.
        let swatch_strip = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(3.0))
            .children(
                [
                    swatches.surface,
                    swatches.card,
                    swatches.accent,
                    swatches.text,
                    swatches.border,
                ]
                .into_iter()
                .map(|color| {
                    div()
                        .size(px(14.0))
                        .rounded(px(2.0))
                        .bg(rgba(color.to_gpui()))
                        .border_1()
                        .border_color(rgba(t.border))
                }),
            );

        // Direct one-click Apply / Active control
        let apply_control: AnyElement = if active {
            div()
                .text_size(px(fonts::scaled_size(11.0)))
                .text_color(rgba(t.text_secondary))
                .child(loc::t("ThemeActive"))
                .into_any_element()
        } else {
            let apply_id = id.clone();
            let apply_title = title.clone();
            compact_card_button(
                SharedString::from(format!("theme-apply-{card_id}")),
                t,
                loc::t("ThemeApply"),
                ButtonVariant::Secondary,
                cx.listener(move |this, _, win, cx| {
                    this.open_dropdown = None;
                    let pre_action = this.settings.clone();
                    this.settings.theme_pack = apply_id.clone().unwrap_or_default();
                    if let Some(ref pid) = apply_id
                        && !theme_packs::is_built_in(pid)
                    {
                        this.custom_theme_name = apply_title.clone();
                        let len = this.custom_theme_name.encode_utf16().count();
                        this.custom_theme_name_selection = len..len;
                    } else {
                        this.custom_theme_name.clear();
                        this.custom_theme_name_selection = 0..0;
                    }
                    persist_theme_tokens(&mut this.settings, Map::new());
                    this.apply_theme_change_immediate(Some(win), &pre_action, cx);
                }),
            )
            .into_any_element()
        };

        // Compact `⋮` action menu for installed theme packs
        let menu_control: Option<AnyElement> = id.as_ref().map(|pack_id| {
            let entity = cx.entity().downgrade();
            let edit_action: DropdownSelectHandler = {
                let entity = entity.clone();
                let pid = pack_id.clone();
                let display_title = title.clone();
                std::rc::Rc::new(move |win, app| {
                    let _ = entity.update(app, |this, cx| {
                        this.open_dropdown = None;
                        if is_built_in {
                            let clone_name = loc::t_fmt("ThemeNewEditableName", &[&display_title]);
                            match theme_packs::create_theme_named(&clone_name, None, Some(&pid)) {
                                Ok(cloned) => {
                                    let pre_action = this.settings.clone();
                                    this.settings.theme_pack = cloned.id.clone();
                                    this.custom_theme_name = cloned.display_name().to_owned();
                                    let len = this.custom_theme_name.encode_utf16().count();
                                    this.custom_theme_name_selection = len..len;
                                    this.theme_status = loc::t("ThemePackCreated");
                                    this.apply_theme_change_immediate(Some(win), &pre_action, cx);
                                }
                                Err(err) => {
                                    this.theme_status = loc::t_fmt(
                                        "ThemeCreationFailed",
                                        &[&localize_theme_error(&err)],
                                    );
                                    cx.notify();
                                }
                            }
                        } else {
                            let pre_action = this.settings.clone();
                            this.settings.theme_pack = pid.clone();
                            this.custom_theme_name = display_title.clone();
                            let len = this.custom_theme_name.encode_utf16().count();
                            this.custom_theme_name_selection = len..len;
                            this.apply_theme_change_immediate(Some(win), &pre_action, cx);
                        }
                        this.custom_theme_name_focus.focus(win);
                    });
                })
            };
            let duplicate_action: DropdownSelectHandler = {
                let entity = entity.clone();
                let pid = pack_id.clone();
                std::rc::Rc::new(move |_win, app| {
                    let _ = entity.update(app, |this, cx| {
                        this.open_dropdown = None;
                        this.theme_status = match theme_packs::create_theme(Some(&pid)) {
                            Ok(_) => loc::t("ThemePackDuplicated"),
                            Err(err) => {
                                loc::t_fmt("ThemeCreationFailed", &[&localize_theme_error(&err)])
                            }
                        };
                        cx.notify();
                    });
                })
            };
            let export_action: DropdownSelectHandler = {
                let entity = entity.clone();
                let pid = pack_id.clone();
                std::rc::Rc::new(move |_win, app| {
                    let _ = entity.update(app, |this, cx| {
                        this.open_dropdown = None;
                        this.export_theme(&pid, cx);
                    });
                })
            };
            let mut options = vec![
                DropdownOption {
                    label: SharedString::from(loc::t("Edit")),
                    flag_path: None,
                    glyph: Some("\u{E70F}"),
                    selected: false,
                    on_select: edit_action,
                },
                DropdownOption {
                    label: SharedString::from(loc::t("ThemePackDuplicate")),
                    flag_path: None,
                    glyph: Some("\u{E8C8}"),
                    selected: false,
                    on_select: duplicate_action,
                },
                DropdownOption {
                    label: SharedString::from(loc::t("ThemePackExport")),
                    flag_path: None,
                    glyph: Some("\u{EDE1}"),
                    selected: false,
                    on_select: export_action,
                },
            ];
            if !is_built_in {
                let pid = pack_id.clone();
                let display_title = title.clone();
                let delete_action: DropdownSelectHandler = std::rc::Rc::new(move |_win, app| {
                    let _ = entity.update(app, |this, cx| {
                        this.open_dropdown = None;
                        // Deleting a theme pack is immediate and irreversible
                        // (for the active theme its scoped save included), so
                        // confirm first; No is the default button. The window
                        // is not needed here: the next render re-syncs glass.
                        let title_text = loc::t("ThemePackDeleteConfirmTitle");
                        let message =
                            loc::t_fmt("ThemePackDeleteConfirmMessage", &[&display_title]);
                        let pid = pid.clone();
                        run_modal_then(
                            cx,
                            move || prompt::confirm_replace(&title_text, &message),
                            move |this, confirmed, cx| {
                                if confirmed {
                                    this.delete_theme(&pid, None, cx);
                                }
                            },
                        );
                        cx.notify();
                    });
                });
                options.push(DropdownOption {
                    label: SharedString::from(loc::t("ThemePackDelete")),
                    flag_path: None,
                    glyph: Some("\u{E74D}"),
                    selected: false,
                    on_select: delete_action,
                });
            }
            self.make_icon_action_menu(format!("theme-actions-{pack_id}"), t, options, cx)
                .into_any_element()
        });

        div()
            .id(SharedString::from(format!("theme-card-{card_id}")))
            .w_full()
            .min_w_0()
            .px(px(16.0))
            .py(px(11.0))
            .border_b_1()
            .border_color(rgba(t.separator))
            .hover(move |style| style.bg(rgba(card_hover)))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(16.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(150.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(fonts::scaled_size(13.0)))
                            .font_weight(if active {
                                gpui::FontWeight::SEMIBOLD
                            } else {
                                gpui::FontWeight::NORMAL
                            })
                            .text_color(rgba(t.text_primary))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(fonts::scaled_size(11.0)))
                            .text_color(rgba(t.text_secondary))
                            .child(loc::t(if is_built_in {
                                "ThemeBuiltInBadge"
                            } else {
                                "ThemeCustomBadge"
                            })),
                    ),
            )
            .child(swatch_strip)
            .child(
                div()
                    .min_w(px(100.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(apply_control)
                    .when_some(menu_control, |row, menu| row.child(menu)),
            )
            .into_any_element()
    }
}
