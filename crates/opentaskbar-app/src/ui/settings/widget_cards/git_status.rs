use crate::ui::settings::*;

impl SettingsView {
    pub(crate) fn render_git_status_drawer(
        &self,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let repository_path = self.settings.git_status_repo_path();
        let repository_description = if repository_path.is_empty() {
            loc::t("GitStatusRepositoryDescription")
        } else {
            loc::t_fmt("GitStatusRepositorySelected", &[&repository_path])
        };
        let repository_button = button(
            "gitstatus-repository-picker",
            t,
            loc::t("GitStatusPickRepository"),
            ButtonVariant::Secondary,
            cx.listener(|_, _, _, cx| {
                let title = loc::t("GitStatusChooseRepository");
                run_modal_then(
                    cx,
                    move || prompt::open_folder(&title),
                    |this, selected, cx| {
                        let Some(path) = selected else {
                            return;
                        };
                        let Some(path) = path.to_str() else {
                            return;
                        };
                        this.settings.set_git_status_repo_path(path.to_owned());
                        this.auto_save(cx);
                    },
                );
            }),
        );

        let refresh_seconds = self.settings.git_status_refresh_seconds();
        let refresh_options = [15_u32, 30, 60, 300]
            .into_iter()
            .map(|seconds| {
                (
                    loc::t_fmt("GitStatusRefreshSecondsOption", &[&seconds.to_string()]),
                    seconds,
                )
            })
            .collect();

        vec![
            setting_row_desc(
                t,
                Some("\u{E8B7}"),
                loc::t("GitStatusRepository"),
                repository_description,
                repository_button,
            )
            .into_any_element(),
            setting_row_desc(
                t,
                Some("\u{E895}"),
                loc::t("GitStatusRefresh"),
                loc::t("GitStatusRefreshDescription"),
                self.enum_dropdown(
                    "gitstatus-refresh",
                    t,
                    refresh_options,
                    refresh_seconds,
                    |this, seconds, cx| {
                        this.settings.set_git_status_refresh_seconds(seconds);
                        this.auto_save(cx);
                    },
                    cx,
                ),
            )
            .into_any_element(),
            self.target_row_desc(
                "GitStatusShowBranch",
                t,
                Some("\u{E8A5}"),
                loc::t("GitStatusShowBranch"),
                loc::t("GitStatusShowBranchDescription"),
                ios_switch(
                    "gitstatus-show-branch",
                    t,
                    self.settings.git_status_show_branch(),
                    cx.listener(|this, _, _, cx| {
                        let show = !this.settings.git_status_show_branch();
                        this.settings.set_git_status_show_branch(show);
                        this.auto_save(cx);
                    }),
                ),
            ),
            self.target_row_desc(
                "GitStatusShowChanges",
                t,
                Some("\u{E8A5}"),
                loc::t("GitStatusShowChanges"),
                loc::t("GitStatusShowChangesDescription"),
                ios_switch(
                    "gitstatus-show-changes",
                    t,
                    self.settings.git_status_show_changes(),
                    cx.listener(|this, _, _, cx| {
                        let show = !this.settings.git_status_show_changes();
                        this.settings.set_git_status_show_changes(show);
                        this.auto_save(cx);
                    }),
                ),
            ),
        ]
    }
}
