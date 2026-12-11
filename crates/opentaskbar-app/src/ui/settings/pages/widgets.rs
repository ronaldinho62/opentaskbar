// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::redundant_closure_for_method_calls)]
use crate::ui::settings::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WidgetGridRow<'a> {
    Expanded(&'a str),
    Columns {
        cards: [&'a str; 2],
        count: usize,
        columns: usize,
    },
}

/// Minimum width needed by one collapsed card (padding/border chrome + controls +
/// readable text) at `font_scale` (`1.0` = 13 px reference scale).
pub(crate) fn widget_card_min_width(font_scale: f32) -> f32 {
    let scale = if font_scale.is_finite() {
        font_scale.max(1.0)
    } else {
        1.0
    };
    let chrome = widget_card::PADDING * 2.0 + 2.0;
    chrome + (widget_card::MIN_CONTENT_WIDTH - chrome) * scale
}

/// Computes `1` or `2` widget grid columns deterministically from available content width
/// and UI font scale so two-column cards never squish below a readable width.
pub(crate) fn widget_grid_columns(available_width: f32, font_scale: f32) -> usize {
    if !available_width.is_finite() {
        return 1;
    }
    let min_two_col = widget_card_min_width(font_scale) * 2.0 + widget_card::COLUMN_GAP;
    if available_width >= min_two_col { 2 } else { 1 }
}

/// Column width formula `(AvailableContentWidth - ColumnGap) / Columns` for tests and
/// geometry checks; live GPUI slots use zero-padding `flex_1().min_w_0()` wrappers so
/// Taffy resolves the exact same division inside the active scroll container.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn widget_column_width(available_width: f32, columns: usize) -> f32 {
    if !available_width.is_finite() {
        return 0.0;
    }
    let cols = columns.max(1);
    let total_gap = widget_card::COLUMN_GAP * (cols - 1) as f32;
    ((available_width - total_gap) / cols as f32).max(0.0)
}

/// Pure row planner shared with tests: pairs collapsed cards up to `columns` (`1` or `2`)
/// and flushes expanded cards onto their own full-width row.
pub(crate) fn plan_widget_rows<'a>(
    ids: &[&'a str],
    expanded_id: Option<&str>,
    columns: usize,
) -> Vec<WidgetGridRow<'a>> {
    let cols = columns.clamp(1, 2);
    let mut rows = Vec::new();
    let mut pending: Vec<&'a str> = Vec::with_capacity(cols);

    let flush = |pending: &mut Vec<&'a str>, rows: &mut Vec<WidgetGridRow<'a>>| {
        if pending.is_empty() {
            return;
        }
        let count = pending.len();
        rows.push(WidgetGridRow::Columns {
            cards: [pending[0], pending.get(1).copied().unwrap_or("")],
            count,
            columns: cols,
        });
        pending.clear();
    };

    for &id in ids {
        if expanded_id == Some(id) && widget_has_card_drawer(id) {
            flush(&mut pending, &mut rows);
            rows.push(WidgetGridRow::Expanded(id));
        } else {
            pending.push(id);
            if pending.len() >= cols {
                flush(&mut pending, &mut rows);
            }
        }
    }
    flush(&mut pending, &mut rows);
    rows
}

