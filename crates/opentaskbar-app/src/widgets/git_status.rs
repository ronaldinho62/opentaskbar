use crate::ui::flyout::FlyoutButton;
use crate::widgets::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GitStatusDisplay {
    pub repository_name: Option<String>,
    pub branch: Option<String>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub changed_files: Option<usize>,
    pub last_commit_sha: Option<String>,
    pub last_commit_subject: Option<String>,
    pub state_key: &'static str,
    pub stale: bool,
}

pub(crate) fn git_status_display_from_shared(
    cache: &std::sync::Arc<std::sync::Mutex<telemetry::GitStatusCache>>,
) -> GitStatusDisplay {
    let guard = match cache.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let snapshot = guard.snapshot.as_ref();
    GitStatusDisplay {
        repository_name: snapshot.map(|value| value.repository_name.clone()),
        branch: snapshot.and_then(|value| value.branch.clone()),
        ahead: snapshot.and_then(|value| value.ahead),
        behind: snapshot.and_then(|value| value.behind),
        changed_files: snapshot.map(|value| value.changed_files),
        last_commit_sha: snapshot
            .and_then(|value| value.last_commit.as_ref())
            .map(|value| value.short_sha.clone()),
        last_commit_subject: snapshot
            .and_then(|value| value.last_commit.as_ref())
            .map(|value| value.subject.clone()),
        state_key: git_status_state_key(guard.state),
        stale: guard.state == telemetry::GitStatusState::Stale,
    }
}

pub(crate) fn git_status_state_key(state: telemetry::GitStatusState) -> &'static str {
    match state {
        telemetry::GitStatusState::Idle | telemetry::GitStatusState::Loading => "GitStatusLoading",
        telemetry::GitStatusState::Unconfigured => "GitStatusChooseRepository",
        telemetry::GitStatusState::Available => "GitStatusAvailable",
        telemetry::GitStatusState::Stale => "GitStatusStale",
        telemetry::GitStatusState::NotRepository => "GitStatusNotRepository",
        telemetry::GitStatusState::GitUnavailable => "GitStatusGitUnavailable",
        telemetry::GitStatusState::Failed => "GitStatusFailed",
    }
}

pub(crate) fn git_status_chip_text(
    display: &GitStatusDisplay,
    settings: &DockSettings,
) -> (String, String) {
    let primary = if settings.git_status_show_branch() {
        display
            .branch
            .clone()
            .or_else(|| display.repository_name.clone())
    } else {
        display.repository_name.clone()
    }
    .unwrap_or_else(|| loc::t("WidgetGitStatus"));

    let Some(changed_files) = display.changed_files else {
        return (primary, loc::t(display.state_key));
    };
    let mut details = Vec::new();
    if let (Some(ahead), Some(behind)) = (display.ahead, display.behind) {
        let sync = match (ahead, behind) {
            (0, 0) => None,
            (ahead, 0) => Some(format!("↑{ahead}")),
            (0, behind) => Some(format!("↓{behind}")),
            (ahead, behind) => Some(format!("↑{ahead} · ↓{behind}")),
        };
        details.extend(sync);
    }
    if settings.git_status_show_changes() {
        details.push(if changed_files == 0 {
            loc::t("GitStatusClean")
        } else {
            loc::t_fmt("GitStatusChangedFiles", &[&changed_files.to_string()])
        });
    }
    if display.stale {
        details.push(loc::t(display.state_key));
    }
    let secondary = if details.is_empty() {
        loc::t(display.state_key)
    } else {
        details.join(" · ")
    };
    (primary, secondary)
}

impl WidgetRuntime {
    pub(crate) fn git_status_spec(
        &self,
        display: &GitStatusDisplay,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let mut blocks = vec![FlyoutBlock::HeroHeader {
            glyph: 0xe756,
            glyph_color: design::palette(is_dark).widget_accent,
            title: loc::t("WidgetGitStatus"),
            subtitle: Some(
                display
                    .repository_name
                    .clone()
                    .unwrap_or_else(|| loc::t(display.state_key)),
            ),
            right_value: display.branch.clone(),
        }];
        if let Some(branch) = &display.branch {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("GitStatusBranch"),
                value: branch.clone(),
            });
        }
        if let (Some(ahead), Some(behind)) = (display.ahead, display.behind) {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("GitStatusSync"),
                value: format!("↑{ahead} · ↓{behind}"),
            });
        }
        if let Some(changed_files) = display.changed_files {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("GitStatusChanges"),
                value: if changed_files == 0 {
                    loc::t("GitStatusClean")
                } else {
                    loc::t_fmt("GitStatusChangedFiles", &[&changed_files.to_string()])
                },
            });
        }
        if let Some(commit_sha) = &display.last_commit_sha {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("GitStatusLastCommit"),
                value: commit_sha.clone(),
            });
        }
        if let Some(subject) = &display.last_commit_subject {
            blocks.push(FlyoutBlock::Note(subject.clone()));
        }
        if display.changed_files.is_none() || display.stale {
            blocks.push(FlyoutBlock::Note(loc::t(display.state_key)));
        }
        let mut actions = Vec::new();
        if !settings.git_status_repo_path().is_empty() {
            actions.push(
                FlyoutButton::new(1, loc::t("GitStatusOpenRepository"), false).with_glyph(0xE8A7),
            );
        }
        actions.push(FlyoutButton::new(2, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C));
        blocks.push(FlyoutBlock::ButtonBar(actions));
        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 440.0,
            blocks,
        }
    }
}
