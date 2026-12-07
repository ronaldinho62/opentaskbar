// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::assigning_clones, clippy::map_unwrap_or)]
use crate::ui::settings::*;

impl SettingsView {
    pub(crate) fn save_studio_custom_theme(
        &mut self,
        update_existing: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let active_id = self.settings.theme_pack.trim().to_owned();
        let target_id =
            if update_existing && !active_id.is_empty() && !theme_packs::is_built_in(&active_id) {
                Some(active_id.as_str())
            } else {
                None
            };
        let raw_name = self.custom_theme_name.trim().to_owned();
        let display_name = if !raw_name.is_empty() {
            raw_name
        } else if let Some(id) = target_id {
            theme_packs::ThemePack::load(&Self::themes_root().join(id))
                .map(|p| p.display_name().to_owned())
                .unwrap_or_else(|_| id.to_owned())
        } else {
            loc::t("ThemePackNewDefault")
        };

        let mut widgets = if !active_id.is_empty() {
            theme_packs::ThemePack::load(&Self::themes_root().join(&active_id))
                .ok()
                .and_then(|pack| pack.widgets)
                .unwrap_or_default()
        } else {
            WidgetPackManifest::default()
        };
        widgets.name = Some(format!(
            "{} {}",
            display_name,
            loc::t("ThemeWidgetPackSuffix")
        ));

        let is_dark = self.is_dark();
        let theme_layer = if is_dark {
            &mut widgets.dark
        } else {
            &mut widgets.light
        };
        if let Some(overrides) = self
            .settings
            .extra
            .get("ThemeTokens")
            .and_then(Value::as_object)
        {
            for (k, v) in overrides {
                theme_layer.insert(k.clone(), v.clone());
            }
        }

        let manifest = ThemePackManifest {
            name: Some(display_name.clone()),
            author: None,
            description: None,
            preserve_original_icons: true,
        };
        match theme_packs::save_custom_theme(&Self::themes_root(), target_id, &manifest, &widgets) {
            Ok(saved) => {
                self.settings.theme_pack = saved.id.clone();
                self.custom_theme_name = saved.display_name().to_owned();
                let len = self.custom_theme_name.encode_utf16().count();
                self.custom_theme_name_selection = len..len;
                persist_theme_tokens(&mut self.settings, Map::new());
                self.theme_status = loc::t("ThemeSavedMessage");
                self.apply_theme_change(Some(window), true, cx);
            }
            Err(err) => {
                self.theme_status = loc::t_fmt("ThemeSaveFailed", &[&localize_theme_error(&err)]);
                cx.notify();
            }
        }
    }

    pub(crate) fn render_theme_studio(
        &self,
        t: &UiTheme,
        is_dark: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body: Vec<AnyElement> = Vec::new();
        body.push(
            self.mark_target(
                "ThemeStudio",
                t,
                div()
                    .w_full()
                    .px(px(16.0))
                    .pt(px(12.0))
                    .pb(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(fonts::scaled_size(12.0)))
                            .text_color(rgba(t.text_secondary))
                            .child(loc::t("ThemeStudioSubtitle")),
                    ),
            )
            .into_any_element(),
        );