impl SettingsView {
    pub(crate) fn render_widgets(
        &self,
        t: &UiTheme,
        is_dark: bool,
        columns: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out: Vec<AnyElement> = Vec::new();

        let active_widgets: Vec<_> = widgets::active_widgets(&self.settings)
            .into_iter()
            .filter(|widget| {
                matches!(self.widget_category, "All" | "Active")
                    || self.widget_category == widget.category
            })
            .collect();
        if !active_widgets.is_empty() {
            let placement_rows = active_widgets
                .iter()
                .map(|widget| {
                    self.setting_row(
                        None,
                        t,
                        Some("\u{E8A1}"),
                        widgets::widget_name(widget.id),
                        Some(loc::t("DynamicIslandWidgetLocationDescription").into()),
                        self.render_widget_placement_dropdown(
                            format!("widget-placement-{}", widget.id),
                            widget.id,
                            t,
                            cx,
                        ),
                        SettingRowLayout::Inline,
                    )
                    .into_any_element()
                })
                .collect();
            out.push(
                section_card(t, loc::t("DynamicIslandWidgetLocation"), placement_rows)
                    .into_any_element(),
            );
        }

        if !active_widgets.is_empty() {
            let per_widget = self.settings.widget_density_per_widget();
            let scope = segmented_track(
                t,
                vec![
                    segmented_item(
                        "widget-density-scope-general",
                        t,
                        loc::t("General"),
                        !per_widget,
                        cx.listener(|this, _, _, cx| {
                            if this.settings.widget_density_per_widget() {
                                this.settings.set_widget_density_per_widget(false);
                                this.auto_save(cx);
                                cx.notify();
                            }
                        }),
                    ),
                    segmented_item(
                        "widget-density-scope-per-widget",
                        t,
                        loc::t("WidgetDensityPerWidget"),
                        per_widget,
                        cx.listener(|this, _, _, cx| {
                            if !this.settings.widget_density_per_widget() {
                                this.settings.set_widget_density_per_widget(true);
                                this.auto_save(cx);
                                cx.notify();
                            }
                        }),
                    ),
                ],
            );
            let mut density_rows: Vec<AnyElement> = vec![
                self.setting_row(
                    None,
                    t,
                    Some("\u{E8B0}"),
                    loc::t("WidgetDensity"),
                    Some(loc::t("SettingDescWidgetDensityScope").into()),
                    scope,
                    SettingRowLayout::Inline,
                )
                .into_any_element(),
            ];
            if per_widget {
                for widget in &active_widgets {
                    density_rows.push(
                        self.setting_row(
                            None,
                            t,
                            Some("\u{E80A}"),
                            widgets::widget_name(widget.id),
                            Some(loc::t("SettingDescWidgetDensity").into()),
                            self.render_widget_density_dropdown(widget.id, t, cx),
                            SettingRowLayout::Inline,
                        )
                        .into_any_element(),
                    );
                }
            } else {
                let density_opts: Vec<DropdownOption> = [
                    (WidgetDensityMode::Auto, loc::t("WidgetDensityAuto")),
                    (WidgetDensityMode::Compact, loc::t("WidgetDensityCompact")),
                    (WidgetDensityMode::Full, loc::t("WidgetDensityFull")),
                ]
                .into_iter()
                .map(|(mode, label)| {
                    let entity = cx.entity().downgrade();
                    DropdownOption {
                        label: SharedString::from(label),
                        flag_path: None,
                        glyph: None,
                        selected: self.settings.global_widget_density == mode,
                        on_select: std::rc::Rc::new(move |_win, app| {
                            let _ = entity.update(app, |this, cx| {
                                this.open_dropdown = None;
                                this.settings.global_widget_density = mode;
                                this.auto_save(cx);
                            });
                        }),
                    }
                })
                .collect();
                density_rows.push(self.setting_row(
                    Some("WidgetDensityCompact"),
                    t,
                    Some("\u{E80A}"),
                    loc::t("General"),
                    None,
                    self.make_dropdown("widget-density", t, density_opts, cx),
                    SettingRowLayout::Inline,
                ));
            }

            let trigger_opts: Vec<DropdownOption> = [
                (
                    opentaskbar_core::settings::WidgetFlyoutTrigger::Click,
                    loc::t("WidgetFlyoutTriggerClick"),
                ),
                (
                    opentaskbar_core::settings::WidgetFlyoutTrigger::Hover,
                    loc::t("WidgetFlyoutTriggerHover"),
                ),
            ]
            .into_iter()
            .map(|(mode, label)| {
                let entity = cx.entity().downgrade();
                DropdownOption {
                    label: SharedString::from(label),
                    flag_path: None,
                    glyph: None,
                    selected: self.settings.widget_flyout_trigger == mode,
                    on_select: std::rc::Rc::new(move |_win, app| {
                        let _ = entity.update(app, |this, cx| {
                            this.open_dropdown = None;
                            this.settings.widget_flyout_trigger = mode;
                            this.auto_save(cx);
                        });
                    }),
                }
            })
            .collect();
            density_rows.push(self.setting_row(
                Some("WidgetFlyoutTrigger"),
                t,
                Some("\u{E8B0}"),
                loc::t("WidgetFlyoutTrigger"),
                Some(loc::t("SettingDescWidgetFlyoutTrigger").into()),
                self.make_dropdown("widget-flyout-trigger", t, trigger_opts, cx),
                SettingRowLayout::Inline,
            ));
            let shrink_priority = self.number_stepper(
                "shrink-priority",
                t,
                self.settings.shrink_priority_bias(),
                -10,
                10,
                |s| s.shrink_priority_bias(),
                |s, value| s.set_shrink_priority_bias(value),
                cx,
            );
            density_rows.push(self.setting_row(
                Some("ShrinkPriority"),
                t,
                Some("\u{E80A}"),
                loc::t("ShrinkPriority"),
                Some(loc::t("ShrinkPriorityDesc").into()),
                shrink_priority,
                SettingRowLayout::Inline,
            ));
            out.push(section_card(t, loc::t("WidgetDensity"), density_rows).into_any_element());
        }

        for &cat in widgets::WIDGET_CATEGORIES.iter() {
            if !matches!(self.widget_category, "All" | "Active") && self.widget_category != cat {
                continue;
            }
            let items: Vec<&'static widgets::WidgetDescriptor> = widgets::catalog_widgets()
                .filter(|w| w.category == cat)
                .filter(|w| {
                    self.widget_category != "Active" || self.settings.is_widget_enabled(w.id)
                })
                .collect();
            if items.is_empty() {
                continue;
            }
            out.push(
                div()
                    .w_full()
                    .pt(px(spacing::SM))
                    .text_size(px(fonts::scaled_size(12.0)))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgba(t.text_secondary))
                    .child(category_label(cat))
                    .into_any_element(),
            );

            let item_ids: Vec<&'static str> = items.iter().map(|w| w.id).collect();
            let planned = plan_widget_rows(&item_ids, self.widget_card_open_id(), columns);
            for grid_row in planned {
                match grid_row {
                    WidgetGridRow::Expanded(wid) => {
                        if let Some(&w) = items.iter().find(|w| w.id == wid) {
                            out.push(self.render_widget_card(w, t, is_dark, window, cx));
                        }
                    }
                    WidgetGridRow::Columns {
                        cards,
                        count,
                        columns: cols,
                    } => {
                        let mut row = div()
                            .w_full()
                            .flex_shrink_0()
                            .flex()
                            .gap(px(widget_card::COLUMN_GAP));
                        // Wrap every card (and any trailing empty slot) in an undecorated
                        // zero-padding `flex_1().min_w_0()` slot. Without this, Taffy floors
                        // a card's `flex_basis: 0%` at its padding + border (28 DIP) while
                        // an empty spacer starts at 0, leaving lone cards 28 DIP wider.
                        for &wid in cards.iter().take(count) {
                            if let Some(&w) = items.iter().find(|w| w.id == wid) {
                                row = row.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(self.render_widget_card(w, t, is_dark, window, cx)),
                                );
                            }
                        }
                        for _ in count..cols {
                            row = row.child(div().flex_1().min_w_0());
                        }
                        out.push(row.into_any_element());
                    }
                }
            }
        }

        if self.widget_category != "All" {
            if out.is_empty() {
                out.push(
                    div()
                        .text_color(rgba(t.text_secondary))
                        .child(loc::t("SettingsSearchEmpty"))
                        .into_any_element(),
                );
            }
            return out;
        }

        out
    }
}
