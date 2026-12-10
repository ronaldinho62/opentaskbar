//! Release tracker widget: dock chip and flyout listing the latest release of each
//! followed repository (GitHub or Gitea / Forgejo), newest first.

use opentaskbar_core::i18n as loc;
use opentaskbar_core::settings::DockSettings;

use crate::design::Rgb;
use crate::ui::flyout::{FlyoutBlock, FlyoutButton, FlyoutSpec};
use crate::widgets::WidgetIcon;
use crate::widgets::telemetry::{
    RELEASE_REPOS_SETTING, ReleasesCache, RepoRef, format_unix_date_utc, release_age_parts,
    releases_cache, releases_unseen_keys, repo_refs_from_value, unix_now_ms,
};

/// Tag glyph of the chip and the rows.
pub const RELEASES_GLYPH: u16 = 0xE8EC;
const NEW_GREEN: Rgb = (0x22, 0xc5, 0x5e);
const PRE_AMBER: Rgb = (0xf5, 0x9e, 0x0b);
const IDLE_GREY: Rgb = (0x94, 0xa3, 0xb8);
const ERROR_RED: Rgb = (0xef, 0x44, 0x44);

/// Flyout ids: refresh, settings, and repository rows from `ROW_BASE`.
pub const RELEASES_REFRESH_ID: u32 = 1;
pub const RELEASES_SETTINGS_ID: u32 = 2;
pub const RELEASES_ROW_BASE: u32 = 100;

/// The followed repositories.
pub fn release_repos(settings: &DockSettings) -> Vec<RepoRef> {
    repo_refs_from_value(crate::widgets::setting_value(settings, RELEASE_REPOS_SETTING).as_ref())
}

/// Wakes the docks after every refresh, so the chip shows new releases at once.
pub fn ensure_dock_listener() {
    static LISTENER: std::sync::OnceLock<std::sync::Arc<dyn Fn() + Send + Sync>> =
        std::sync::OnceLock::new();
    let listener =
        LISTENER.get_or_init(|| std::sync::Arc::new(crate::dock::notify_widget_data_ready));
    crate::widgets::telemetry::subscribe_releases_updates(listener);
}