        // 8 One-Click Material & Look Presets
        let presets: [(&str, &str, &str); 8] = [
            ("liquid_glass", "ThemePresetLiquidGlass", "\u{EB42}"),
            ("frosted_acrylic", "ThemePresetFrostedAcrylic", "\u{E706}"),
            ("dark_mica", "ThemePresetDarkMica", "\u{E708}"),
            ("oled_black", "ThemePresetOledBlack", "\u{E793}"),
            ("solid_flat", "ThemePresetSolidFlat", "\u{E81E}"),
            ("minimal", "ThemePresetMinimal", "\u{E738}"),
            ("vibrant", "ThemePresetVibrant", "\u{E790}"),
            ("high_contrast", "ThemePresetHighContrast", "\u{E793}"),
        ];
        let mut preset_wrap = div().w_full().flex().flex_wrap().gap(px(6.0));
        for (preset_id, label_key, _glyph) in presets {
            let pid: &'static str = preset_id;
            let hover_bg = t.surface_hover;
            let hover_bd = t.accent;
            preset_wrap = preset_wrap.child(
                apply_focus_ring(
                    div()
                        .id(SharedString::from(format!("theme-preset-{preset_id}")))
                        .tab_index(0)
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .bg(rgba(t.surface_muted))
                        .border_1()
                        .border_color(rgba(t.border))
                        .flex()
                        .items_center()
                        .gap(px(6.0)),
                    t,
                    FocusPolicy::FocusVisible,
                )
                .cursor_pointer()
                .hover(move |s| s.bg(rgba(hover_bg)).border_color(rgba(hover_bd)))
                .active(|s| s.opacity(0.86))
                .on_click(cx.listener(move |this, _, win, cx| {
                    this.apply_theme_preset(pid, win, cx);
                }))
                .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, win, cx| {
                    if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                        this.apply_theme_preset(pid, win, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    div()
                        .text_size(px(fonts::scaled_size(11.5)))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgba(t.text_primary))
                        .child(loc::t(label_key)),
                ),
            );
        }
        body.push(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(10.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(fonts::scaled_size(12.0)))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgba(t.text_secondary))
                        .child(loc::t("ThemeMaterialPresets")),
                )
                .child(preset_wrap)
                .into_any_element(),
        );

        // 10 Curated Accent Swatch Pills
        let mono_hex = if is_dark { "#FFE4E4E7" } else { "#FF27272A" };
        let accents: [(&str, &str); 10] = [
            ("aurora", "#FF38BDF8"),
            ("mauve", "#FFCBA6F7"),
            ("nord", "#FF88C0D0"),
            ("gruvbox", "#FFFABD2F"),
            ("solarized", "#FF2AA198"),
            ("tokyo", "#FF7AA2F7"),
            ("emerald", "#FF10B981"),
            ("rose", "#FFF43F5E"),
            ("coral", "#FFF97316"),
            ("mono", mono_hex),
        ];
        let mut swatch_bar = div()
            .w_full()
            .min_h(px(24.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(7.0));
        let active_accent_u32 = t.accent;
        for (slug, hex) in accents {
            let color_u32 = parse_hex_color(hex).unwrap_or(t.accent);
            let is_selected = (color_u32 & 0xFFFF_FF00) == (active_accent_u32 & 0xFFFF_FF00);
            let check_ink = if (color_u32 >> 24) as u16 * 3
                + ((color_u32 >> 16) & 0xFF) as u16 * 6
                + ((color_u32 >> 8) & 0xFF) as u16
                > 1500
            {
                0x1111_11ff
            } else {
                0xffff_ffff
            };
            let hex_click = hex.to_owned();
            let hex_key = hex.to_owned();
            swatch_bar = swatch_bar.child(
                apply_focus_ring(
                    div()
                        .id(SharedString::from(format!("studio-accent-{slug}")))
                        .tab_index(0)
                        .size(px(24.0))
                        .flex_shrink_0()
                        .rounded(px(6.0))
                        .bg(rgba(color_u32))
                        .border_2()
                        .border_color(rgba(if is_selected {
                            t.text_primary
                        } else {
                            t.border
                        }))
                        .flex()
                        .items_center()
                        .justify_center(),
                    t,
                    FocusPolicy::FocusVisible,
                )
                .cursor_pointer()
                .hover(|s| s.opacity(0.88))
                .when(is_selected, |el| {
                    el.child(icon_glyph("\u{E73E}", 11.0, check_ink))
                })
                .on_click(cx.listener(move |this, _, win, cx| {
                    this.apply_accent_swatch(&hex_click, win, cx);
                }))
                .on_key_down(cx.listener(
                    move |this, ev: &KeyDownEvent, win, cx| {
                        if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                            this.apply_accent_swatch(&hex_key, win, cx);
                            cx.stop_propagation();
                        }
                    },
                )),
            );
        }
        body.push(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(10.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div().flex().items_center().gap(px(8.0)).child(
                        div()
                            .text_size(px(fonts::scaled_size(13.0)))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgba(t.text_primary))
                            .child(loc::t("ColorSwatchAccent")),
                    ),
                )
                .child(swatch_bar)
                .into_any_element(),
        );

        // 8 Direct Visual Color Picker Swatch Triggers (2-column grid)
        let quick_tokens: [(&str, &str); 8] = [
            ("DockMaterial", "ThemeFieldDockMaterial"),
            ("AccentBrush", "ThemeFieldAccentBrush"),
            ("TextPrimary", "ThemeFieldTextPrimary"),
            ("TextSecondary", "ThemeFieldTextSecondary"),
            ("DockBorderMaterial", "ThemeFieldDockBorderMaterial"),
            ("WidgetCard", "ThemeFieldWidgetCard"),
            ("MenuMaterial", "ThemeFieldMenuMaterial"),
            ("SettingsBackground", "ThemeFieldSettingsBackground"),
        ];
        let mut grid = div().w_full().flex().flex_col().gap(px(8.0));
        for pair in quick_tokens.chunks(2) {
            let mut row = div().w_full().flex().gap(px(8.0));
            for &(token_key, label_key) in pair {
                let resolved = ThemeManager::resolve(token_key)
                    .and_then(|v| crate::design::theme::token_rgba(&v))
                    .unwrap_or_else(|| TokenRgba::from_rgb(0x38, 0xbd, 0xf8));
                let hover_bg = t.surface_hover;
                let hover_bd = t.accent;
                row = row.child(
                    div()
                        .id(SharedString::from(format!("studio-pick-{token_key}")))
                        .flex_1()
                        .min_w_0()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(4.0))
                        .bg(rgba(t.surface_muted))
                        .border_1()
                        .border_color(rgba(t.border))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgba(hover_bg)).border_color(rgba(hover_bd)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_token_brush_picker(token_key, cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .size(px(18.0))
                                        .rounded(px(5.0))
                                        .flex_shrink_0()
                                        .border_1()
                                        .border_color(rgba(t.border))
                                        .bg(rgba(resolved.to_gpui())),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_size(px(fonts::scaled_size(11.5)))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(rgba(t.text_primary))
                                        .child(loc::t(label_key)),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(fonts::scaled_size(10.5)))
                                .text_color(rgba(t.text_secondary))
                                .child(resolved.hex()),
                        ),
                );
            }
            grid = grid.child(row);
        }
        body.push(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(10.0))
                .child(grid)
                .into_any_element(),
        );

        // Custom Theme Pack Saver Bar (native EntityInputHandler text field + Save / Update / Reset)
        let name_focused = self.custom_theme_name_focus.is_focused(window);
        let name_caret = Self::byte_index_for_utf16(
            &self.custom_theme_name,
            self.custom_theme_name_selection.start,
        );
        let (name_before, name_after) = self.custom_theme_name.split_at(name_caret);
        let name_display = if self.custom_theme_name.is_empty() {
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(fonts::scaled_size(12.0)))
                .text_color(rgba(t.text_secondary))
                .child(loc::t("ThemePackNewDefault"))
        } else {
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
                        .child(name_before.to_owned()),
                )
                .when(name_focused, |line| {
                    line.child(crate::ui::text_input::blinking_caret(
                        "studio-theme-name-caret",
                        t.text_primary,
                        name_focused,
                    ))
                })
                .child(
                    div()
                        .text_size(px(fonts::scaled_size(12.0)))
                        .text_color(rgba(t.text_primary))
                        .child(name_after.to_owned()),
                )
        };
        let name_input_inner = apply_focus_ring(
            div()
                .id("studio-theme-name-input")
                .track_focus(&self.custom_theme_name_focus)
                .tab_index(0)
                .flex_1()
                .min_w(px(160.0))
                .h(px(INPUT_HEIGHT))
                .px(px(10.0))
                .rounded(px(4.0))
                .bg(rgba(t.surface_muted))
                .border_1()
                .border_color(rgba(if name_focused {
                    t.focus_indicator
                } else {
                    t.border
                }))
                .flex()
                .items_center()
                .cursor_text(),
            t,
            FocusPolicy::Always,
        )
        .on_click(cx.listener(|this, _, win, cx| {
            this.custom_theme_name_focus.focus(win);
            cx.notify();
        }))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, win, cx| {
            if !this.custom_theme_name_focus.is_focused(win) {
                return;
            }
            if this.handle_text_field_key_down(ActiveTextField::CustomThemeName, event, cx) {
                cx.stop_propagation();
            }
        }))
        .child(name_display);
        let name_input = TextInput::new(
            name_input_inner,
            self.custom_theme_name_focus.clone(),
            cx.entity(),
        );

        let is_active_custom = !self.settings.theme_pack.trim().is_empty()
            && !theme_packs::is_built_in(&self.settings.theme_pack);
        let mut saver_bar = div()
            .w_full()
            .px(px(16.0))
            .py(px(10.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(name_input)
            .child(button(
                "btn-theme-save-new",
                t,
                loc::t("ThemeSaveAsNew"),
                ButtonVariant::Primary,
                cx.listener(|this, _, win, cx| this.save_studio_custom_theme(false, win, cx)),
            ));
        if is_active_custom {
            saver_bar = saver_bar.child(button(
                "btn-theme-update-custom",
                t,
                loc::t("ThemeUpdateCustom"),
                ButtonVariant::Secondary,
                cx.listener(|this, _, win, cx| this.save_studio_custom_theme(true, win, cx)),
            ));
        }
        saver_bar = saver_bar.child(button(
            "btn-theme-reset-overrides",
            t,
            loc::t("ThemeEditorReset"),
            ButtonVariant::Secondary,
            cx.listener(|this, _, win, cx| {
                persist_theme_tokens(&mut this.settings, Map::new());
                this.token_apply_status = loc::t("TokenApplyHint");
                this.apply_theme_change(Some(win), false, cx);
            }),
        ));
        body.push(saver_bar.into_any_element());

        // Collapsible Advanced Token Inspector (preserves ThemeTokens & ThemeBrushPicker targets)
        let tokens_map: Map<String, Value> = self
            .settings
            .extra
            .get("ThemeTokens")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let force_open = matches!(
            self.highlight_row.as_deref(),
            Some("ThemeTokens" | "ThemeBrushPicker")
        );
        let show_advanced = self.advanced_tokens_open || force_open;

        body.push(
            self.mark_target(
                "ThemeTokens",
                t,
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(9.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(fonts::scaled_size(12.5)))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgba(t.text_primary))
                                    .child(loc::t("ThemeAdvancedTokens")),
                            )
                            .when(!tokens_map.is_empty(), |row| {
                                row.child(badge(t, tokens_map.len().to_string(), true))
                            }),
                    )
                    .child(button(
                        "btn-toggle-advanced-tokens",
                        t,
                        if show_advanced {
                            loc::t("Close")
                        } else {
                            loc::t("Open")
                        },
                        ButtonVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.advanced_tokens_open = !this.advanced_tokens_open;
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element(),
        );

        if show_advanced {
            let cat_opts: Vec<DropdownOption> = THEME_TOKEN_CATEGORIES
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let entity = cx.entity().downgrade();
                    DropdownOption {
                        label: SharedString::from(loc::t(name)),
                        flag_path: None,
                        glyph: None,
                        selected: self.theme_category == i,
                        on_select: std::rc::Rc::new(move |_win, app| {
                            let _ = entity.update(app, |this, cx| {
                                this.open_dropdown = None;
                                this.theme_category = i;
                                let keys = editor_tokens_for_category(i);
                                if let Some(first) = keys.first() {
                                    this.token_name = (*first).to_owned();
                                }
                                cx.notify();
                            });
                        }),
                    }
                })
                .collect();
            let category_keys = editor_tokens_for_category(self.theme_category);
            let selected_token = if category_keys
                .iter()
                .any(|k| k.eq_ignore_ascii_case(&self.token_name))
            {
                self.token_name.clone()
            } else {
                category_keys
                    .first()
                    .copied()
                    .unwrap_or("AccentBrush")
                    .to_owned()
            };
            let token_opts: Vec<DropdownOption> = category_keys
                .iter()
                .map(|&key| {
                    let entity = cx.entity().downgrade();
                    DropdownOption {
                        label: SharedString::from(key),
                        flag_path: None,
                        glyph: None,
                        selected: selected_token.eq_ignore_ascii_case(key),
                        on_select: std::rc::Rc::new(move |_win, app| {
                            let _ = entity.update(app, |this, cx| {
                                this.open_dropdown = None;
                                this.token_name = key.to_owned();
                                cx.notify();
                            });
                        }),
                    }
                })
                .collect();

            let active_token_color = ThemeManager::resolve(&selected_token)
                .and_then(|val| crate::design::theme::token_rgba(&val))
                .unwrap_or_else(|| self.brush_active_color());
            let trigger_hover = t.surface_hover;
            let pick_token = selected_token.clone();
            let brush_trigger = div()
                .id("btn-open-brush-picker")
                .h(px(CONTROL_HEIGHT))
                .px(px(10.0))
                .rounded(px(4.0))
                .bg(rgba(t.surface_muted))
                .border_1()
                .border_color(rgba(t.border))
                .flex()
                .items_center()
                .gap(px(8.0))
                .cursor_pointer()
                .hover(move |s| s.bg(rgba(trigger_hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_token_brush_picker(&pick_token, cx);
                }))
                .child(
                    div()
                        .w(px(28.0))
                        .h(px(18.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(rgba(t.border))
                        .bg(rgba(active_token_color.to_gpui())),
                )
                .child(
                    div()
                        .text_size(px(fonts::scaled_size(11.5)))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgba(t.text_primary))
                        .child(active_token_color.hex()),
                )
                .child(icon_glyph("\u{E790}", 12.0, t.text_secondary));

            body.push(
                setting_row_desc(
                    t,
                    Some("\u{E790}"),
                    loc::t("ThemeTokenCategory"),
                    loc::t("SettingDescThemeTokenCategory"),
                    self.make_dropdown("token-cat", t, cat_opts, cx),
                )
                .into_any_element(),
            );
            body.push(
                setting_row_desc(
                    t,
                    Some("\u{E790}"),
                    loc::t("ThemeTokenName"),
                    loc::t("SettingDescThemeTokenName"),
                    self.make_dropdown("token-key", t, token_opts, cx),
                )
                .into_any_element(),
            );
            body.push(self.target_row(
                "ThemeBrushPicker",
                t,
                Some("\u{E790}"),
                loc::t("ThemeBrushPicker"),
                brush_trigger,
            ));

            let mut saved: Vec<(String, String)> = tokens_map
                .iter()
                .map(|(k, v)| {
                    let text = match v {
                        Value::String(s) => s.clone(),
                        _ => v.to_string(),
                    };
                    (k.clone(), text)
                })
                .collect();
            saved.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, value) in saved.into_iter().take(24) {
                let sw_u32 = parse_hex_color(&value).unwrap_or(t.accent);
                let remove_key = name.clone();
                let edit_key = name.clone();
                body.push(
                    setting_row_desc(
                        t,
                        Some("\u{E790}"),
                        name.clone(),
                        loc::t("SettingDescThemeCustomEntry"),
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("tok-sw-{name}")))
                                    .px(px(7.0))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .bg(rgba(t.surface_muted))
                                    .border_1()
                                    .border_color(rgba(t.border))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_token_brush_picker(&edit_key, cx);
                                    }))
                                    .child(div().size(px(12.0)).rounded(px(3.0)).bg(rgba(sw_u32)))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(rgba(t.text_secondary))
                                            .child(value),
                                    ),
                            )
                            .child(compact_card_button(
                                SharedString::from(format!("tok-clear-{name}")),
                                t,
                                "×",
                                ButtonVariant::DangerSubtle,
                                cx.listener(move |this, _, win, cx| {
                                    let mut map = this
                                        .settings
                                        .extra
                                        .get("ThemeTokens")
                                        .and_then(Value::as_object)
                                        .cloned()
                                        .unwrap_or_default();
                                    map.remove(&remove_key);
                                    persist_theme_tokens(&mut this.settings, map);
                                    this.sync_settings_glass(win);
                                    this.auto_save(cx);
                                }),
                            )),
                    )
                    .into_any_element(),
                );
            }
        }

        section_card(t, loc::t("ThemeStudioTitle"), body).into_any_element()
    }
}
