// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
use crate::dock::layout;
use crate::ui::settings::*;
use opentaskbar_core::settings::{MAX_ICON_PADDING, MIN_ICON_PADDING, dock_metrics};

/// `(first percent, step count)` of a one-percent-per-step slider over a ratio range.
pub(super) fn percent_slider_range(min: f64, max: f64) -> (i32, usize) {
    let first = (min * 100.0).round() as i32;
    let last = (max * 100.0).round() as i32;
    (first, (last - first) as usize + 1)
}

impl SettingsView {
    pub(crate) fn render_dock(&self, t: &UiTheme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let align_dd = self.enum_dropdown(
            "dock-align",
            t,
            vec![
                (loc::t("Left"), DockPosition::Left),
                (loc::t("Center"), DockPosition::Center),
                (loc::t("Right"), DockPosition::Right),
            ],
            self.settings.position,
            |this, pos, cx| {
                this.settings.position = pos;
                this.auto_save(cx);
            },
            cx,
        );
        let size_dd = self.enum_dropdown(
            "dock-size",
            t,
            vec![
                (loc::t("SizeExtraSmall"), DockSize::ExtraSmall),
                (loc::t("SizeSmall"), DockSize::Small),
                (loc::t("SizeCompact"), DockSize::Compact),
                (loc::t("SizeMedium"), DockSize::Medium),
                (loc::t("SizeLarge"), DockSize::Large),
                (loc::t("SizeExtraLarge"), DockSize::ExtraLarge),
            ],
            self.settings.size,
            |this, sz, cx| {
                this.settings.size = sz;
                let_size_controls_set_height(&mut this.settings);
                this.auto_save(cx);
            },
            cx,
        );
        let autohide_dd = self.enum_dropdown(
            "dock-autohide",
            t,
            vec![
                (loc::t("HotkeyDisabled"), AutoHideMode::Disabled),
                (loc::t("AutoHideSmart"), AutoHideMode::Smart),
                (loc::t("AutoHideAlways"), AutoHideMode::Always),
            ],
            self.settings.auto_hide,
            |this, mode, cx| {
                this.settings.auto_hide = mode;
                this.auto_save(cx);
            },
            cx,
        );
        let start_placement_dd = self.enum_dropdown(
            "start-placement",
            t,
            vec![
                (loc::t("PlacementStart"), StartButtonPlacement::Start),
                (loc::t("PlacementEnd"), StartButtonPlacement::End),
                (loc::t("PlacementHidden"), StartButtonPlacement::Hidden),
                (
                    loc::t("PlacementInWidgets"),
                    StartButtonPlacement::InWidgets,
                ),
            ],
            self.settings.start_placement,
            |this, placement, cx| {
                this.settings.start_placement = placement;
                this.auto_save(cx);
            },
            cx,
        );

        let scale_pct = (self.settings.dock_scale * 100.0).round() as i32;
        let icon_scale_pct = (self.settings.dock_icon_scale * 100.0).round() as i32;
        // Percent sliders with one step per percent.
        let (scale_min, scale_steps) =
            percent_slider_range(dock_metrics::MIN_DOCK_SCALE, dock_metrics::MAX_DOCK_SCALE);
        let (icon_min, icon_steps) =
            percent_slider_range(dock_metrics::MIN_ICON_SCALE, dock_metrics::MAX_ICON_SCALE);
        let width_label = self.settings.dock_custom_width_dips.map_or_else(
            || loc::t("DockWidthAuto"),
            |w| {
                loc::t_fmt(
                    "DockWidthPixelsValue",
                    &[&loc::t("DockWidthPixels"), &format!("{w:.0}")],
                )
            },
        );

        // Runtime layout modes (WS-1 fields). These feed `dock::apply_runtime_settings`
        // through the saved `DockSettings`, so no dock restart is needed.
        let content_align = self.enum_dropdown(
            "dock-content-align",
            t,
            vec![
                (loc::t("ContentAlignStart"), DockContentAlignment::Left),
                (loc::t("ContentAlignCenter"), DockContentAlignment::Center),
                (loc::t("ContentAlignEnd"), DockContentAlignment::Right),
                (loc::t("ContentAlignSplit"), DockContentAlignment::Split),
            ],
            self.settings.content_alignment,
            |this, value, cx| {
                this.settings.content_alignment = value;
                this.auto_save(cx);
            },
            cx,
        );
        let width_mode = self.enum_dropdown(
            "dock-width-mode",
            t,
            vec![
                (loc::t("UnitAuto"), DockWidthMode::Auto),
                (loc::t("UnitPixels"), DockWidthMode::Pixels),
                (loc::t("UnitPercent"), DockWidthMode::Percent),
                (loc::t("DockWidthFill"), DockWidthMode::Fill),
            ],
            self.settings.dock_width_mode,
            |this, value, cx| {
                this.settings.dock_width_mode = value;
                if value != DockWidthMode::Auto {
                    this.settings.full_width = false;
                }
                this.auto_save(cx);
            },
            cx,
        );
        let height_mode = self.enum_dropdown(
            "dock-height-mode",
            t,
            vec![
                (loc::t("UnitAuto"), DockHeightMode::Auto),
                (loc::t("UnitPixels"), DockHeightMode::Pixels),
                (loc::t("UnitPercent"), DockHeightMode::Percent),
                (loc::t("DockHeightFill"), DockHeightMode::Fill),
            ],
            self.settings.dock_height_mode,
            |this, value, cx| {
                this.settings.dock_height_mode = value;
                this.auto_save(cx);
            },
            cx,
        );
        let top_gap_unit = self.enum_dropdown(
            "dock-top-gap-unit",
            t,
            vec![
                (loc::t("UnitPixels"), DockGapUnit::Pixels),
                (loc::t("UnitPercent"), DockGapUnit::Percent),
            ],
            self.settings.dock_top_gap_unit,
            |this, value, cx| {
                this.settings.dock_top_gap_unit = value;
                this.auto_save(cx);
            },
            cx,
        );
        let width_value_label = match self.settings.dock_width_mode {
            DockWidthMode::Pixels => loc::t("DockWidthPixels"),
            DockWidthMode::Percent => loc::t("DockWidthPercent"),
            _ => loc::t("DockWidthMode"),
        };
        let (width_min, width_max, width_step) =
            dock_width_stepper_bounds(self.settings.dock_width_mode);
        let width_value = self.number_stepper_with_suffix(
            "dock-width-value",
            t,
            match self.settings.dock_width_mode {
                DockWidthMode::Percent => self.settings.dock_width_percent,
                _ => self.settings.dock_width_pixels,
            },
            unit_suffix(self.settings.dock_width_mode == DockWidthMode::Percent),
            width_min,
            width_max,
            width_step,
            |s| {
                if s.dock_width_mode == DockWidthMode::Percent {
                    s.dock_width_percent
                } else {
                    s.dock_width_pixels
                }
            },
            |s, value| {
                if s.dock_width_mode == DockWidthMode::Percent {
                    s.dock_width_percent = value;
                } else {
                    s.dock_width_pixels = value;
                }
            },
            cx,
        );
        let height_value_label = match self.settings.dock_height_mode {
            DockHeightMode::Pixels => loc::t("DockHeightPixels"),
            DockHeightMode::Percent => loc::t("DockHeightPercent"),
            _ => loc::t("DockHeightMode"),
        };
        let (height_min, height_max, height_step) =
            dock_height_stepper_bounds(self.settings.dock_height_mode);
        let height_value = self.number_stepper_with_suffix(
            "dock-height-value",
            t,
            match self.settings.dock_height_mode {
                DockHeightMode::Percent => self.settings.dock_height_percent,
                _ => self.settings.dock_height_pixels,
            },
            unit_suffix(self.settings.dock_height_mode == DockHeightMode::Percent),
            height_min,
            height_max,
            height_step,
            |s| {
                if s.dock_height_mode == DockHeightMode::Percent {
                    s.dock_height_percent
                } else {
                    s.dock_height_pixels
                }
            },
            |s, value| {
                if s.dock_height_mode == DockHeightMode::Percent {
                    s.dock_height_percent = value;
                } else {
                    s.dock_height_pixels = value;
                }
            },
            cx,
        );
        let (top_gap_min, top_gap_max, top_gap_step) =
            dock_top_gap_stepper_bounds(self.settings.dock_top_gap_unit);
        let top_gap_value = self.number_stepper_with_suffix(
            "dock-top-gap-value",
            t,
            match self.settings.dock_top_gap_unit {
                DockGapUnit::Percent => self.settings.dock_top_gap_percent,
                DockGapUnit::Pixels => self.settings.dock_top_gap_pixels,
            },
            unit_suffix(self.settings.dock_top_gap_unit == DockGapUnit::Percent),
            top_gap_min,
            top_gap_max,
            top_gap_step,
            |s| {
                if s.dock_top_gap_unit == DockGapUnit::Percent {
                    s.dock_top_gap_percent
                } else {
                    s.dock_top_gap_pixels
                }
            },
            |s, value| {
                if s.dock_top_gap_unit == DockGapUnit::Percent {
                    s.dock_top_gap_percent = value;
                } else {
                    s.dock_top_gap_pixels = value;
                }
            },
            cx,
        );

        // Auto/Fill sizes are computed by the dock, so their numeric steppers are hidden.
        let mut layout_rows = vec![
            self.target_row(
                "DockAlignment",
                t,
                Some("\u{E8E3}"),
                loc::t("DockAlignment"),
                align_dd,
            ),
            self.target_row(
                "ContentAlignment",
                t,
                Some("\u{E8E3}"),
                loc::t("ContentAlignment"),
                content_align,
            ),
            self.target_row(
                "DockWidthMode",
                t,
                Some(DOCK_WIDTH_GLYPH),
                loc::t("DockWidthMode"),
                width_mode,
            ),
        ];
        if dock_width_has_value(self.settings.dock_width_mode) {
            layout_rows.push(self.target_row(
                "DockWidthValue",
                t,
                Some(DOCK_WIDTH_GLYPH),
                width_value_label,
                width_value,
            ));
        }
        layout_rows.push(self.target_row(
            "DockHeightMode",
            t,
            Some(DOCK_HEIGHT_GLYPH),
            loc::t("DockHeightMode"),
            height_mode,
        ));
        if dock_height_has_value(self.settings.dock_height_mode) {
            layout_rows.push(self.target_row(
                "DockHeightValue",
                t,
                Some(DOCK_HEIGHT_GLYPH),
                height_value_label,
                height_value,
            ));
        }
        // Top spacing only applies to side docks that are not in Fill height mode;
        // hiding it elsewhere avoids showing an inert control on bottom docks.
        if self.settings.edge != opentaskbar_core::settings::DockEdge::Bottom
            && self.settings.dock_height_mode != DockHeightMode::Fill
        {
            layout_rows.extend([
                self.target_row(
                    "DockTopGap",
                    t,
                    Some(DOCK_GAP_GLYPH),
                    loc::t("DockTopGapUnit"),
                    top_gap_unit,
                ),
                self.target_row(
                    "DockTopGapValue",
                    t,
                    Some(DOCK_GAP_GLYPH),
                    loc::t("DockTopGap"),
                    top_gap_value,
                ),
            ]);
        }
        layout_rows.extend([
            self.target_row("DockSize", t, Some("\u{E9A6}"), loc::t("DockSize"), size_dd),
            self.target_row(
                "StartPlacement",
                t,
                Some("\u{E7C5}"),
                loc::t("StartButtonPlacement"),
                start_placement_dd,
            ),
        ]);
        // The widget-order slot only exists for an in-widgets start button: hiding the row
        // everywhere else removes a control that had no visible effect.
        if self.settings.start_placement == StartButtonPlacement::InWidgets {
            layout_rows.push(self.target_row(
                "StartWidgetIndex",
                t,
                Some("\u{E9A6}"),
                loc::t("StartWidgetIndex"),
                self.number_stepper(
                    "start-widget-index",
                    t,
                    self.settings.start_widget_index,
                    0,
                    32,
                    |s| s.start_widget_index,
                    |s, v| s.start_widget_index = v,
                    cx,
                ),
            ));
        }
        layout_rows.extend([
            self.target_row(
                "DockScale",
                t,
                Some("\u{E8A3}"),
                loc::t("DockScale"),
                self.setting_slider(
                    "sc",
                    t,
                    (scale_pct - scale_min) as f32 / (scale_steps - 1) as f32,
                    scale_steps,
                    loc::t_fmt("OpacityPercent", &[&scale_pct.to_string()]),
                    move |this, i, _, cx| {
                        let next = f64::from(scale_min + i as i32) / 100.0;
                        if (this.settings.dock_scale - next).abs() > 0.001 {
                            this.settings.dock_scale = next;
                            let_size_controls_set_height(&mut this.settings);
                            this.live_save(cx);
                        }
                    },
                    cx,
                ),
            ),
            self.target_row(
                "DockIconScale",
                t,
                Some("\u{E8A3}"),
                loc::t("DockIconScale"),
                self.setting_slider(
                    "isc",
                    t,
                    (icon_scale_pct - icon_min) as f32 / (icon_steps - 1) as f32,
                    icon_steps,
                    loc::t_fmt("OpacityPercent", &[&icon_scale_pct.to_string()]),
                    move |this, i, _, cx| {
                        let next = f64::from(icon_min + i as i32) / 100.0;
                        if (this.settings.dock_icon_scale - next).abs() > 0.001 {
                            this.settings.dock_icon_scale = next;
                            this.live_save(cx);
                        }
                    },
                    cx,
                ),
            ),
            self.target_row(
                "DockBottomGap",
                t,
                Some(DOCK_GAP_GLYPH),
                loc::t("DockBottomGap"),
                self.setting_slider(
                    "gap",
                    t,
                    self.settings.dock_bottom_gap_pixels as f32 / 32.0,
                    17,
                    loc::t_fmt(
                        "PixelsValue",
                        &[&self.settings.dock_bottom_gap_pixels.to_string()],
                    ),
                    |this, i, _, cx| {
                        let next = ((i as i32) * 2).clamp(0, 32);
                        if this.settings.dock_bottom_gap_pixels != next {
                            this.settings.dock_bottom_gap_pixels = next;
                            this.live_save(cx);
                        }
                    },
                    cx,
                ),
            ),
            self.target_row(
                "DockContentEdgePad",
                t,
                Some(DOCK_GAP_GLYPH),
                loc::t("DockContentEdgePad"),
                self.setting_slider(
                    "edge-pad",
                    t,
                    layout::configured_edge_pad(&self.settings) as f32
                        / layout::CONTENT_EDGE_PAD_MAX_DIPS as f32,
                    (layout::CONTENT_EDGE_PAD_MAX_DIPS / 2 + 1) as usize,
                    loc::t_fmt(
                        "PixelsValue",
                        &[&layout::configured_edge_pad(&self.settings).to_string()],
                    ),
                    |this, i, _, cx| {
                        let next = (i as i64 * 2).clamp(0, layout::CONTENT_EDGE_PAD_MAX_DIPS);
                        if layout::configured_edge_pad(&this.settings) != next {
                            widgets::set_setting(
                                &mut this.settings,
                                layout::CONTENT_EDGE_PAD_SETTING,
                                serde_json::json!(next),
                            );
                            this.live_save(cx);
                        }
                    },
                    cx,
                ),
            ),
            self.target_row(
                "DockIconPadding",
                t,
                Some("\u{E96E}"),
                loc::t("DockIconPadding"),
                self.setting_slider(
                    "pad",
                    t,
                    (self.settings.dock_icon_padding - MIN_ICON_PADDING) as f32
                        / (MAX_ICON_PADDING - MIN_ICON_PADDING) as f32,
                    (MAX_ICON_PADDING - MIN_ICON_PADDING) as usize + 1,
                    loc::t_fmt(
                        "PixelsValue",
                        &[&self.settings.dock_icon_padding.to_string()],
                    ),
                    |this, i, _, cx| {
                        let next =
                            (MIN_ICON_PADDING + i as i32).clamp(MIN_ICON_PADDING, MAX_ICON_PADDING);
                        if this.settings.dock_icon_padding != next {
                            this.settings.dock_icon_padding = next;
                            this.live_save(cx);
                        }
                    },
                    cx,
                ),
            ),
            self.target_row(
                "AiUsageCompact",
                t,
                Some("\u{E9D9}"),
                loc::t("AiUsageCompact"),
                self.extra_bool_switch("sw-ai-compact", t, "AiUsageCompact", false, cx),
            ),
            setting_row_desc(
                t,
                Some("\u{E72C}"),
                width_label,
                loc::t("SettingDescResetDockWidth"),
                button(
                    "btn-reset-width",
                    t,
                    loc::t("Reset"),
                    ButtonVariant::Secondary,
                    cx.listener(|this, _, _, cx| {
                        this.settings.dock_custom_width_dips = None;
                        this.auto_save(cx);
                    }),
                ),
            )
            .into_any_element(),
        ]);

        if self.settings.dock_width_mode == DockWidthMode::Auto {
            layout_rows.push(self.target_row(
                "LayoutFullWidth",
                t,
                Some("\u{E740}"),
                loc::t("LayoutFullWidth"),
                self.bool_switch(
                    "sw-fullw",
                    t,
                    self.settings.full_width,
                    |s| &mut s.full_width,
                    cx,
                ),
            ));
        }

        vec![
            section_card(t, loc::t("SectionDockLayout"), layout_rows).into_any_element(),
            section_card(
                t,
                loc::t("SectionBehavior"),
                vec![
                    self.target_row(
                        "AutoHide",
                        t,
                        Some("\u{ED1A}"),
                        loc::t("AutoHide"),
                        autohide_dd,
                    ),
                    setting_row_desc(
                        t,
                        Some("\u{E7F4}"),
                        loc::t("SectionDisplays"),
                        loc::t("SettingsPageDisplaysDescription"),
                        button(
                            "dock-open-displays",
                            t,
                            loc::t("DisplayOpenSettings"),
                            ButtonVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                this.open_dropdown = None;
                                this.page = SettingsPage::Displays;
                                this.refresh_display_monitors(cx);
                                this.highlight_row = None;
                                this.scroll_anchor = None;
                                this.scroll_handle.set_offset(gpui::point(px(0.0), px(0.0)));
                                cx.notify();
                            }),
                        ),
                    )
                    .into_any_element(),
                    self.target_row_desc(
                        "PreviewsEnabled",
                        t,
                        Some("\u{E7C4}"),
                        loc::t("PreviewsEnabled"),
                        loc::t("SettingDescPreviewsEnabled"),
                        self.bool_switch(
                            "sw-previews",
                            t,
                            self.settings.previews_enabled,
                            |s| &mut s.previews_enabled,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "WheelVolumeEnabled",
                        t,
                        Some("\u{E767}"),
                        loc::t("WheelVolume"),
                        self.extra_bool_switch(
                            "sw-wheel-volume",
                            t,
                            widgets::AUDIO_WHEEL_VOLUME_SETTING,
                            true,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "FocusMode",
                        t,
                        Some("\u{E708}"),
                        loc::t("FocusMode"),
                        self.bool_switch(
                            "sw-focus",
                            t,
                            self.settings.focus_mode,
                            |s| &mut s.focus_mode,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "RevealDockOnWinKey",
                        t,
                        Some("\u{E765}"),
                        loc::t("RevealDockOnWinKey"),
                        self.bool_switch(
                            "sw-winkey",
                            t,
                            self.settings.reveal_dock_on_win_key,
                            |s| &mut s.reveal_dock_on_win_key,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "CurrentDesktopOnly",
                        t,
                        Some("\u{E7C4}"),
                        loc::t("CurrentDesktopOnly"),
                        self.bool_switch(
                            "sw-vdesk",
                            t,
                            self.settings.current_desktop_only,
                            |s| &mut s.current_desktop_only,
                            cx,
                        ),
                    ),
                ],
            )
            .into_any_element(),
            section_card(
                t,
                loc::t("SectionInteractions"),
                vec![
                    self.target_row(
                        "ShowStartButton",
                        t,
                        Some("\u{E8A9}"),
                        loc::t("ShowStartButton"),
                        self.bool_switch(
                            "sw-start-btn",
                            t,
                            self.settings.show_start_button,
                            |s| &mut s.show_start_button,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "ShowSearchButton",
                        t,
                        Some("\u{E721}"),
                        loc::t("ShowSearchButton"),
                        self.bool_switch(
                            "sw-search-btn",
                            t,
                            self.settings.show_search_button,
                            |s| &mut s.show_search_button,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "ShowTaskViewButton",
                        t,
                        Some("\u{E7C4}"),
                        loc::t("ShowTaskViewButton"),
                        self.bool_switch(
                            "sw-taskview-btn",
                            t,
                            self.settings.show_task_view_button,
                            |s| &mut s.show_task_view_button,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "StartButtonColor",
                        t,
                        Some("\u{E790}"),
                        loc::t("StartButtonColor"),
                        self.shell_color_control(t, cx, crate::dock::ShellButton::Start),
                    ),
                    self.target_row(
                        "SearchButtonColor",
                        t,
                        Some("\u{E790}"),
                        loc::t("SearchButtonColor"),
                        self.shell_color_control(t, cx, crate::dock::ShellButton::Search),
                    ),
                    self.target_row(
                        "TaskViewButtonColor",
                        t,
                        Some("\u{E790}"),
                        loc::t("TaskViewButtonColor"),
                        self.shell_color_control(t, cx, crate::dock::ShellButton::TaskView),
                    ),
                    self.target_row(
                        "TrayApps",
                        t,
                        Some("\u{E70E}"),
                        loc::t("TrayApps"),
                        self.bool_switch(
                            "sw-tray",
                            t,
                            self.settings.show_tray_button,
                            |s| &mut s.show_tray_button,
                            cx,
                        ),
                    ),
                    // Right-click source for the tray apps button: OpenTaskBar's own menu (ON)
                    // or each background app's native tray context menu (OFF).
                    self.target_row_desc(
                        "TrayUseCustomMenu",
                        t,
                        Some("\u{E700}"),
                        loc::t("TrayUseCustomMenu"),
                        loc::t("SettingDescTrayUseCustomMenu"),
                        self.extra_bool_switch(
                            "sw-tray-custom-menu",
                            t,
                            "TrayUseCustomMenu",
                            false,
                            cx,
                        ),
                    ),
                    // Pinned background apps: icons beside the tray button (OFF)
                    // or only at the top of the tray flyout (ON).
                    self.target_row_desc(
                        "TrayPinsInFlyoutOnly",
                        t,
                        Some("\u{E718}"),
                        loc::t("TrayPinsInFlyoutOnly"),
                        loc::t("SettingDescTrayPinsInFlyoutOnly"),
                        self.extra_bool_switch(
                            "sw-tray-pins-flyout-only",
                            t,
                            "TrayPinsInFlyoutOnly",
                            false,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "RecycleBin",
                        t,
                        Some("\u{E74D}"),
                        loc::t("RecycleBin"),
                        self.bool_switch(
                            "sw-bin",
                            t,
                            self.settings.show_recycle_bin,
                            |s| &mut s.show_recycle_bin,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "WidgetShowDesktop",
                        t,
                        Some("\u{E7F8}"),
                        loc::t("WidgetShowDesktop"),
                        self.bool_switch(
                            "sw-sd",
                            t,
                            self.settings.show_desktop_button,
                            |s| &mut s.show_desktop_button,
                            cx,
                        ),
                    ),
                    self.target_row(
                        "MiddleClickAction",
                        t,
                        Some("\u{E962}"),
                        loc::t("MiddleClickAction"),
                        self.enum_dropdown(
                            "dock-mclick",
                            t,
                            vec![
                                (loc::t("MiddleClickNewWindow"), MiddleClickAction::NewWindow),
                                (loc::t("MiddleClickClose"), MiddleClickAction::CloseWindow),
                                (loc::t("MiddleClickNothing"), MiddleClickAction::Nothing),
                            ],
                            self.settings.middle_click_action,
                            |this, act, cx| {
                                this.settings.middle_click_action = act;
                                this.auto_save(cx);
                            },
                            cx,
                        ),
                    ),
                ],
            )
            .into_any_element(),
        ]
    }
}
