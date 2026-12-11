//! Fork-only row and switch helpers kept from before upstream unified the
//! Settings row API (`SettingsView::setting_row` / `bool_switch`). The fork's own
//! settings (YT Studio, OBS, releases, media sources, prayer extras, ...) still
//! call these; each one forwards to the single upstream entry point.

use super::*;
use crate::ui::settings::model::BoolSwitchBinding;

/// Plain (non-searchable) row without a description.
pub(crate) fn setting_row(
    theme: &UiTheme,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    control: impl IntoElement,
) -> AnyElement {
    crate::ui::components::build_setting_row(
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
    crate::ui::components::build_setting_row(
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
