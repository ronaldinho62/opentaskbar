//! Developer widget polling and presentation shared by all dock monitors.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use super::{
    DockSettings, FlyoutBlock, FlyoutSpec, WidgetChipSpec, WidgetIcon, design, format, loc,
    telemetry::{self, DeveloperData as Data, DeveloperError as Error, DeveloperWidget as Widget},
    widget_name,
};

const POLL_INTERVAL: Duration = Duration::from_mins(5);
const MAX_CACHE_AGE: Duration = Duration::from_mins(30);
const GROUPS: [Widget; 5] = [
    Widget::Resend,
    Widget::Linear,
    Widget::Supabase,
    Widget::GitHubNotifications,
    Widget::LeetCode,
];

#[derive(Default)]
struct Feed {
    widgets: Vec<Widget>,
    account: String,
    credential_stamp: Option<SystemTime>,
    generation: u64,
    busy: bool,
    next_poll: Option<Instant>,
    cooldown: Option<Instant>,
    cached: HashMap<Widget, Reading>,
}

#[derive(Default)]
struct Reading {
    data: Option<(Instant, Arc<Data>)>,
    error: Option<Error>,
}

static FEEDS: LazyLock<Mutex<HashMap<Widget, Feed>>> = LazyLock::new(Mutex::default);

fn account(widget: Widget, settings: &DockSettings) -> &str {
    match widget {
        Widget::Supabase => settings.supabase_project_ref.trim(),
        Widget::LeetCode => settings.leetcode_username.trim(),
        _ => "",
    }
}

/// Called from the dock tick and after a settings reload. Only a reload or an account
/// change probes the credential file, so idle ticks need no disk access.
pub(crate) fn poll(settings: &DockSettings, reloaded: bool) {
    let Ok(mut feeds) = FEEDS.lock() else { return };
    let now = Instant::now();
    for group in GROUPS {
        let enabled = Widget::ALL
            .into_iter()
            .filter(|widget| widget.group() == group && settings.is_widget_enabled(widget.id()));
        let identity = account(group, settings);
        if enabled.clone().next().is_none() && !feeds.contains_key(&group) {
            continue;
        }
        let feed = feeds.entry(group).or_default();
        let membership_changed = !enabled.clone().eq(feed.widgets.iter().copied());
        let identity_changed = feed.account != identity;
        let credential_stamp = if reloaded || membership_changed || identity_changed {
            group
                .secret_key()
                .and_then(telemetry::secret_file_path)
                .and_then(|path| std::fs::metadata(path).ok())
                .and_then(|metadata| metadata.modified().ok())
        } else {
            feed.credential_stamp
        };
        let credentials_changed = credential_stamp != feed.credential_stamp;
        if membership_changed || identity_changed || credentials_changed {
            feed.widgets = enabled.collect();
            identity.clone_into(&mut feed.account);
            feed.credential_stamp = credential_stamp;
            feed.generation = feed.generation.wrapping_add(1);
            feed.next_poll = None;
            if identity_changed || credentials_changed {
                feed.cached.clear();
            } else {
                feed.cached
                    .retain(|widget, _| feed.widgets.contains(widget));
            }
        }
        if feed.widgets.is_empty()
            || feed.busy
            || feed.next_poll.is_some_and(|next| now < next)
            || feed.cooldown.is_some_and(|next| now < next)
        {
            continue;
        }
        if !group.valid_account(identity)
            || (group.secret_key().is_some() && credential_stamp.is_none())
        {
            for &widget in &feed.widgets {
                feed.cached.entry(widget).or_default().error = Some(Error::Unconfigured);
            }
            feed.next_poll = Some(now + POLL_INTERVAL);
            continue;
        }
        feed.busy = true;
        let generation = feed.generation;
        let widgets = feed.widgets.clone();
        let account = feed.account.clone();
        if std::thread::Builder::new()
            .name("developer-widgets".to_owned())
            .spawn(move || refresh(group, generation, &widgets, &account))
            .is_err()
        {
            feed.busy = false;
            feed.next_poll = Some(now + POLL_INTERVAL);
            for &widget in &feed.widgets {
                feed.cached.entry(widget).or_default().error = Some(Error::Unavailable);
            }
        }
    }
}

