//! Fork-only row and switch helpers kept from before upstream unified the
//! Settings row API (`SettingsView::setting_row` / `bool_switch`). The fork's own
//! settings (YT Studio, OBS, releases, media sources, prayer extras, ...) still
//! call these; each one forwards to the single upstream entry point.

use super::*;
use crate::model::BoolSwitchBinding;

/// Plain (non-searchable) row without a description.
pub(crate) fn setting_row(
    theme: &UiTheme,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    control: impl IntoElement,
) -> AnyElement {
    crate::components::build_setting_row(
        theme,
        None,
        None,
        false,
        icon,
        title,
        None,
        control,
        SettingRowLayout::Inline,
    )
}

/// Plain (non-searchable) row with an inline description.
pub(crate) fn setting_row_desc(
    theme: &UiTheme,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
) -> AnyElement {
    crate::components::build_setting_row(
        theme,
        None,
        None,
        false,
        icon,
        title,
        Some(description.into()),
        control,
        SettingRowLayout::Inline,
    )
}

impl SettingsView {
    /// Searchable row; the description comes from the search catalog, if any.
    pub(crate) fn target_row(
        &self,
        id: &'static str,
        t: &UiTheme,
        icon: Option<&'static str>,
        title: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> AnyElement {
        self.setting_row(
            Some(id),
            t,
            icon,
            title,
            None,
            control,
            SettingRowLayout::Inline,
        )
    }

    /// Searchable row with an explicit description.
    pub(crate) fn target_row_desc(
        &self,
        id: &'static str,
        t: &UiTheme,
        icon: Option<&'static str>,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> AnyElement {
        self.setting_row(
            Some(id),
            t,
            icon,
            title,
            Some(description.into()),
            control,
            SettingRowLayout::Inline,
        )
    }

    /// Switch bound to a boolean `extra` key with an explicit default.
    pub(crate) fn extra_bool_switch(
        &self,
        id: &'static str,
        t: &UiTheme,
        key: impl Into<String>,
        default: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.bool_switch(
            id,
            t,
            BoolSwitchBinding::Extra {
                key: key.into(),
                default,
            },
            cx,
        )
    }
}

/// Desktop toggle with a 36x20 track and a larger interactive target.
pub(crate) fn ios_switch(
    id: impl Into<gpui::ElementId>,
    theme: &UiTheme,
    checked: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let track_bg = if checked {
        theme.switch_on
    } else {
        theme.switch_off
    };
    let thumb_left = if checked { px(18.0) } else { px(2.0) };
    let thumb_bg = crate::components::switch_thumb_color(theme, checked);
    let track_border = if checked {
        track_bg
    } else {
        theme.text_secondary
    };

    apply_focus_ring(
        div()
            .id(id)
            .w(px(40.0))
            .h(px(28.0))
            .rounded(px(14.0))
            .border_2()
            .border_color(rgba(0x0000_0000))
            .tab_index(0)
            .hover(|style| style.opacity(0.92))
            .active(|style| style.opacity(0.82))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(on_click),
        theme,
        FocusPolicy::FocusVisible,
    )
    .child(
        div()
            .w(px(36.0))
            .h(px(20.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(rgba(track_border))
            .bg(rgba(track_bg))
            .flex()
            .items_center()
            .child(
                div()
                    .w(px(16.0))
                    .h(px(16.0))
                    .rounded(px(8.0))
                    .bg(rgba(thumb_bg))
                    .ml(thumb_left - px(1.0)),
            ),
    )
}
