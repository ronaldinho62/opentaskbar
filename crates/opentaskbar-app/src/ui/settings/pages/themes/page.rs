// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::assigning_clones)]
use crate::ui::components::DisabledReasons;
use crate::ui::settings::*;

use crate::ui::settings::pages::themes::ThemeCardSpec;

use opentaskbar_core::settings::{
    ActiveIndicatorStyle, DockCornerStyle, DockShellStyle, GlassRimStyle, IconContainerStyle,
};

impl SettingsView {
    pub(crate) fn render_themes(
        &self,
        t: &UiTheme,
        is_dark: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let effective_theme = if is_dark {
            AppTheme::Dark
        } else {
            AppTheme::Light
        };

        // ---------------------------------------------------------------------
        // SECTION 1 (AT THE VERY TOP): Theme Presets Gallery (`ThemePack`)
        // ---------------------------------------------------------------------
        let mut gallery_rows: Vec<AnyElement> = Vec::new();
        let mut action_bar = div()
            .w_full()
            .px(px(16.0))
            .py(px(10.0))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(button(
                        "btn-theme-new",
                        t,
                        loc::t("ThemePackNew"),
                        ButtonVariant::Primary,
                        cx.listener(|this, _, win, cx| {
                            this.custom_theme_name = loc::t("ThemePackNewDefault");
                            let len = this.custom_theme_name.encode_utf16().count();
                            this.custom_theme_name_selection = len..len;
                            this.custom_theme_name_focus.focus(win);
                            cx.notify();
                        }),
                    ))
                    .child(button(
                        "btn-theme-import",
                        t,
                        loc::t("ThemePackImport"),
                        ButtonVariant::Secondary,
                        cx.listener(|this, _, _, cx| this.import_theme(cx)),
                    ))
                    .child(button(
                        "btn-theme-folder",
                        t,
                        loc::t("ThemePackOpenFolder"),
                        ButtonVariant::Secondary,
                        cx.listener(|_, _, _, _| {
                            pins::launch(Self::themes_root().to_string_lossy().into_owned());
                        }),
                    )),
            );
        if !self.theme_status.is_empty() {
            action_bar = action_bar.child(badge(t, self.theme_status.clone(), true));
        }
        gallery_rows.push(
            self.highlight_target("ThemePack", t, action_bar)
                .into_any_element(),
        );

        let all_packs = theme_packs::discover(&Self::themes_root());
        let (built_in_packs, custom_packs): (Vec<_>, Vec<_>) = all_packs
            .into_iter()
            .partition(|pack| theme_packs::is_built_in(&pack.id));

        let stock_pal = crate::design::palette(is_dark);
        let win_accent = crate::design::windows_palette::read_for(is_dark)
            .tokens()
            .get("AccentBrush")
            .and_then(crate::design::theme::token_rgba)
            .unwrap_or_else(|| {
                TokenRgba::from_rgb(stock_pal.accent.0, stock_pal.accent.1, stock_pal.accent.2)
            });
        let win_default_swatches = ThemePreviewSwatches {
            surface: TokenRgba::from_rgb(
                stock_pal.dock_pill.0,
                stock_pal.dock_pill.1,
                stock_pal.dock_pill.2,
            ),
            card: TokenRgba::from_rgb(
                stock_pal.elevated.0,
                stock_pal.elevated.1,
                stock_pal.elevated.2,
            ),
            accent: win_accent,
            text: TokenRgba::from_rgb(
                stock_pal.text_primary.0,
                stock_pal.text_primary.1,
                stock_pal.text_primary.2,
            ),
            border: TokenRgba::from_rgb(
                stock_pal.border_rgb.0,
                stock_pal.border_rgb.1,
                stock_pal.border_rgb.2,
            ),
        };

        let mut theme_cards: Vec<AnyElement> = Vec::new();
        theme_cards.push(self.render_theme_card(
            t,
            ThemeCardSpec {
                id: None,
                title: loc::t("ThemeWindowsAppearance"),
                is_built_in: true,
                swatches: win_default_swatches,
            },
            cx,
        ));
        for pack in built_in_packs.into_iter().chain(custom_packs) {
            let swatches = theme_packs::preview_swatches(&pack, effective_theme);
            let is_built_in = theme_packs::is_built_in(&pack.id);
            let title = pack.display_name().to_owned();
            theme_cards.push(self.render_theme_card(
                t,
                ThemeCardSpec {
                    id: Some(pack.id),
                    title,
                    is_built_in,
                    swatches,
                },
                cx,
            ));
        }

        let grid = div().w_full().flex().flex_col().children(theme_cards);
        gallery_rows.push(grid.into_any_element());

        let mut out: Vec<AnyElement> = vec![
            section_card(t, loc::t("ThemePack"), gallery_rows).into_any_element(),
            // -----------------------------------------------------------------
            // SECTION 2: Live Theme Studio & Custom Theme Creator
            // -----------------------------------------------------------------
            self.render_theme_studio(t, is_dark, window, cx),
        ];

