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
            self.mark_target("ThemePack", t, action_bar)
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
                preserve_original_icons: true,
            },
            cx,
        ));
        for pack in built_in_packs.into_iter().chain(custom_packs) {
            let swatches = theme_packs::preview_swatches(&pack, effective_theme);
            let is_built_in = theme_packs::is_built_in(&pack.id);
            let title = pack.display_name().to_owned();
            let preserve_original_icons = pack.manifest.preserve_original_icons;
            theme_cards.push(self.render_theme_card(
                t,
                ThemeCardSpec {
                    id: Some(pack.id),
                    title,
                    is_built_in,
                    swatches,
                    preserve_original_icons,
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
                this.apply_theme_change(Some(win), false, cx);
            },
            cx,
        );

        let radius_label = self.settings.dock_corner_radius.map_or_else(
            || loc::t("Automatic"),
            |r| loc::t_fmt("PixelsValue", &[&r.to_string()]),
        );

        let mut color_mode_rows: Vec<AnyElement> = vec![
            self.target_row("Theme", t, Some("\u{E790}"), loc::t("Theme"), theme_dd),
            self.target_row(
                "ThemeApplicationIcons",
                t,
                Some("\u{E91B}"),
                loc::t("ThemeSectionIcons"),
                ios_switch(
                    "sw-theme-app-icons",
                    t,
                    self.settings.theme_application_icons,
                    cx.listener(|this, _, win, cx| {
                        this.settings.theme_application_icons =
                            !this.settings.theme_application_icons;
                        this.apply_theme_change(Some(win), false, cx);
                    }),
                ),
            ),
            self.target_row(
                "DockCornerRadius",
                t,
                Some("\u{F158}"),
                loc::t("DockCornerRadius"),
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
                    this.apply_theme_change(Some(win), false, cx);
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
                    this.apply_theme_change(Some(win), false, cx);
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
                    this.apply_theme_change(Some(win), false, cx);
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
                    this.apply_theme_change(Some(win), false, cx);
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
                    this.apply_theme_change(Some(win), false, cx);
                }
            },
            cx,
        );
        let island_gap = self.settings.island_gap_dips.clamp(0, 64);
        let container_pct =
            (self.settings.icon_container_opacity.clamp(0.0, 1.0) * 100.0).round() as i32;
        color_mode_rows.extend([
            crate::ui::components::setting_row(
                t,
                Some("\u{E7F4}"),
                loc::t("ShellStyleLabel"),
                shell_style_dd,
            )
            .into_any_element(),
            crate::ui::components::setting_row(
                t,
                Some("\u{F158}"),
                loc::t("CornerStyleLabel"),
                corner_style_dd,
            )
            .into_any_element(),
            disabled_hint(
                SharedString::from("hint-page-0"),
                t,
                self.settings.dock_shell_style != DockShellStyle::SplitIslands,
                loc::t("DisabledReasonSplitIslands"),
                crate::ui::components::setting_row(
                    t,
                    Some("\u{E71E}"),
                    loc::t("IslandGapLabel"),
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
                                this.apply_theme_change(Some(win), false, cx);
                            }
                        },
                        cx,
                    ),
                ),
                self.disabled_hint_state(),
                cx,
            )
            .into_any_element(),
            crate::ui::components::setting_row(
                t,
                Some("\u{E8B0}"),
                loc::t("IconContainerLabel"),
                icon_container_dd,
            )
            .into_any_element(),
            disabled_hint(
                SharedString::from("hint-page-1"),
                t,
                self.settings.icon_container_style == IconContainerStyle::None,
                loc::t("DisabledReasonIconContainerNone"),
                crate::ui::components::setting_row(
                    t,
                    Some("\u{E771}"),
                    loc::t("IconContainerOpacityLabel"),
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
                                this.apply_theme_change(Some(win), false, cx);
                            }
                        },
                        cx,
                    ),
                ),
                self.disabled_hint_state(),
                cx,
            )
            .into_any_element(),
            crate::ui::components::setting_row(
                t,
                Some("\u{E945}"),
                loc::t("ActiveIndicatorLabel"),
                indicator_dd,
            )
            .into_any_element(),
            crate::ui::components::setting_row(
                t,
                Some("\u{E706}"),
                loc::t("GlassRimLabel"),
                rim_dd,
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
                self.target_row(
                    "GlassBlurLabel",
                    t,
                    Some("\u{EB42}"),
                    loc::t("GlassBlurLabel"),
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
                ),
                self.target_row(
                    "GlassSaturationLabel",
                    t,
                    Some("\u{E771}"),
                    loc::t("GlassSaturationLabel"),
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
                ),
                self.target_row(
                    "GlassEdgeGlowLabel",
                    t,
                    Some("\u{E706}"),
                    loc::t("GlassEdgeGlowLabel"),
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
                ),
                self.target_row(
                    "GlassReadabilityLabel",
                    t,
                    Some("\u{E7B3}"),
                    loc::t("GlassReadabilityLabel"),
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
                ),
                self.target_row(
                    "GlassPointerLightLabel",
                    t,
                    Some("\u{E8B0}"),
                    loc::t("GlassPointerLightLabel"),
                    ios_switch(
                        "sw-glass-ptr",
                        t,
                        self.settings.glass_pointer_light,
                        cx.listener(|this, _, win, cx| {
                            this.settings.glass_pointer_light = !this.settings.glass_pointer_light;
                            this.sync_settings_glass(win);
                            this.auto_save(cx);
                        }),
                    ),
                ),
                crate::ui::components::setting_row(
                    t,
                    Some("\u{EB42}"),
                    loc::t("GlassNoiseLabel"),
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
                                this.apply_theme_change(Some(win), false, cx);
                            }
                        },
                        cx,
                    ),
                )
                .into_any_element(),
            ]);
        }
        out.push(section_card(t, loc::t("SectionTheme"), color_mode_rows).into_any_element());

        // ---------------------------------------------------------------------
        // SECTION 4: Consolidated Surfaces & Borders (ZERO duplication!)
        // Preserves ALL search targets: DockBackground, DockOpacity, SurfaceDock/Menu/Widget/Settings,
        // SurfaceOpacityLabel:Dock/Menu/Widget/Settings/Surfaces.
        // ---------------------------------------------------------------------
        let mut surface_rows: Vec<AnyElement> = vec![
            self.mark_target(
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
            self.surface_row(
                t,
                cx,
                "surf-island",
                "DynamicIslandSurface",
                loc::t("DynamicIslandTitle"),
                self.settings.dynamic_island_background,
                |settings, value| settings.dynamic_island_background = value,
            ),
            self.mark_target(
                "DockOpacity",
                t,
                div().child(self.surface_opacity_row(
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
                )),
            )
            .into_any_element(),
            self.mark_target(
                "SurfaceOpacityLabel:Surfaces",
                t,
                div().child(self.surface_opacity_row(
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
                )),
            )
            .into_any_element(),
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
            self.target_row_desc(
                "DynamicIslandOpacity",
                t,
                Some("\u{E8A1}"),
                format!(
                    "{} · {}",
                    loc::t("DynamicIslandTitle"),
                    loc::t("SurfaceOpacityLabel")
                ),
                loc::t("DynamicIslandOpacityDescription"),
                self.setting_slider(
                    "di-opacity",
                    t,
                    ((self.settings.dynamic_island_opacity as f32) - 0.1) / 0.9,
                    19,
                    {
                        let pct = (self.settings.dynamic_island_opacity * 100.0).round() as i32;
                        loc::t_fmt("OpacityPercent", &[&pct.to_string()])
                    },
                    |this, i, _, cx| {
                        let next = (0.10 + (i as f64) * 0.05).clamp(0.10, 1.0);
                        if (this.settings.dynamic_island_opacity - next).abs() > 0.001 {
                            this.settings.dynamic_island_opacity = next;
                            this.auto_save(cx);
                        }
                    },
                    cx,
                ),
            ),
            self.target_row_desc(
                "DynamicIslandUseTheme",
                t,
                Some("\u{E790}"),
                format!(
                    "{} · {}",
                    loc::t("DynamicIslandTitle"),
                    loc::t("DynamicIslandUseTheme")
                ),
                loc::t("SettingDescDynamicIslandUseTheme"),
                self.bool_switch(
                    "di-use-theme",
                    t,
                    self.settings.dynamic_island_use_theme,
                    |s| &mut s.dynamic_island_use_theme,
                    cx,
                ),
            ),
            {
                let island_color = self
                    .settings
                    .dynamic_island_background_hex()
                    .map(str::to_owned);
                let has_island_color = island_color.is_some();
                let swatch_rgba = island_color
                    .as_deref()
                    .and_then(parse_hex_color)
                    .unwrap_or(t.border);
                let color_hover = t.surface_hover;
                let color_btn = div()
                    .id("di-bg-color")
                    .h(px(30.0))
                    .px(px(9.0))
                    .rounded(px(8.0))
                    .bg(rgba(t.surface_muted))
                    .border_1()
                    .border_color(rgba(t.border))
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgba(color_hover)))
                    .active(|s| s.opacity(0.86))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_brush_picker(BrushPickerTarget::DynamicIslandBackground, cx);
                    }))
                    .child(
                        div()
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(rgba(t.border))
                            .bg(rgba(swatch_rgba)),
                    )
                    .child(
                        div()
                            .text_size(px(fonts::scaled_size(11.5)))
                            .text_color(rgba(t.text_primary))
                            .child(island_color.unwrap_or_else(|| loc::t("Automatic"))),
                    );
                self.target_row_desc(
                    "DynamicIslandBackground",
                    t,
                    Some("\u{E790}"),
                    loc::t("DynamicIslandBackground"),
                    loc::t("DynamicIslandBackgroundDescription"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(color_btn)
                        .when(has_island_color, |row| {
                            row.child(compact_card_button(
                                "di-bg-color-clear",
                                t,
                                "×",
                                ButtonVariant::DangerSubtle,
                                cx.listener(|this, _, win, cx| {
                                    this.settings.dynamic_island_background_color = None;
                                    this.settings.dynamic_island_use_theme = true;
                                    this.apply_theme_change(Some(win), false, cx);
                                }),
                            ))
                        }),
                )
            },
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
        let repeat_entity = cx.entity().downgrade();
        let end_repeat = move |_window: &mut gpui::Window, app: &mut gpui::App| {
            let _ = repeat_entity.update(app, SettingsView::end_stepper_repeat);
        };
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
            let step = hold_stepper(
                SharedString::from(format!("{id}-minus")),
                SharedString::from(format!("{id}-plus")),
                t,
                format!("{thickness:.1}"),
                {
                    let read = read.clone();
                    let write = write.clone();
                    cx.listener(move |this, kind, _, cx| {
                        this.begin_stepper_repeat(
                            0,
                            80,
                            5,
                            *kind,
                            -1,
                            read.clone(),
                            write.clone(),
                            cx,
                        );
                    })
                },
                {
                    let read = read.clone();
                    let write = write.clone();
                    cx.listener(move |this, kind, _, cx| {
                        this.begin_stepper_repeat(
                            0,
                            80,
                            5,
                            *kind,
                            1,
                            read.clone(),
                            write.clone(),
                            cx,
                        );
                    })
                },
                end_repeat.clone(),
            );
            let has_custom_color = color.is_some();
            let color_id = SharedString::from(format!("{id}-color"));
            let swatch_rgba = color
                .as_deref()
                .and_then(parse_hex_color)
                .unwrap_or(t.border);
            let color_hover = t.surface_hover;
            let color_btn = div()
                .id(color_id)
                .h(px(30.0))
                .px(px(9.0))
                .rounded(px(8.0))
                .bg(rgba(t.surface_muted))
                .border_1()
                .border_color(rgba(t.border))
                .flex()
                .items_center()
                .gap(px(7.0))
                .cursor_pointer()
                .hover(move |s| s.bg(rgba(color_hover)))
                .active(|s| s.opacity(0.86))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit_border_color(index, cx);
                }))
                .child(
                    div()
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(rgba(t.border))
                        .bg(rgba(swatch_rgba)),
                )
                .child(
                    div()
                        .text_size(px(fonts::scaled_size(11.5)))
                        .text_color(rgba(t.text_primary))
                        .child(color.unwrap_or_else(|| loc::t("Automatic"))),
                );
            surface_rows.push(
                setting_row_desc(
                    t,
                    Some("\u{E790}"),
                    loc::t_fmt(
                        "BorderStyleRowLabel",
                        &[&label, &loc::t("BorderStyleLabel")],
                    ),
                    loc::t("SettingDescBorderStyle"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(step)
                        .child(color_btn)
                        .when(has_custom_color, |row| {
                            row.child(compact_card_button(
                                SharedString::from(format!("{id}-color-clear")),
                                t,
                                "×",
                                ButtonVariant::DangerSubtle,
                                cx.listener(move |this, _, win, cx| {
                                    this.reset_border_picker_color(index, win, cx);
                                }),
                            ))
                        }),
                )
                .into_any_element(),
            );
        }
        out.push(section_card(t, loc::t("SectionSurfaces"), surface_rows).into_any_element());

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
                        setting_row_desc(
                            t,
                            Some("\u{E8D3}"),
                            loc::t("UiFontFamily"),
                            loc::t("SettingDescUiFontFamily"),
                            self.make_searchable_dropdown(
                                "ui-font-family",
                                t,
                                &self.font_picker_focus,
                                &font_options,
                                cx,
                            ),
                        )
                        .into_any_element()
                    },
                    setting_row_desc(
                        t,
                        Some("\u{E8D3}"),
                        loc::t("UiFontSize"),
                        loc::t("SettingDescUiFontSize"),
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
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        );

        // ---------------------------------------------------------------------
        // SECTION 6: Animations (all 5 controls intact)
        // ---------------------------------------------------------------------
        out.push(
            section_card(
                t,
                loc::t("Animations"),
                vec![
                    self.target_row(
                        "Animations",
                        t,
                        Some("\u{E945}"),
                        loc::t("Animations"),
                        self.bool_switch(
                            "sw-anim",
                            t,
                            self.settings.animations_enabled,
                            |s| &mut s.animations_enabled,
                            cx,
                        ),
                    ),
                    disabled_hint(
                        SharedString::from("hint-page-2"),
                        t,
                        !self.settings.animations_enabled,
                        loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("Animations")]),
                        self.target_row(
                            "Magnification",
                            t,
                            Some("\u{E71E}"),
                            loc::t("Magnification"),
                            self.bool_switch(
                                "sw-mag",
                                t,
                                self.settings.magnification_enabled,
                                |s| &mut s.magnification_enabled,
                                cx,
                            ),
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    disabled_hint(
                        SharedString::from("hint-page-3"),
                        t,
                        !self.settings.magnification_enabled,
                        loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("Magnification")]),
                        self.target_row_desc(
                            "MagnificationExpandsDock",
                            t,
                            Some("\u{E71E}"),
                            loc::t("MagnificationExpandsDock"),
                            loc::t("MagnificationExpandsDockDescription"),
                            self.bool_switch(
                                "sw-mag-expands-dock",
                                t,
                                self.settings.magnification_expands_dock,
                                |s| &mut s.magnification_expands_dock,
                                cx,
                            ),
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    disabled_hint(
                        SharedString::from("hint-page-4"),
                        t,
                        !self.settings.animations_enabled || !self.settings.magnification_enabled,
                        DisabledReasons::from_iter(
                            [
                                (!self.settings.animations_enabled).then(|| {
                                    loc::t_fmt(
                                        "DisabledReasonEnableAbove",
                                        &[&loc::t("Animations")],
                                    )
                                }),
                                (!self.settings.magnification_enabled).then(|| {
                                    loc::t_fmt(
                                        "DisabledReasonEnableAbove",
                                        &[&loc::t("Magnification")],
                                    )
                                }),
                            ]
                            .into_iter()
                            .flatten(),
                        ),
                        self.target_row(
                            "FisheyeIntensity",
                            t,
                            Some("\u{E9E9}"),
                            loc::t("FisheyeIntensity"),
                            self.enum_dropdown(
                                "themes-fisheye",
                                t,
                                vec![
                                    (loc::t("FisheyeLow"), FisheyeIntensity::Low),
                                    (loc::t("FisheyeNormal"), FisheyeIntensity::Normal),
                                    (loc::t("FisheyeStrong"), FisheyeIntensity::Strong),
                                ],
                                self.settings.fisheye_intensity,
                                |this, level, cx| {
                                    this.settings.fisheye_intensity = level;
                                    this.settings.icon_animations.magnify_size = None;
                                    this.auto_save(cx);
                                },
                                cx,
                            ),
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    {
                        let max_hz = win32::max_connected_refresh_hz().max(15);
                        let max_step = (max_hz - 15 + 1) as usize;
                        let current_step = match self.settings.animation_fps {
                            Some(fps) => (fps.clamp(15, max_hz) - 15) as usize,
                            None => max_step,
                        };
                        let fps_label = match self.settings.animation_fps {
                            Some(fps) => loc::t_fmt(
                                "AnimationFpsValue",
                                &[&fps.clamp(15, max_hz).to_string()],
                            ),
                            None => loc::t_fmt(
                                "AnimationFpsAutoWithCap",
                                &[&loc::t("AnimationFpsAuto"), &max_hz.to_string()],
                            ),
                        };
                        disabled_hint(
                            SharedString::from("hint-page-5"),
                            t,
                            !self.settings.animations_enabled,
                            loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("Animations")]),
                            self.target_row(
                                "AnimationFps",
                                t,
                                Some("\u{EC4A}"),
                                loc::t("AnimationFps"),
                                self.setting_slider(
                                    "anim-fps",
                                    t,
                                    current_step as f32 / max_step.max(1) as f32,
                                    max_step + 1,
                                    fps_label,
                                    move |this, i, _, cx| {
                                        let next = if i >= max_step {
                                            None
                                        } else {
                                            Some((15 + i as u32).min(max_hz))
                                        };
                                        if this.settings.animation_fps != next {
                                            this.settings.animation_fps = next;
                                            this.auto_save(cx);
                                        }
                                    },
                                    cx,
                                ),
                            ),
                            self.disabled_hint_state(),
                            cx,
                        )
                        .into_any_element()
                    },
                ],
            )
            .into_any_element(),
        );

        // ---------------------------------------------------------------------
        // SECTION 7: OLED & Display Care (all 8 controls intact)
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
        let fps_cap_options: Vec<(String, i32)> = [0, 30, 60, 120]
            .into_iter()
            .map(|value| {
                let label = if value == 0 {
                    loc::t("FpsUnlimited")
                } else {
                    loc::t_fmt("AnimationFpsValue", &[&value.to_string()])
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
                    self.mark_target(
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
                    setting_row_desc(
                        t,
                        Some("\u{E706}"),
                        loc::t("OledReduceGlow"),
                        loc::t("OledReduceGlowHelp"),
                        ios_switch(
                            "sw-oled-reduce-glow",
                            t,
                            self.settings.oled_reduce_glow_enabled,
                            cx.listener(|this, _, win, cx| {
                                this.settings.oled_reduce_glow_enabled =
                                    !this.settings.oled_reduce_glow_enabled;
                                this.sync_settings_glass(win);
                                this.auto_save(cx);
                            }),
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{EC4A}"),
                        loc::t("BurnInShift"),
                        loc::t("BurnInShiftHelp"),
                        self.bool_switch(
                            "sw-burn-in-shift",
                            t,
                            self.settings.burn_in_shift_enabled,
                            |s| &mut s.burn_in_shift_enabled,
                            cx,
                        ),
                    )
                    .into_any_element(),
                    disabled_hint(
                        SharedString::from("hint-page-6"),
                        t,
                        !self.settings.burn_in_shift_enabled,
                        loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("BurnInShift")]),
                        setting_row_desc(
                            t,
                            Some("\u{EC4A}"),
                            loc::t("BurnInShiftInterval"),
                            loc::t("BurnInShiftHelp"),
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
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E81E}"),
                        loc::t("OledAutoTrigger"),
                        loc::t("OledAutoTriggerHelp"),
                        self.bool_switch(
                            "sw-oled-auto-trigger",
                            t,
                            self.settings.oled_auto_trigger_enabled,
                            |s| &mut s.oled_auto_trigger_enabled,
                            cx,
                        ),
                    )
                    .into_any_element(),
                    disabled_hint(
                        SharedString::from("hint-page-7"),
                        t,
                        !self.settings.oled_auto_trigger_enabled,
                        loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("OledAutoTrigger")]),
                        setting_row_desc(
                            t,
                            Some("\u{E81E}"),
                            loc::t("OledLowBatteryThreshold"),
                            loc::t("OledAutoTriggerHelp"),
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
                        ),
                        self.disabled_hint_state(),
                        cx,
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E706}"),
                        loc::t("OledAutoOnNightLight"),
                        loc::t("OledAutoOnNightLightHelp"),
                        self.bool_switch(
                            "sw-oled-night-light",
                            t,
                            self.settings.oled_auto_on_night_light,
                            |s| &mut s.oled_auto_on_night_light,
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E81E}"),
                        loc::t("AmbientMode"),
                        loc::t("AmbientModeHelp"),
                        self.bool_switch(
                            "sw-ambient-mode",
                            t,
                            self.settings.ambient_mode_enabled,
                            |s| &mut s.ambient_mode_enabled,
                            cx,
                        ),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E945}"),
                        loc::t("AnimationFpsCap"),
                        loc::t("AnimationFpsCapHelp"),
                        self.enum_dropdown(
                            "animation-fps-cap",
                            t,
                            fps_cap_options,
                            self.settings.animation_fps_cap,
                            |this, value, cx| {
                                this.settings.animation_fps_cap = value;
                                this.auto_save(cx);
                            },
                            cx,
                        ),
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        );
        out
    }
}