fn refresh(group: Widget, generation: u64, widgets: &[Widget], account: &str) {
    let active = || {
        FEEDS.lock().is_ok_and(|feeds| {
            feeds
                .get(&group)
                .is_some_and(|feed| feed.generation == generation)
        })
    };
    let results = telemetry::fetch_developer_group(widgets, account, &active);
    let Ok(mut feeds) = FEEDS.lock() else { return };
    let Some(feed) = feeds.get_mut(&group) else {
        return;
    };
    let now = Instant::now();
    feed.busy = false;
    for (_, result) in &results {
        if let Err(Error::RateLimited(delay)) = result {
            feed.cooldown = feed.cooldown.max(Some(now + *delay));
        }
    }
    if feed.generation != generation {
        return;
    }
    feed.next_poll = Some(now + POLL_INTERVAL);
    for (widget, result) in results {
        let reading = feed.cached.entry(widget).or_default();
        match result {
            Ok(data) => {
                reading.data = Some((now, Arc::new(data)));
                reading.error = None;
            }
            Err(error) => {
                if matches!(
                    error,
                    Error::Unconfigured | Error::Unauthorized | Error::Forbidden | Error::NotFound
                ) {
                    reading.data = None;
                }
                reading.error = Some(error);
            }
        }
    }
}

pub(crate) fn sample_value(id: &str) -> String {
    match Widget::from_id(id) {
        Some(Widget::Resend) => format::compact_count(124),
        Some(Widget::Linear) => format::compact_count(12),
        Some(Widget::Supabase) => format::compact_count(41_800),
        Some(Widget::GitHubNotifications) => format::compact_count(7),
        Some(Widget::GitHubOverview) => "7 / 3".to_owned(),
        Some(Widget::GitHubActivity | Widget::LeetCode) => {
            let count = if id == Widget::GitHubActivity.id() {
                6
            } else {
                412
            };
            format!("{count} · {}", loc::t_fmt("DeveloperDays", &["14"]))
        }
        None => String::new(),
    }
}

fn snapshot(widget: Widget, settings: &DockSettings) -> (Option<Arc<Data>>, Option<Error>) {
    if !settings.is_widget_enabled(widget.id()) || !widget.valid_account(account(widget, settings))
    {
        return (None, Some(Error::Unconfigured));
    }
    let Ok(feeds) = FEEDS.lock() else {
        return (None, Some(Error::Unavailable));
    };
    let Some(feed) = feeds.get(&widget.group()) else {
        return (None, None);
    };
    let reading = feed
        .cached
        .get(&widget)
        .filter(|_| feed.account == account(widget, settings));
    let data = reading
        .and_then(|r| r.data.as_ref())
        .filter(|(at, _)| at.elapsed() < MAX_CACHE_AGE)
        .map(|(_, data)| Arc::clone(data));
    let error = reading.and_then(|r| r.error).or_else(|| {
        feed.cooldown
            .filter(|until| *until > Instant::now())
            .map(|until| Error::RateLimited(until.saturating_duration_since(Instant::now())))
    });
    (data, error)
}

fn status(error: Option<Error>, cached: bool) -> String {
    let label = loc::t(match error {
        None => "AiUsageStatusLoading",
        Some(Error::Unconfigured) => "DeveloperConfigure",
        Some(Error::Unauthorized | Error::Forbidden) => "DeveloperAccessDenied",
        Some(Error::NotFound) => "DeveloperAccountNotFound",
        Some(Error::RateLimited(_)) => "DeveloperRateLimited",
        Some(Error::InvalidResponse | Error::Unavailable) => "SystemDataUnavailable",
    });
    if cached && error.is_some() {
        format!("{} · {label}", loc::t("DeveloperCached"))
    } else {
        label
    }
}

fn project_status(provider_status: &str) -> String {
    if provider_status == "ACTIVE_HEALTHY" {
        loc::t("DeveloperHealthy")
    } else {
        provider_status.to_owned()
    }
}