fn cache() -> ReleasesCache {
    releases_cache()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

fn now_secs() -> i64 {
    unix_now_ms() / 1000
}

/// "3 days ago" for a release published at `published`.
pub fn release_age_text(published: i64) -> String {
    if published <= 0 {
        return String::new();
    }
    let (key, n) = release_age_parts(published, now_secs());
    if n == 0 {
        loc::t(key)
    } else {
        loc::t_fmt(key, &[&n.to_string()])
    }
}

/// Dock chip: how many repositories have a release the user has not seen, or the
/// newest release.
pub fn releases_chip_spec(settings: &DockSettings, accent: Rgb) -> crate::widgets::WidgetChipSpec {
    let repos = release_repos(settings);
    let cache = cache();
    let unseen = releases_unseen_keys().len();
    let newest = cache.sorted().into_iter().find(|r| r.latest.is_some());
    let (top, bottom, color) = if repos.is_empty() {
        (
            loc::t("ReleasesChipTitle"),
            loc::t("ReleasesAddRepos"),
            IDLE_GREY,
        )
    } else if unseen > 0 {
        (
            loc::t_fmt("ReleasesNewCount", &[&unseen.to_string()]),
            newest.map_or_else(String::new, |r| r.repo.name.clone()),
            NEW_GREEN,
        )
    } else if let Some(newest) = newest {
        let latest = newest
            .latest
            .as_ref()
            .map_or_else(String::new, |l| l.tag.clone());
        (latest, newest.repo.name.clone(), accent)
    } else {
        (
            loc::t("ReleasesChipTitle"),
            loc::t_fmt("ReleasesRepoCount", &[&repos.len().to_string()]),
            accent,
        )
    };
    crate::widgets::WidgetChipSpec::Simple {
        icon: WidgetIcon::Glyph(RELEASES_GLYPH),
        icon_color: color,
        top,
        bottom,
    }
}

/// Tooltip of the chip.
pub fn releases_tooltip(settings: &DockSettings) -> String {
    let repos = release_repos(settings);
    if repos.is_empty() {
        return format!(
            "{} · {}",
            loc::t("WidgetReleases"),
            loc::t("ReleasesAddRepos")
        );
    }
    let unseen = releases_unseen_keys().len();
    let mut parts = vec![
        loc::t("WidgetReleases"),
        loc::t_fmt("ReleasesRepoCount", &[&repos.len().to_string()]),
    ];
    if unseen > 0 {
        parts.push(loc::t_fmt("ReleasesNewCount", &[&unseen.to_string()]));
    }
    parts.join(" · ")
}

/// The flyout: every followed repository with its latest release, newest first.
/// `new_keys` are the repositories flagged as new when the flyout opened. Returns
/// the spec and the URL each row opens.
pub fn releases_flyout(settings: &DockSettings, new_keys: &[String]) -> (FlyoutSpec, Vec<String>) {
    let repos = release_repos(settings);
    let cache = cache();
    let mut urls = Vec::new();
    let subtitle = if repos.is_empty() {
        loc::t("ReleasesAddRepos")
    } else if cache.loading && cache.last_fetch.is_none() {
        loc::t("ReleasesChecking")
    } else if let Some(at) = cache.last_fetch {
        let secs = i64::try_from(at.elapsed().as_secs()).unwrap_or(i64::MAX);
        loc::t_fmt(
            "ReleasesCheckedAgo",
            &[&release_age_text(now_secs() - secs)],
        )
    } else {
        loc::t("ReleasesChecking")
    };
    let mut blocks = vec![FlyoutBlock::HeroHeader {
        glyph: RELEASES_GLYPH,
        glyph_color: if new_keys.is_empty() {
            IDLE_GREY
        } else {
            NEW_GREEN
        },
        title: loc::t("WidgetReleases"),
        subtitle: Some(subtitle),
        right_value: (!repos.is_empty()).then(|| {
            if new_keys.is_empty() {
                repos.len().to_string()
            } else {
                loc::t_fmt("ReleasesNewCount", &[&new_keys.len().to_string()])
            }
        }),
    }];
    if repos.is_empty() {
        blocks.push(FlyoutBlock::Note(loc::t("ReleasesUnconfigured")));
    } else {
        for entry in cache.sorted() {
            let id = RELEASES_ROW_BASE + urls.len() as u32;
            let is_new = new_keys.contains(&entry.repo.key());
            let mut parts: Vec<String> = Vec::new();
            let (glyph_color, badge) = if let Some(latest) = &entry.latest {
                let age = release_age_text(latest.published);
                if !age.is_empty() {
                    parts.push(age);
                    parts.push(format_unix_date_utc(latest.published));
                }
                if !latest.name.is_empty() && latest.name != latest.tag {
                    parts.push(latest.name.clone());
                }
                if latest.prerelease {
                    parts.push(loc::t("ReleasesPrerelease"));
                }
                urls.push(if latest.url.is_empty() {
                    entry.repo.releases_url()
                } else {
                    latest.url.clone()
                });
                (
                    if is_new {
                        NEW_GREEN
                    } else if latest.prerelease {
                        PRE_AMBER
                    } else {
                        IDLE_GREY
                    },
                    Some(if is_new {
                        format!("{} · {}", loc::t("ReleasesNewBadge"), latest.tag)
                    } else {
                        latest.tag.clone()
                    }),
                )
            } else {
                urls.push(entry.repo.releases_url());
                parts.push(if let Some(error) = entry.error {
                    loc::t(error.status_key())
                } else if entry.no_releases {
                    loc::t("ReleasesNone")
                } else {
                    loc::t("ReleasesChecking")
                });
                (
                    if entry.error.is_some() {
                        ERROR_RED
                    } else {
                        IDLE_GREY
                    },
                    None,
                )
            };
            if entry.latest.is_some()
                && let Some(error) = entry.error
            {
                parts.push(loc::t(error.status_key()));
            }
            if !entry.repo.is_github() {
                parts.push(entry.repo.host.clone());
            }
            blocks.push(FlyoutBlock::GlyphActionRow {
                id,
                glyph: RELEASES_GLYPH,
                glyph_color,
                title: entry.repo.display(),
                subtitle: (!parts.is_empty()).then(|| parts.join(" · ")),
                badge,
            });
        }
    }
    blocks.push(FlyoutBlock::ButtonBar(vec![
        FlyoutButton::new(RELEASES_REFRESH_ID, loc::t("ReleasesRefresh"), true).with_glyph(0xE72C),
        FlyoutButton::new(RELEASES_SETTINGS_ID, loc::t("ReleasesManage"), false).with_glyph(0xE713),
    ]));
    (
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("WidgetReleases"),
            subtitle: None,
            width_dips: 380.0,
            blocks,
        },
        urls,
    )
}
