use crate::*;

impl SettingsView {
    /// Release Tracker settings: the followed repositories and their update scripts.
    pub(crate) fn render_releases_drawer(
        &self,
        t: &UiTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let key = widgets::telemetry::RELEASE_REPOS_SETTING;
        let current = widgets::releases_widget::release_repos(&self.settings);
        let placeholder = if current.is_empty() {
            loc::t("ReleasesReposPlaceholder").to_owned()
        } else {
            current
                .iter()
                .map(widgets::telemetry::RepoRef::setting_text)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let can_save = !self
            .text_field_ref(ActiveTextField::WidgetInput(key))
            .0
            .trim()
            .is_empty();
        let can_clear = !current.is_empty();
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .child(self.render_widget_text_field(key, placeholder, false, t, window, cx))
            .child(button_with_state(
                SharedString::from("releases-save"),
                t,
                loc::t("ReleasesSave"),
                ButtonVariant::Primary,
                can_save,
                cx.listener(move |this, _, _, cx| {
                    let raw = this
                        .text_field_ref(ActiveTextField::WidgetInput(key))
                        .0
                        .to_owned();
                    // Saving adds to the list, so repositories can be pasted one
                    // at a time.
                    let mut repos = widgets::releases_widget::release_repos(&this.settings);
                    for repo in
                        widgets::telemetry::repo_refs_from_value(Some(&serde_json::json!(raw)))
                    {
                        if !repos.iter().any(|known| known.key() == repo.key()) {
                            repos.push(repo);
                        }
                    }
                    repos.truncate(widgets::telemetry::RELEASES_MAX_REPOS);
                    let texts: Vec<String> = repos
                        .iter()
                        .map(widgets::telemetry::RepoRef::setting_text)
                        .collect();
                    widgets::set_setting(&mut this.settings, key, serde_json::json!(texts));
                    this.widget_input_buffers.remove(key);
                    this.widget_input_selections.remove(key);
                    this.auto_save(cx);
                }),
            ))
            .child(button_with_state(
                SharedString::from("releases-clear"),
                t,
                loc::t("ReleasesClear"),
                ButtonVariant::Secondary,
                can_clear,
                cx.listener(move |this, _, _, cx| {
                    widgets::set_setting(&mut this.settings, key, serde_json::json!([]));
                    this.widget_input_buffers.remove(key);
                    this.widget_input_selections.remove(key);
                    this.auto_save(cx);
                }),
            ));
        let mut rows = vec![self.setting_row(
            Some("ReleaseRepos"),
            t,
            Some("\u{E8EC}"),
            loc::t("ReleasesReposLabel"),
            Some(loc::t("SettingDescReleaseRepos").into()),
            controls,
            SettingRowLayout::Inline,
        )];
        for (index, repo) in current.iter().enumerate() {
            let remove_key = repo.key();
            let script = widgets::releases_widget::release_update_script(&self.settings, repo);
            let title = match &script {
                Some(path) => format!(
                    "{} · {}",
                    repo.setting_text(),
                    std::path::Path::new(path)
                        .file_name()
                        .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned())
                ),
                None => repo.setting_text(),
            };
            let pick_key = repo.key();
            let mut controls = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(button_with_state(
                    SharedString::from(format!("releases-script-{index}")),
                    t,
                    loc::t("ReleasesUpdateScript"),
                    ButtonVariant::Secondary,
                    true,
                    cx.listener(move |_, _, _, cx| {
                        let key = pick_key.clone();
                        let title = loc::t("ReleasesUpdateScriptPick");
                        let filter = loc::t("ReleasesUpdateScriptFilter");
                        run_modal_then(
                            cx,
                            move || {
                                opentaskbar_ui::prompt::open_file(
                                    title,
                                    filter,
                                    "*.ps1;*.cmd;*.bat;*.exe",
                                )
                            },
                            move |this, picked, cx| {
                                let Some(path) = picked else {
                                    return;
                                };
                                set_release_update_script(
                                    this,
                                    &key,
                                    Some(path.to_string_lossy().into_owned()),
                                );
                                this.auto_save(cx);
                            },
                        );
                    }),
                ));
            if script.is_some() {
                let clear_key = repo.key();
                controls = controls.child(button_with_state(
                    SharedString::from(format!("releases-script-clear-{index}")),
                    t,
                    loc::t("ReleasesUpdateScriptClear"),
                    ButtonVariant::Secondary,
                    true,
                    cx.listener(move |this, _, _, cx| {
                        set_release_update_script(this, &clear_key, None);
                        this.auto_save(cx);
                    }),
                ));
            }
            controls = controls.child(button_with_state(
                SharedString::from(format!("releases-remove-{index}")),
                t,
                loc::t("ReleasesRemove"),
                ButtonVariant::Secondary,
                true,
                cx.listener(move |this, _, _, cx| {
                    let texts: Vec<String> =
                        widgets::releases_widget::release_repos(&this.settings)
                            .iter()
                            .filter(|r| r.key() != remove_key)
                            .map(widgets::telemetry::RepoRef::setting_text)
                            .collect();
                    widgets::set_setting(&mut this.settings, key, serde_json::json!(texts));
                    set_release_update_script(this, &remove_key, None);
                    this.auto_save(cx);
                }),
            ));
            rows.push(self.setting_row(
                None,
                t,
                Some("\u{E8EC}"),
                title,
                None,
                controls,
                SettingRowLayout::Inline,
            ));
        }
        rows
    }
}

/// Sets (or with `None` removes) the update script of the repository `key`.
fn set_release_update_script(view: &mut SettingsView, key: &str, path: Option<String>) {
    let setting = widgets::releases_widget::RELEASE_UPDATE_SCRIPTS_SETTING;
    let mut map = widgets::setting_value(&view.settings, setting)
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    match path {
        Some(path) => {
            map.insert(key.to_owned(), serde_json::Value::String(path));
        }
        None => {
            map.remove(key);
        }
    }
    widgets::set_setting(&mut view.settings, setting, serde_json::Value::Object(map));
}