        // ---------------------------------------------------------------------
        // SECTION 3: Color Mode & Glass Optics
        // ---------------------------------------------------------------------
        let theme_dd = self.enum_dropdown_win(
            "themes-theme",
            t,
            vec![
                (loc::t("ThemeWindowsAppearance"), AppTheme::System),
                (loc::t("Dark"), AppTheme::Dark),
                (loc::t("Light"), AppTheme::Light),
            ],
            self.settings.theme,
            |this, th, win, cx| {
                this.settings.theme = th;
                this.apply_theme_change(Some(win), cx);
            },
            cx,
        );

        let radius_label = self.settings.dock_corner_radius.map_or_else(
            || loc::t("Automatic"),
            |r| loc::t_fmt("PixelsValue", &[&r.to_string()]),
        );

        let mut color_mode_rows: Vec<AnyElement> = vec![
            self.setting_row(
                Some("Theme"),
                t,
                Some("\u{E790}"),
                loc::t("Theme"),
                None,
                theme_dd,
                SettingRowLayout::Inline,
            ),
            self.setting_row(
                Some("DockCornerRadius"),
                t,
                Some("\u{F158}"),
                loc::t("DockCornerRadius"),
                None,
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(self.setting_slider(
                        "rad",
                        t,
                        self.settings.dock_corner_radius.unwrap_or(16) as f32 / 32.0,
                        17,
                        radius_label,
                        |this, i, _, cx| {
                            let next = Some(((i as i32) * 2).clamp(0, 32));
                            if this.settings.dock_corner_radius != next {
                                this.settings.dock_corner_radius = next;
                                this.auto_save(cx);
                            }
                        },
                        cx,
                    ))
                    .when(self.settings.dock_corner_radius.is_some(), |row| {
                        row.child(compact_card_button(
                            "btn-radius-auto",
                            t,
                            loc::t("Automatic"),
                            ButtonVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                this.settings.dock_corner_radius = None;
                                this.auto_save(cx);
                            }),
                        ))
                    }),
                SettingRowLayout::Inline,
            ),
        ];

        // Dock shell shape & glass optics: the exact vocabulary the gallery presets use, exposed
        // for hand-crafted looks. Any manual tweak drops the preset tag, so the dock reads as
        // custom instead of pretending a curated preset is still active.
        let shell_style_dd = self.enum_dropdown_win(
            "themes-shell-style",
            t,
            vec![
                (
                    loc::t("ShellStyleFloatingPill"),
                    DockShellStyle::FloatingPill,
                ),
                (
                    loc::t("ShellStyleSplitIslands"),
                    DockShellStyle::SplitIslands,
                ),
                (
                    loc::t("ShellStyleFullWidthBar"),
                    DockShellStyle::FullWidthBar,
                ),
                (loc::t("ShellStyleBare"), DockShellStyle::Bare),
            ],
            self.settings.dock_shell_style,
            |this, style, win, cx| {
                if this.settings.dock_shell_style != style {
                    this.settings.dock_shell_style = style;
                    this.settings.active_shell_preset = None;
                    this.apply_theme_change(Some(win), cx);
                }
            },
            cx,
        );
        let corner_style_dd = self.enum_dropdown_win(
            "themes-corner-style",
            t,
            vec![
                (loc::t("CornerStyleTheme"), DockCornerStyle::Theme),
                (loc::t("CornerStyleCapsule"), DockCornerStyle::Capsule),
                (loc::t("CornerStyleSquircle"), DockCornerStyle::Squircle),
                (loc::t("CornerStyleSubtle"), DockCornerStyle::Subtle),
            ],
            self.settings.dock_corner_style,
            |this, style, win, cx| {
                if this.settings.dock_corner_style != style {
                    this.settings.dock_corner_style = style;
                    this.settings.active_shell_preset = None;
                    this.apply_theme_change(Some(win), cx);
                }
            },
            cx,
        );
        let icon_container_dd = self.enum_dropdown_win(
            "themes-icon-container",
            t,
            vec![
                (loc::t("IconContainerNone"), IconContainerStyle::None),
                (
                    loc::t("IconContainerFrostedBubble"),
                    IconContainerStyle::FrostedBubble,
                ),
                (
                    loc::t("IconContainerSolidBubble"),
                    IconContainerStyle::SolidBubble,
                ),
            ],
            self.settings.icon_container_style,
            |this, style, win, cx| {
                if this.settings.icon_container_style != style {
                    this.settings.icon_container_style = style;
                    this.settings.active_shell_preset = None;
                    this.apply_theme_change(Some(win), cx);
                }
            },
            cx,
        );
        let indicator_dd = self.enum_dropdown_win(
            "themes-active-indicator",
            t,
            vec![
                (loc::t("ActiveIndicatorDot"), ActiveIndicatorStyle::Dot),
                (loc::t("ActiveIndicatorBar"), ActiveIndicatorStyle::Bar),
                (loc::t("ActiveIndicatorTile"), ActiveIndicatorStyle::Tile),
            ],
            self.settings.active_indicator_style,
            |this, style, win, cx| {
                if this.settings.active_indicator_style != style {
                    this.settings.active_indicator_style = style;
                    this.settings.active_shell_preset = None;
                    this.apply_theme_change(Some(win), cx);
                }
            },
            cx,
        );
        let rim_dd = self.enum_dropdown_win(
            "themes-glass-rim",
            t,
            vec![
                (loc::t("GlassRimSheen"), GlassRimStyle::Sheen),
                (loc::t("GlassRimGradientRim"), GlassRimStyle::GradientRim),
                (loc::t("GlassRimSoftHalo"), GlassRimStyle::SoftHalo),
                (loc::t("GlassRimNone"), GlassRimStyle::None),
            ],
            self.settings.glass_rim_style,
            |this, style, win, cx| {
                if this.settings.glass_rim_style != style {
                    this.settings.glass_rim_style = style;
                    this.settings.active_shell_preset = None;
                    this.apply_theme_change(Some(win), cx);
                }
            },
            cx,
        );
        let island_gap = self.settings.island_gap_dips.clamp(0, 64);
        let container_pct =
            (self.settings.icon_container_opacity.clamp(0.0, 1.0) * 100.0).round() as i32;
        color_mode_rows.extend([
            self.setting_row(
                None,
                t,
                Some("\u{E7F4}"),
                loc::t("ShellStyleLabel"),
                None,
                shell_style_dd,
                SettingRowLayout::Inline,
            )
            .into_any_element(),
            self.setting_row(
                None,
                t,
                Some("\u{F158}"),
                loc::t("CornerStyleLabel"),
                None,
                corner_style_dd,
                SettingRowLayout::Inline,
            )
            .into_any_element(),
            disabled_hint(
                SharedString::from("hint-page-0"),
                t,
                self.settings.dock_shell_style != DockShellStyle::SplitIslands,
                loc::t("DisabledReasonSplitIslands"),
                self.setting_row(
                    None,
                    t,
                    Some("\u{E71E}"),
                    loc::t("IslandGapLabel"),
                    None,
                    self.setting_slider(
                        "island-gap",
                        t,
                        island_gap as f32 / 64.0,
                        65,
                        loc::t_fmt("PixelsValue", &[&island_gap.to_string()]),
                        |this, i, win, cx| {
                            let next = (i as i32).clamp(0, 64);
                            if this.settings.island_gap_dips != next {
                                this.settings.island_gap_dips = next;
                                this.settings.active_shell_preset = None;
                                this.apply_theme_change(Some(win), cx);
                            }
                        },
                        cx,
                    ),
                    SettingRowLayout::Inline,
                ),
                self.disabled_hint_state(),
                cx,
            )
            .into_any_element(),
            self.setting_row(
                None,
                t,
                Some("\u{E8B0}"),
                loc::t("IconContainerLabel"),
                None,
                icon_container_dd,
                SettingRowLayout::Inline,
            )
            .into_any_element(),
            disabled_hint(
                SharedString::from("hint-page-1"),
                t,
                self.settings.icon_container_style == IconContainerStyle::None,
                loc::t("DisabledReasonIconContainerNone"),
                self.setting_row(
                    None,
                    t,
                    Some("\u{E771}"),
                    loc::t("IconContainerOpacityLabel"),
                    None,
                    self.setting_slider(
                        "icon-bubble-opacity",
                        t,
                        self.settings.icon_container_opacity.clamp(0.0, 1.0) as f32,
                        21,
                        loc::t_fmt("OpacityPercent", &[&container_pct.to_string()]),
                        |this, i, win, cx| {
                            let next = (i as f64 * 0.05).clamp(0.0, 1.0);
                            if (this.settings.icon_container_opacity - next).abs() > 0.001 {
                                this.settings.icon_container_opacity = next;
                                this.settings.active_shell_preset = None;
                                this.apply_theme_change(Some(win), cx);
                            }
                        },
                        cx,
                    ),
                    SettingRowLayout::Inline,
                ),
                self.disabled_hint_state(),
                cx,
            )
            .into_any_element(),
            self.setting_row(
                None,
                t,
                Some("\u{E945}"),
                loc::t("ActiveIndicatorLabel"),
                None,
                indicator_dd,
                SettingRowLayout::Inline,
            )
            .into_any_element(),
            self.setting_row(
                None,
                t,
                Some("\u{E706}"),
                loc::t("GlassRimLabel"),
                None,
                rim_dd,
                SettingRowLayout::Inline,
            )
            .into_any_element(),
        ]);

        let any_glass = self.settings.dock_background == SurfaceBackground::Glass
            || self.settings.dynamic_island_background == SurfaceBackground::Glass
            || self.settings.menu_background == SurfaceBackground::Glass
            || self.settings.widget_background == SurfaceBackground::Glass
            || self.settings.settings_background == SurfaceBackground::Glass;
        if any_glass {
            let blur_px = self.settings.glass_blur_sigma.clamp(0.0, 36.0).round() as i32;
            let sat_pct = (self.settings.glass_saturation.clamp(0.8, 2.0) * 100.0).round() as i32;
            let edge_pct = (self.settings.glass_edge_glow.clamp(0.0, 1.0) * 100.0).round() as i32;
            let noise_pct = (self.settings.glass_noise.clamp(0.0, 1.0) * 100.0).round() as i32;
            let readability_pct =
                (self.settings.glass_readability.clamp(0.0, 1.0) * 100.0).round() as i32;
            color_mode_rows.extend([
                self.setting_row(
                    Some("GlassBlurLabel"),
                    t,
                    Some("\u{EB42}"),
                    loc::t("GlassBlurLabel"),
                    None,
                    self.setting_slider(
                        "glass-blur",
                        t,
                        (self.settings.glass_blur_sigma.clamp(0.0, 36.0) as f32) / 36.0,
                        37,
                        loc::t_fmt("PixelsValue", &[&blur_px.to_string()]),
                        |this, i, win, cx| {
                            let next = (i as f64).clamp(0.0, 36.0);
                            if (this.settings.glass_blur_sigma - next).abs() > 0.01 {
                                this.settings.glass_blur_sigma = next;
                                this.sync_settings_glass(win);
                                this.auto_save(cx);
                            }
                        },
                        cx,
                    ),
                    SettingRowLayout::Inline,
                ),
                self.setting_row(
                    Some("GlassSaturationLabel"),
                    t,
                    Some("\u{E771}"),
                    loc::t("GlassSaturationLabel"),
                    None,
                    self.setting_slider(
                        "glass-sat",
                        t,
                        ((self.settings.glass_saturation.clamp(0.8, 2.0) as f32) - 0.8) / 1.2,
                        31,
                        loc::t_fmt("OpacityPercent", &[&sat_pct.to_string()]),
                        |this, i, win, cx| {
                            let next = (0.80 + (i as f64) * 0.04).clamp(0.80, 2.0);
                            if (this.settings.glass_saturation - next).abs() > 0.001 {
                                this.settings.glass_saturation = next;
                                this.settings.active_shell_preset = None;
                                this.sync_settings_glass(win);
                                this.auto_save(cx);
                            }
                        },
                        cx,
                    ),
                    SettingRowLayout::Inline,
                ),
                self.setting_row(
                    Some("GlassEdgeGlowLabel"),
                    t,
                    Some("\u{E706}"),
                    loc::t("GlassEdgeGlowLabel"),
                    None,
                    self.setting_slider(
                        "glass-edge",
                        t,
                        self.settings.glass_edge_glow.clamp(0.0, 1.0) as f32,
                        26,
                        loc::t_fmt("OpacityPercent", &[&edge_pct.to_string()]),
                        |this, i, win, cx| {
                            let next = ((i as f64) * 0.04).clamp(0.0, 1.0);
                            if (this.settings.glass_edge_glow - next).abs() > 0.001 {
                                this.settings.glass_edge_glow = next;
                                this.sync_settings_glass(win);
                                this.auto_save(cx);
                            }
                        },
                        cx,
                    ),
                    SettingRowLayout::Inline,
                ),
                self.setting_row(
                    Some("GlassReadabilityLabel"),
                    t,
                    Some("\u{E7B3}"),
                    loc::t("GlassReadabilityLabel"),
                    None,
                    self.setting_slider(
                        "glass-readability",
                        t,
                        self.settings.glass_readability.clamp(0.0, 1.0) as f32,
                        21,
                        loc::t_fmt("OpacityPercent", &[&readability_pct.to_string()]),
                        |this, i, win, cx| {
                            let next = ((i as f64) * 0.05).clamp(0.0, 1.0);
                            if (this.settings.glass_readability - next).abs() > 0.001 {
                                this.settings.glass_readability = next;
                                this.sync_settings_glass(win);
                                this.auto_save(cx);
                            }
                        },
                        cx,
                    ),
                    SettingRowLayout::Inline,
                ),
                self.setting_row(
                    Some("GlassPointerLightLabel"),
                    t,
                    Some("\u{E8B0}"),
                    loc::t("GlassPointerLightLabel"),
                    None,
                    self.bool_switch(
                        "sw-glass-ptr",
                        t,
                        BoolSwitchBinding::Custom {
                            checked: self.settings.glass_pointer_light,
                            on_toggle: std::rc::Rc::new(|this, win, cx| {
                                this.settings.glass_pointer_light =
                                    !this.settings.glass_pointer_light;
                                this.sync_settings_glass(win);
                                this.auto_save(cx);
                            }),
                        },
                        cx,
                    ),
                    SettingRowLayout::Inline,
                ),
                self.setting_row(
                    None,
                    t,
                    Some("\u{EB42}"),
                    loc::t("GlassNoiseLabel"),
                    None,
                    self.setting_slider(
                        "glass-noise",
                        t,
                        self.settings.glass_noise.clamp(0.0, 1.0) as f32,
                        21,
                        loc::t_fmt("OpacityPercent", &[&noise_pct.to_string()]),
                        |this, i, win, cx| {
                            let next = (i as f64 * 0.05).clamp(0.0, 1.0);
                            if (this.settings.glass_noise - next).abs() > 0.001 {
                                this.settings.glass_noise = next;
                                this.settings.active_shell_preset = None;
                                this.apply_theme_change(Some(win), cx);
                            }
                        },
                        cx,
                    ),
                    SettingRowLayout::Inline,
                )
                .into_any_element(),
            ]);
        }
        out.push(section_card(t, loc::t("SectionTheme"), color_mode_rows).into_any_element());

        // ---------------------------------------------------------------------
        // SECTION 4: Consolidated Surfaces & Borders (ZERO duplication!)
        // Preserves ALL search targets: DockBackground, DockOpacity, SurfaceDock/Menu/Widget/Settings,
        // SurfaceOpacityLabel:Dock/Menu/Widget/Settings/Surfaces.
        // The island surface/opacity/theme/background rows live on the Dynamic Island page.
        // ---------------------------------------------------------------------
        let mut surface_rows: Vec<AnyElement> = vec![
            self.highlight_target(
                "DockBackground",
                t,
                div().child(self.surface_row(
                    t,
                    cx,
                    "surf-dock",
                    "SurfaceDock",
                    loc::t("SurfaceDock"),
                    self.settings.dock_background,
                    |settings, value| settings.dock_background = value,
                )),
            )
            .into_any_element(),
            self.surface_row(
                t,
                cx,
                "surf-menu",
                "SurfaceMenu",
                loc::t("SurfaceMenu"),
                self.settings.menu_background,
                |settings, value| settings.menu_background = value,
            ),
            self.surface_row(
                t,
                cx,
                "surf-widget",
                "SurfaceWidget",
                loc::t("SurfaceWidget"),
                self.settings.widget_background,
                |settings, value| settings.widget_background = value,
            ),
            self.surface_row(
                t,
                cx,
                "surf-settings",
                "SurfaceSettings",
                loc::t("SurfaceSettings"),
                self.settings.settings_background,
                |settings, value| settings.settings_background = value,
            ),
            self.highlight_target(
                "DockOpacity",
                t,
                div().child(disabled_hint(
                    SharedString::from("hint-opacity-0"),
                    t,
                    self.settings.dock_background == SurfaceBackground::None,
                    loc::t("DisabledReasonOpacityNeedsSurface"),
                    self.surface_opacity_row(
                        t,
                        cx,
                        "SurfaceOpacityLabel:Dock",
                        "surf-op-dock",
                        SurfaceKind::Dock,
                        format!(
                            "{} · {}",
                            loc::t("SurfaceDock"),
                            loc::t("SurfaceOpacityLabel")
                        ),
                        self.settings.dock_background,
                        self.settings.dock_opacity,
                    ),
                    self.disabled_hint_state(),
                    cx,
                )),
            )
            .into_any_element(),
            self.highlight_target(
                "SurfaceOpacityLabel:Surfaces",
                t,
                div().child(disabled_hint(
                    SharedString::from("hint-opacity-1"),
                    t,
                    self.settings.menu_background == SurfaceBackground::None,
                    loc::t("DisabledReasonOpacityNeedsSurface"),
                    self.surface_opacity_row(
                        t,
                        cx,
                        "SurfaceOpacityLabel:Menu",
                        "surf-op-menu",
                        SurfaceKind::Menu,
                        format!(
                            "{} · {}",
                            loc::t("SurfaceMenu"),
                            loc::t("SurfaceOpacityLabel")
                        ),
                        self.settings.menu_background,
                        self.settings.menu_opacity,
                    ),
                    self.disabled_hint_state(),
                    cx,
                )),
            )
            .into_any_element(),
            disabled_hint(
                SharedString::from("hint-opacity-2"),
                t,
                self.settings.widget_background == SurfaceBackground::None,
                loc::t("DisabledReasonOpacityNeedsSurface"),
                self.surface_opacity_row(
                    t,
                    cx,
                    "SurfaceOpacityLabel:Widget",
                    "surf-op-widget",
                    SurfaceKind::Widget,
                    format!(
                        "{} · {}",
                        loc::t("SurfaceWidget"),
                        loc::t("SurfaceOpacityLabel")
                    ),
                    self.settings.widget_background,
                    self.settings.widget_opacity,
                ),
                self.disabled_hint_state(),
                cx,
            )
            .into_any_element(),
            disabled_hint(
                SharedString::from("hint-opacity-3"),
                t,
                self.settings.settings_background == SurfaceBackground::None,
                loc::t("DisabledReasonOpacityNeedsSurface"),
                self.surface_opacity_row(
                    t,
                    cx,
                    "SurfaceOpacityLabel:Settings",
                    "surf-op-settings",
                    SurfaceKind::Settings,
                    format!(
                        "{} · {}",
                        loc::t("SurfaceSettings"),
                        loc::t("SurfaceOpacityLabel")
                    ),
                    self.settings.settings_background,
                    self.settings.settings_opacity,
                ),
                self.disabled_hint_state(),
                cx,
            )
            .into_any_element(),
        ];

        let border_surfaces = [
            (
                "border-dock",
                loc::t("SurfaceDock"),
                self.settings.dock_border_thickness,
                self.settings.dock_border_color.clone(),
                0usize,
            ),
            (
                "border-menu",
                loc::t("SurfaceMenu"),
                self.settings.menu_border_thickness,
                self.settings.menu_border_color.clone(),
                1usize,
            ),
            (
                "border-widget",
                loc::t("SurfaceWidget"),
                self.settings.widget_border_thickness,
                self.settings.widget_border_color.clone(),
                2usize,
            ),
            (
                "border-settings",
                loc::t("SurfaceSettings"),
                self.settings.settings_border_thickness,
                self.settings.settings_border_color.clone(),
                3usize,
            ),
        ];
        for (id, label, thickness, color, index) in border_surfaces {
            let read: std::rc::Rc<StepperRead> = std::rc::Rc::new(move |settings| {
                let value = match index {
                    0 => settings.dock_border_thickness,
                    1 => settings.menu_border_thickness,
                    2 => settings.widget_border_thickness,
                    _ => settings.settings_border_thickness,
                };
                (value * 10.0).round() as i32
            });
            let write: std::rc::Rc<StepperWrite> = std::rc::Rc::new(move |settings, value| {
                set_border_thickness(settings, index, f64::from(value) / 10.0);
            });
            let step = self.stepper_with_readout(
                id,
                t,
                format!("{thickness:.1}"),
                0,
                80,
                5,
                read,
                write,
                cx,
            );
            let color_btn = color_field(
                SharedString::from(format!("{id}-color")),
                t,
                color.as_deref().and_then(parse_hex_color),
                color.unwrap_or_else(|| loc::t("Automatic")),
                None,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.edit_border_color(index, cx);
                }),
                Some(cx.listener(move |this, _, win, cx| {
                    this.reset_border_picker_color(index, win, cx);
                })),
            );
            let border_target = match index {
                0 => "SurfaceBorderDock",
                1 => "SurfaceBorderMenu",
                2 => "SurfaceBorderWidget",
                _ => "SurfaceBorderSettings",
            };
            surface_rows.push(
                self.setting_row(
                    Some(border_target),
                    t,
                    Some("\u{E790}"),
                    loc::t_fmt(
                        "BorderStyleRowLabel",
                        &[&label, &loc::t("BorderStyleLabel")],
                    ),
                    Some(loc::t("SettingDescBorderStyle").into()),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(step)
                        .child(color_btn),
                    SettingRowLayout::Inline,
                ),
            );
        }
        out.push(section_card(t, loc::t("SectionSurfaces"), surface_rows).into_any_element());

        // Shell button icon colors (moved from the Dock page: they are theme
        // colors, not layout behavior).
        out.push(
            section_card(
                t,
                loc::t("SectionShellButtonColors"),
                vec![
                    self.setting_row(
                        Some("StartButtonColor"),
                        t,
                        Some("\u{E790}"),
                        loc::t("StartButtonColor"),
                        None,
                        self.shell_color_control(t, cx, crate::dock::ShellButton::Start),
                        SettingRowLayout::Inline,
                    )
                    .into_any_element(),
                    self.setting_row(
                        Some("SearchButtonColor"),
                        t,
                        Some("\u{E790}"),
                        loc::t("SearchButtonColor"),
                        None,
                        self.shell_color_control(t, cx, crate::dock::ShellButton::Search),
                        SettingRowLayout::Inline,
                    )
                    .into_any_element(),
                    self.setting_row(
                        Some("TaskViewButtonColor"),
                        t,
                        Some("\u{E790}"),
                        loc::t("TaskViewButtonColor"),
                        None,
                        self.shell_color_control(t, cx, crate::dock::ShellButton::TaskView),
                        SettingRowLayout::Inline,
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        );

        // ---------------------------------------------------------------------
        // SECTION 5: Typography
        // ---------------------------------------------------------------------
        out.push(
            section_card(
                t,
                loc::t("ThemeSectionTypography"),
                vec![
                    {
                        let mut font_options: Vec<DropdownOption> =
                            Vec::with_capacity(self.installed_fonts.len() + 1);
                        let native_entity = cx.entity().downgrade();
                        let default_face = fonts::native_ui_face();
                        let default_selected = self.settings.ui_font_family.trim().is_empty()
                            || self
                                .settings
                                .ui_font_family
                                .eq_ignore_ascii_case(default_face);
                        font_options.push(DropdownOption {
                            label: SharedString::from(default_face),
                            flag_path: None,
                            glyph: None,
                            selected: default_selected,
                            on_select: std::rc::Rc::new(move |_win, app| {
                                let _ = native_entity.update(app, |this, cx| {
                                    this.open_dropdown = None;
                                    this.clear_picker_state("ui-font-family");
                                    this.settings.ui_font_family.clear();
                                    fonts::set_selected_family("");
                                    this.auto_save(cx);
                                });
                            }),
                        });
                        for name in &self.installed_fonts {
                            if name.eq_ignore_ascii_case(default_face) {
                                continue;
                            }
                            let selected = self.settings.ui_font_family.eq_ignore_ascii_case(name);
                            let family = name.clone();
                            let entity = cx.entity().downgrade();
                            font_options.push(DropdownOption {
                                label: SharedString::from(name.clone()),
                                flag_path: None,
                                glyph: None,
                                selected,
                                on_select: std::rc::Rc::new(move |_win, app| {
                                    let family = family.clone();
                                    let _ = entity.update(app, |this, cx| {
                                        this.open_dropdown = None;
                                        this.clear_picker_state("ui-font-family");
                                        this.settings.ui_font_family = family.clone();
                                        fonts::set_selected_family(&family);
                                        this.auto_save(cx);
                                    });
                                }),
                            });
                        }
                        self.setting_row(
                            Some("UiFontFamily"),
                            t,
                            Some("\u{E8D3}"),
                            loc::t("UiFontFamily"),
                            Some(loc::t("SettingDescUiFontFamily").into()),
                            self.make_searchable_dropdown(
                                "ui-font-family",
                                t,
                                &self.font_picker_focus,
                                &font_options,
                                cx,
                            ),
                            SettingRowLayout::Inline,
                        )
                    },
                    self.setting_row(
                        Some("UiFontSize"),
                        t,
                        Some("\u{E8D3}"),
                        loc::t("UiFontSize"),
                        Some(loc::t("SettingDescUiFontSize").into()),
                        self.setting_slider(
                            "ui-font-size",
                            t,
                            (self.settings.ui_font_size - 9.0) / 15.0,
                            16,
                            loc::t_fmt(
                                "PixelsValue",
                                &[&(self.settings.ui_font_size.round() as i32).to_string()],
                            ),
                            |this, i, _, cx| {
                                let next = (9.0 + i as f32).clamp(9.0, 24.0);
                                if (this.settings.ui_font_size - next).abs() > 0.01 {
                                    this.settings.ui_font_size = next;
                                    fonts::apply_settings(&this.settings);
                                    this.auto_save(cx);
                                }
                            },
                            cx,
                        ),
                        SettingRowLayout::Inline,
                    ),
                ],
            )
            .into_any_element(),
        );

        // ---------------------------------------------------------------------
        // SECTION 6: OLED & Display Care. The separate FPS-cap dropdown that
        // used to live here is gone: the Animations page owns the single FPS
        // control (`animation_fps`), which folds any legacy cap on first edit.
        // ---------------------------------------------------------------------
        let threshold_options: Vec<(String, i32)> = [0, 10, 20, 30, 50]
            .into_iter()
            .map(|value| {
                let label = if value == 0 {
                    format!("{} · 0%", loc::t("WirelessBatteryAlertOff"))
                } else {
                    loc::t_fmt("OpacityPercent", &[&value.to_string()])
                };
                (label, value)
            })
            .collect();
        let shift_minutes = self.settings.burn_in_shift_minutes.clamp(5, 120);
        out.push(
            section_card(
                t,
                loc::t("SectionDisplayCare"),
                vec![
                    self.highlight_target(
                        "SurfaceTrueBlack",
                        t,
                        div()
                            .w_full()
                            .px(px(16.0))
                            .pt(px(10.0))
                            .pb(px(12.0))
                            .text_size(px(fonts::scaled_size(12.0)))
                            .text_color(rgba(t.text_primary))
                            .child(loc::t("SurfaceTrueBlack")),
                    )
                    .into_any_element(),
                    self.setting_row(
                        Some("OledReduceGlow"),
                        t,
                        Some("\u{E706}"),
                        loc::t("OledReduceGlow"),
                        Some(loc::t("OledReduceGlowHelp").into()),
                        self.bool_switch(
                            "sw-oled-reduce-glow",
                            t,
                            BoolSwitchBinding::Custom {
                                checked: self.settings.oled_reduce_glow_enabled,
                                on_toggle: std::rc::Rc::new(|this, win, cx| {
                                    this.settings.oled_reduce_glow_enabled =
                                        !this.settings.oled_reduce_glow_enabled;
                                    this.sync_settings_glass(win);
                                    this.auto_save(cx);
                                }),
                            },
                            cx,
                        ),
                        SettingRowLayout::Inline,
                    ),
                    self.setting_row(
                        Some("BurnInShift"),
                        t,
                        Some("\u{EC4A}"),
                        loc::t("BurnInShift"),
                        Some(loc::t("BurnInShiftHelp").into()),
                        self.bool_switch(
                            "sw-burn-in-shift",
                            t,
                            BoolSwitchBinding::Field {
                                checked: self.settings.burn_in_shift_enabled,
                                field: |s| &mut s.burn_in_shift_enabled,
                            },
                            cx,
                        ),
                        SettingRowLayout::Inline,
                    ),
                    disabled_hint(
                        SharedString::from("hint-page-6"),
                        t,
                        !self.settings.burn_in_shift_enabled,
                        loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("BurnInShift")]),
                        self.setting_row(
                            Some("BurnInShiftInterval"),
                            t,
                            Some("\u{EC4A}"),
                            loc::t("BurnInShiftInterval"),
                            Some(loc::t("BurnInShiftHelp").into()),
                            self.setting_slider(
                                "burn-in-interval",
                                t,
                                (shift_minutes - 5) as f32 / 115.0,
                                116,
                                loc::t_fmt("MinutesShort", &[&shift_minutes.to_string()]),
                                |this, i, _, cx| {
                                    let next = (5 + i as i32).clamp(5, 120);
                                    if this.settings.burn_in_shift_minutes != next {
                                        this.settings.burn_in_shift_minutes = next;
                                        this.auto_save(cx);
                                    }
                                },
                                cx,
                            ),
                            SettingRowLayout::Inline,
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    self.setting_row(
                        Some("OledAutoTrigger"),
                        t,
                        Some("\u{E81E}"),
                        loc::t("OledAutoTrigger"),
                        Some(loc::t("OledAutoTriggerHelp").into()),
                        self.bool_switch(
                            "sw-oled-auto-trigger",
                            t,
                            BoolSwitchBinding::Field {
                                checked: self.settings.oled_auto_trigger_enabled,
                                field: |s| &mut s.oled_auto_trigger_enabled,
                            },
                            cx,
                        ),
                        SettingRowLayout::Inline,
                    ),
                    disabled_hint(
                        SharedString::from("hint-page-7"),
                        t,
                        !self.settings.oled_auto_trigger_enabled,
                        loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("OledAutoTrigger")]),
                        self.setting_row(
                            Some("OledLowBatteryThreshold"),
                            t,
                            Some("\u{E81E}"),
                            loc::t("OledLowBatteryThreshold"),
                            Some(loc::t("OledAutoTriggerHelp").into()),
                            self.enum_dropdown(
                                "oled-low-battery-threshold",
                                t,
                                threshold_options,
                                self.settings.oled_low_battery_threshold,
                                |this, value, cx| {
                                    this.settings.oled_low_battery_threshold = value;
                                    this.auto_save(cx);
                                },
                                cx,
                            ),
                            SettingRowLayout::Inline,
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    self.setting_row(
                        Some("OledAutoOnNightLight"),
                        t,
                        Some("\u{E706}"),
                        loc::t("OledAutoOnNightLight"),
                        Some(loc::t("OledAutoOnNightLightHelp").into()),
                        self.bool_switch(
                            "sw-oled-night-light",
                            t,
                            BoolSwitchBinding::Field {
                                checked: self.settings.oled_auto_on_night_light,
                                field: |s| &mut s.oled_auto_on_night_light,
                            },
                            cx,
                        ),
                        SettingRowLayout::Inline,
                    ),
                    self.setting_row(
                        Some("AmbientMode"),
                        t,
                        Some("\u{E81E}"),
                        loc::t("AmbientMode"),
                        Some(loc::t("AmbientModeHelp").into()),
                        self.bool_switch(
                            "sw-ambient-mode",
                            t,
                            BoolSwitchBinding::Field {
                                checked: self.settings.ambient_mode_enabled,
                                field: |s| &mut s.ambient_mode_enabled,
                            },
                            cx,
                        ),
                        SettingRowLayout::Inline,
                    ),
                ],
            )
            .into_any_element(),
        );
        out
    }
}