fn summary(data: &Data) -> String {
    let count = format::compact_count;
    let with_streak = |n, streak: u64| {
        format!(
            "{} · {}",
            count(n),
            loc::t_fmt("DeveloperDays", &[&streak.to_string()])
        )
    };
    match data {
        Data::Resend { sent, .. } => count(*sent),
        Data::Linear { assigned, .. } => count(*assigned),
        Data::Supabase {
            requests, status, ..
        } => requests.map_or_else(|| project_status(status), count),
        Data::GitHubNotifications { unread, .. } => count(*unread),
        Data::GitHubActivity { today, streak, .. } => with_streak(*today, *streak),
        Data::GitHubOverview { unread, pulls, .. } => {
            format!("{} / {}", count(*unread), count(*pulls))
        }
        Data::LeetCode { solved, streak, .. } => with_streak(*solved, *streak),
    }
}

fn subtitle(data: &Data) -> Option<String> {
    match data {
        Data::Linear { name, .. } | Data::Supabase { name, .. } => Some(name.clone()),
        Data::GitHubNotifications { login, .. }
        | Data::GitHubActivity { login, .. }
        | Data::GitHubOverview { login, .. } => Some(login.clone()),
        Data::LeetCode { username, .. } => Some(username.clone()),
        Data::Resend { .. } => None,
    }
}

fn metrics(data: &Data) -> Vec<(String, String)> {
    let metric = |key, value: u64| (loc::t(key), value.to_string());
    match data {
        Data::Resend {
            sent, delivered, ..
        } => {
            let rate = if *sent == 0 {
                "—".to_owned()
            } else {
                format::format_percent(
                    (delivered.saturating_mul(100) + sent / 2)
                        .checked_div(*sent)
                        .unwrap_or(0) as u32,
                )
            };
            vec![
                metric("DeveloperSentWeek", *sent),
                metric("DeveloperDelivered", *delivered),
                (loc::t("DeveloperDeliveryRate"), rate),
            ]
        }
        Data::Linear {
            assigned, started, ..
        } => vec![
            metric("DeveloperAssigned", *assigned),
            metric("DeveloperInProgress", *started),
        ],
        Data::Supabase {
            project_ref,
            status,
            requests,
            ..
        } => vec![
            (loc::t("DeveloperProjectRef"), project_ref.clone()),
            (loc::t("WidgetDetailStatus"), project_status(status)),
            (
                loc::t("DeveloperRequestsDay"),
                requests.map_or_else(|| "—".to_owned(), |n| n.to_string()),
            ),
        ],
        Data::GitHubNotifications { unread, .. } => vec![metric("DeveloperUnread", *unread)],
        Data::GitHubActivity {
            today,
            week,
            streak,
            ..
        } => vec![
            metric("Today", *today),
            metric("DeveloperWeek", *week),
            metric("DeveloperStreak", *streak),
        ],
        Data::GitHubOverview {
            unread,
            pulls,
            stars,
            ..
        } => vec![
            metric("DeveloperUnread", *unread),
            metric("DeveloperOpenPulls", *pulls),
            metric("DeveloperStars", *stars),
        ],
        Data::LeetCode {
            solved,
            easy,
            medium,
            hard,
            streak,
            active,
            ..
        } => vec![
            metric("DeveloperSolved", *solved),
            metric("DeveloperEasy", *easy),
            metric("DeveloperMedium", *medium),
            metric("DeveloperHard", *hard),
            metric("DeveloperStreak", *streak),
            metric("DeveloperActiveDays", *active),
        ],
    }
}

