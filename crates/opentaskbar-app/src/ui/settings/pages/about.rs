use crate::ui::components::badge_primary;
use crate::ui::settings::*;

impl SettingsView {
    pub(crate) fn render_about(&self, t: &UiTheme) -> Vec<AnyElement> {
        let data_dir = settings::app_data_dir().to_string_lossy().into_owned();
        let log_file = paths::rust_log_path().to_string_lossy().into_owned();
        vec![
            section_card(
                t,
                loc::t("Application"),
                vec![
                    self.target_row(
                        "Version",
                        t,
                        Some("\u{E946}"),
                        loc::t("Version"),
                        badge_primary(t, update::DISPLAY_VERSION),
                    )
                    .into_any_element(),
                    setting_row_desc(
                        t,
                        Some("\u{E1D2}"),
                        loc::t("GitHubRepository"),
                        loc::t("SettingDescGitHubRepository"),
                        button(
                            "btn-github",
                            t,
                            loc::t("OpenRepository"),
                            ButtonVariant::Secondary,
                            |_, _, _| {
                                pins::launch("https://github.com/alztrk/opentaskbar".to_owned());
                            },
                        ),
                    )
                    .into_any_element(),
                    self.target_row(
                        "PrivacyPolicy",
                        t,
                        Some("\u{E72E}"),
                        loc::t("PrivacyPolicy"),
                        button(
                            "btn-privacy-policy",
                            t,
                            loc::t("Open"),
                            ButtonVariant::Secondary,
                            |_, _, _| {
                                pins::launch(
                                    "https://github.com/alztrk/opentaskbar/blob/master/PRIVACY.md"
                                        .to_owned(),
                                );
                            },
                        ),
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
            section_card(
                t,
                loc::t("Diagnostics"),
                vec![
                    self.target_row(
                        "DataFolder",
                        t,
                        Some("\u{E8B7}"),
                        loc::t("DataFolder"),
                        button(
                            "btn-open-data",
                            t,
                            loc::t("Open"),
                            ButtonVariant::Secondary,
                            move |_, _, _| pins::launch(data_dir.clone()),
                        ),
                    )
                    .into_any_element(),
                    self.target_row(
                        "OpenLogFile",
                        t,
                        Some("\u{E9F5}"),
                        loc::t("OpenLogFile"),
                        button(
                            "btn-open-log",
                            t,
                            loc::t("Open"),
                            ButtonVariant::Secondary,
                            move |_, _, _| pins::launch(log_file.clone()),
                        ),
                    )
                    .into_any_element(),
                    self.target_row(
                        "WindowsTaskbar",
                        t,
                        Some("\u{E777}"),
                        loc::t("WindowsTaskbar"),
                        button(
                            "btn-restore-tb",
                            t,
                            loc::t("RestoreWindowsTaskbar"),
                            ButtonVariant::Warning,
                            |_, _, _| opentaskbar_shell::taskbar::restore_from_journal(),
                        ),
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        ]
    }
}