fn recent_rows(data: &Data) -> Vec<(String, String)> {
    match data {
        Data::Resend { statuses, .. } => statuses
            .iter()
            .take(7)
            .map(|(status, count)| (status.clone(), count.to_string()))
            .collect(),
        Data::Linear { issues, .. } => issues
            .iter()
            .map(|issue| {
                (
                    format!("{} · {}", issue.identifier, issue.title),
                    issue.state.name.clone(),
                )
            })
            .collect(),
        Data::GitHubNotifications { recent, .. } => recent
            .iter()
            .map(|notice| {
                (
                    notice.subject.title.clone(),
                    format!("{} · {}", notice.repository.full_name, notice.reason),
                )
            })
            .collect(),
        Data::GitHubActivity { recent, .. } => recent
            .iter()
            .map(|(day, count)| (day.clone(), count.to_string()))
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn chip(widget: Widget, settings: &DockSettings, is_dark: bool) -> WidgetChipSpec {
    let (data, error) = snapshot(widget, settings);
    let palette = design::active_palette(is_dark);
    let label = if let Some(Data::Linear { started, .. }) = data.as_deref()
        && opentaskbar_core::settings::resolve_widget_density(settings, widget.id())
            != opentaskbar_core::settings::WidgetDensityMode::Compact
    {
        format!(
            "{} · {}",
            loc::t("DeveloperInProgress"),
            format::compact_count(*started)
        )
    } else {
        widget_name(widget.id())
    };
    let value = data.as_deref().map_or_else(
        || {
            if error.is_none() {
                "…".to_owned()
            } else {
                "—".to_owned()
            }
        },
        summary,
    );
    let icon = design::brand_paths::brand_path_data(widget.id())
        .map_or(WidgetIcon::Glyph(0xe943), |path| {
            WidgetIcon::PathData(path.to_owned())
        });
    WidgetChipSpec::Custom {
        label,
        value,
        ratio: None,
        icon,
        color: palette.text_primary,
        details: Vec::new(),
    }
}

pub(super) fn tooltip(widget: Widget, settings: &DockSettings) -> String {
    let (data, error) = snapshot(widget, settings);
    let mut lines = vec![widget_name(widget.id())];
    if let Some(data) = data.as_deref() {
        lines.extend(
            metrics(data)
                .into_iter()
                .map(|(label, value)| format!("{label} · {value}")),
        );
    }
    if data.is_none() || error.is_some() {
        lines.push(status(error, data.is_some()));
    }
    lines.join("\n")
}

pub(crate) fn flyout(widget: Widget, settings: &DockSettings) -> FlyoutSpec {
    let (data, error) = snapshot(widget, settings);
    let mut blocks = Vec::new();
    if let Some(data) = data.as_deref() {
        blocks.push(FlyoutBlock::MetricTiles(metrics(data)));
        let recent = recent_rows(data);
        if !recent.is_empty() {
            blocks.push(FlyoutBlock::Separator);
            blocks.extend(
                recent
                    .into_iter()
                    .map(|(label, value)| FlyoutBlock::StatRow { label, value }),
            );
        }
    }
    if data.is_none() || error.is_some() {
        blocks.push(FlyoutBlock::Note(status(error, data.is_some())));
    }
    FlyoutSpec {
        atmosphere: None,
        title: widget_name(widget.id()),
        subtitle: data.as_deref().and_then(subtitle),
        width_dips: 360.0,
        blocks,
    }
}

pub(super) fn island(widget: Widget, settings: &DockSettings) -> super::IslandDetailSpec {
    let (data, error) = snapshot(widget, settings);
    let mut rows: Vec<_> = data
        .as_deref()
        .map_or_else(Vec::new, |data| match data {
            Data::LeetCode {
                solved,
                easy,
                medium,
                hard,
                streak,
                active,
                ..
            } => vec![
                (loc::t("DeveloperSolved"), solved.to_string()),
                (
                    format!(
                        "{} / {} / {}",
                        loc::t("DeveloperEasy"),
                        loc::t("DeveloperMedium"),
                        loc::t("DeveloperHard")
                    ),
                    format!("{easy} / {medium} / {hard}"),
                ),
                (loc::t("DeveloperStreak"), streak.to_string()),
                (loc::t("DeveloperActiveDays"), active.to_string()),
            ],
            _ => metrics(data),
        })
        .into_iter()
        .take(4)
        .map(|(label, value)| super::WidgetRuntime::island_detail_row(label, value, None))
        .collect();
    if rows.is_empty() {
        rows.push(super::WidgetRuntime::island_detail_row(
            loc::t("WidgetDetailStatus"),
            status(error, false),
            None,
        ));
    }
    super::IslandDetailSpec {
        widget_id: widget.id().to_owned(),
        title: widget_name(widget.id()),
        headline: data.as_deref().map_or_else(|| "—".to_owned(), summary),
        subtitle: if error.is_some() || data.is_none() {
            status(error, data.is_some())
        } else {
            data.as_deref().and_then(subtitle).unwrap_or_default()
        },
        rows,
        actions: Vec::new(),
        has_full_flyout: true,
    }
}
