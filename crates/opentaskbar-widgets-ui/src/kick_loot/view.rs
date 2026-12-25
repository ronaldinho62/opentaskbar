//! Dock chip, tooltip and flyout of the Kick & Twitch Drops widget (the
//! Twitch section comes from `twitch_drops`).

use opentaskbar_core::i18n as loc;
use opentaskbar_core::settings::DockSettings;

use super::{ChallengeStatus, LootState, Phase, Service, channels, paused, state};
use crate::WidgetIcon;
use opentaskbar_design::Rgb;
use opentaskbar_ui::flyout::{BarTone, FlyoutBlock, FlyoutButton, FlyoutSpec};

/// Icon of the widget (game controller); the flyout sections show the brand marks.
pub const KICK_LOOT_GLYPH: char = '\u{E7FC}';
const KICK_GREEN: Rgb = (0x53, 0xfc, 0x18);
const READY_AMBER: Rgb = (0xf5, 0x9e, 0x0b);
const DONE_GREEN: Rgb = (0x22, 0xc5, 0x5e);
const IDLE_GREY: Rgb = (0x94, 0xa3, 0xb8);
const ERROR_RED: Rgb = (0xef, 0x44, 0x44);

/// Flyout tab buttons: the Kick page and the Twitch page.
pub const KICK_LOOT_TAB_KICK_ID: u32 = 20_001;
pub const KICK_LOOT_TAB_TWITCH_ID: u32 = 20_002;

/// The flyout page shown: `true` for Twitch. Kept for the whole run.
static TWITCH_TAB: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Shows the Twitch page (`true`) or the Kick page of the flyout.
pub fn show_twitch_tab(twitch: bool) {
    TWITCH_TAB.store(twitch, std::sync::atomic::Ordering::Relaxed);
}

/// Flyout button ids.
pub const KICK_LOOT_REFRESH_ID: u32 = 1;
pub const KICK_LOOT_LOGIN_ID: u32 = 2;
pub const KICK_LOOT_SETTINGS_ID: u32 = 3;
/// Pause / resume buttons of the Kick page and of the Twitch page.
pub const KICK_LOOT_PAUSE_ID: u32 = 4;
pub const KICK_LOOT_TWITCH_PAUSE_ID: u32 = 5;
const PAUSE_GLYPH: u16 = 0xE769;
const RESUME_GLYPH: u16 = 0xE768;

/// The pause / resume button of `service`'s flyout page.
#[must_use]
pub fn pause_button(service: Service) -> FlyoutButton {
    let id = match service {
        Service::Kick => KICK_LOOT_PAUSE_ID,
        Service::Twitch => KICK_LOOT_TWITCH_PAUSE_ID,
    };
    if paused(service) {
        FlyoutButton::new(id, loc::t("KickLootResume").to_owned(), false).with_glyph(RESUME_GLYPH)
    } else {
        FlyoutButton::new(id, loc::t("KickLootPause").to_owned(), false).with_glyph(PAUSE_GLYPH)
    }
}

/// Colour of the widget while paused.
pub const PAUSED_RED: Rgb = ERROR_RED;

/// What the player is doing, in one short line.
fn phase_text(state: &LootState) -> String {
    if paused(Service::Kick) {
        return loc::t("KickLootPaused").to_owned();
    }
    if state.login_open {
        return loc::t("KickLootLoginOpen").to_owned();
    }
    match state.phase {
        Phase::Off => loc::t("KickLootAddChannels").to_owned(),
        Phase::Starting => loc::t("KickLootStarting").to_owned(),
        Phase::NeedLogin => loc::t("KickLootSignIn").to_owned(),
        Phase::Searching => loc::t("KickLootSearching").to_owned(),
        Phase::Watching => state.channel.as_ref().map_or_else(
            || loc::t("KickLootSearching").to_owned(),
            |channel| {
                if state.playing == Some(false) {
                    loc::t_fmt("KickLootStalled", &[channel])
                } else {
                    loc::t_fmt("KickLootWatching", &[channel])
                }
            },
        ),
        Phase::AllOffline => loc::t("KickLootAllOffline").to_owned(),
        Phase::Failed => loc::t("KickLootFailed").to_owned(),
    }
}

/// The case summary: a case to open, the closest one, or all done.
fn cases_text(state: &LootState) -> String {
    if state.fetched_at.is_none() {
        return loc::t("KickLootChecking").to_owned();
    }
    if state
        .challenges
        .iter()
        .any(|c| c.status == ChallengeStatus::Claimable)
    {
        return loc::t("KickLootCaseReady").to_owned();
    }
    let next = state
        .challenges
        .iter()
        .filter(|c| c.status == ChallengeStatus::InProgress && c.threshold > 0)
        .min_by_key(|c| state.estimated_remaining(c));
    match next {
        Some(case) => format!(
            "{} · {}",
            case.name,
            loc::t_fmt(
                "KickLootMinutesLeft",
                &[&state.estimated_remaining(case).to_string()]
            )
        ),
        None if state.challenges.is_empty() => loc::t("KickLootNoCases").to_owned(),
        None => loc::t("KickLootAllClaimed").to_owned(),
    }
}

fn phase_color(state: &LootState) -> Rgb {
    if paused(Service::Kick) {
        return PAUSED_RED;
    }
    match state.phase {
        Phase::Watching => KICK_GREEN,
        Phase::NeedLogin => READY_AMBER,
        Phase::Failed => ERROR_RED,
        _ => IDLE_GREY,
    }
}

/// Dock chip: what plays (or why nothing does) over its progress. A Kick
/// stream that plays wins over Twitch, a Twitch stream that plays over an idle
/// Kick player; with neither, Kick's state when it has channels, else Twitch's.
/// A paused service steps aside, and any pause turns the icon red.
pub fn kick_loot_chip_spec(settings: &DockSettings) -> crate::WidgetChipSpec {
    let state = state();
    let kick_paused = paused(Service::Kick);
    let twitch_paused = paused(Service::Twitch);
    let kick_on = !kick_paused && !channels(settings).is_empty();
    let kick = || (phase_text(&state), cases_text(&state), phase_color(&state));
    let twitch = crate::twitch_drops::chip_lines().filter(|_| !twitch_paused);
    let (top, bottom, icon_color) = match twitch {
        _ if kick_on && state.phase == Phase::Watching => kick(),
        Some(lines) if crate::twitch_drops::watching() || !kick_on => lines,
        _ if kick_on => kick(),
        _ if kick_paused || twitch_paused => (
            loc::t("KickLootPaused").to_owned(),
            loc::t("KickLootPausedHint").to_owned(),
            PAUSED_RED,
        ),
        _ => (
            loc::t("WidgetKickLoot").to_owned(),
            loc::t("KickLootPickSomething").to_owned(),
            IDLE_GREY,
        ),
    };
    let icon_color = if kick_paused || twitch_paused {
        PAUSED_RED
    } else {
        icon_color
    };
    crate::WidgetChipSpec::Simple {
        icon: WidgetIcon::Glyph(KICK_LOOT_GLYPH as u16),
        icon_color,
        top,
        bottom,
    }
}

/// Tooltip of the chip: one line for Kick, one for Twitch.
pub fn kick_loot_tooltip(settings: &DockSettings) -> String {
    let state = state();
    let kick = if channels(settings).is_empty() {
        format!(
            "{} · {}",
            loc::t("KickLootTitle").to_owned(),
            loc::t("KickLootAddChannels").to_owned()
        )
    } else {
        format!(
            "{} · {} · {}",
            loc::t("KickLootTitle").to_owned(),
            phase_text(&state),
            cases_text(&state)
        )
    };
    format!("{kick}\n{}", crate::twitch_drops::tooltip_line())
}

/// Brand colours of the page tabs.
const KICK_TAB_TONE: Rgb = (0x53, 0xfc, 0x18);
const TWITCH_TAB_TONE: Rgb = (0x91, 0x46, 0xff);

/// The flyout: Kick and Twitch tabs over the page of the one chosen. Both
/// keep running whichever page shows.
pub fn kick_loot_flyout(settings: &DockSettings) -> FlyoutSpec {
    let twitch = TWITCH_TAB.load(std::sync::atomic::Ordering::Relaxed);
    let mut blocks = vec![FlyoutBlock::ButtonBar(vec![
        FlyoutButton {
            glyph: Some(opentaskbar_ui::flyout::HERO_BRAND_KICK),
            tone: Some(KICK_TAB_TONE),
            ..FlyoutButton::new(KICK_LOOT_TAB_KICK_ID, loc::t("WidgetKick"), !twitch)
        },
        FlyoutButton {
            glyph: Some(opentaskbar_ui::flyout::HERO_BRAND_TWITCH),
            tone: Some(TWITCH_TAB_TONE),
            ..FlyoutButton::new(KICK_LOOT_TAB_TWITCH_ID, loc::t("WidgetTwitch"), twitch)
        },
    ])];
    if twitch {
        blocks.extend(crate::twitch_drops::twitch_drops_blocks());
    } else {
        blocks.extend(kick_blocks(settings));
    }
    FlyoutSpec {
        atmosphere: None,
        title: loc::t("WidgetKickLoot").into(),
        subtitle: None,
        width_dips: 400.0,
        blocks,
    }
}

/// The Kick page: player status, then one card per case.
fn kick_blocks(settings: &DockSettings) -> Vec<FlyoutBlock> {
    let state = state();
    let configured = !channels(settings).is_empty();
    let ready = state
        .challenges
        .iter()
        .filter(|c| c.status == ChallengeStatus::Claimable)
        .count();
    let subtitle = if configured && state.phase == Phase::Watching && state.playing != Some(false) {
        format!(
            "{} · {}",
            phase_text(&state),
            loc::t("KickLootQuality").to_owned()
        )
    } else if configured {
        phase_text(&state)
    } else {
        loc::t("KickLootAddChannels").to_owned()
    };
    let mut blocks = vec![FlyoutBlock::HeroHeader {
        glyph: opentaskbar_ui::flyout::HERO_BRAND_KICK,
        glyph_color: phase_color(&state),
        title: loc::t("KickLootTitle").into(),
        subtitle: Some(subtitle),
        right_value: if ready > 0 {
            Some(loc::t("KickLootCaseReady").to_owned())
        } else {
            state.level.map(|level| {
                format!(
                    "{}\n%{}",
                    loc::t_fmt("KickLootLevelShort", &[&level.number.to_string()]),
                    (level.ratio() * 100.0).floor() as u32
                )
            })
        },
    }];
    if let Some(level) = state.level {
        blocks.push(FlyoutBlock::ProgressBar {
            label: loc::t_fmt("KickLootLevel", &[&level.number.to_string()]),
            value_text: loc::t_fmt(
                "KickLootXp",
                &[
                    &group_digits(level.progress_xp),
                    &group_digits(level.progress_xp + level.xp_to_next),
                ],
            ),
            ratio: level.ratio(),
            tone: BarTone::Level,
        });
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("KickLootTotalXp").into(),
            value: group_digits(level.total_xp),
        });
    }
    if let Some(streak) = state.streak {
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("KickLootStreak").into(),
            value: loc::t_fmt("KickLootStreakDays", &[&streak.to_string()]),
        });
    }
    if !configured {
        blocks.push(FlyoutBlock::Note(loc::t("KickLootUnconfigured").into()));
    } else if state.fetched_at.is_none() {
        blocks.push(FlyoutBlock::Note(loc::t("KickLootChecking").into()));
    } else if state.challenges.is_empty() {
        blocks.push(FlyoutBlock::Note(loc::t("KickLootNoCases").into()));
    }
    for case in ordered_cases(&state) {
        match case.status {
            ChallengeStatus::Claimed => blocks.push(FlyoutBlock::HighlightRow {
                glyph: '\u{E73E}',
                color: DONE_GREEN,
                label: case.name.clone(),
                value: case
                    .reward
                    .as_ref()
                    .map_or_else(|| loc::t("KickLootClaimed").to_owned(), reward_text),
                image: case
                    .reward
                    .as_ref()
                    .and_then(|reward| reward.image_url.as_ref())
                    .and_then(|url| state.reward_images.get(url).cloned()),
            }),
            ChallengeStatus::Claimable => blocks.push(FlyoutBlock::HighlightRow {
                glyph: KICK_LOOT_GLYPH,
                color: READY_AMBER,
                label: case.name.clone(),
                value: loc::t("KickLootClaiming").to_owned(),
                image: None,
            }),
            ChallengeStatus::InProgress => {
                let progress = state.estimated_progress(case);
                let left = state.estimated_remaining(case);
                let ratio = if case.threshold > 0 {
                    (progress as f32 / case.threshold as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                blocks.push(FlyoutBlock::ProgressBar {
                    label: case.name.clone(),
                    value_text: format!(
                        "{} · {}",
                        loc::t_fmt(
                            "KickLootProgress",
                            &[&progress.to_string(), &case.threshold.to_string()]
                        ),
                        loc::t_fmt("KickLootMinutesLeft", &[&left.to_string()])
                    ),
                    ratio,
                    tone: BarTone::Accent,
                });
            }
        }
    }
    if let Some(at) = state.fetched_at {
        let minutes = at.elapsed().as_secs() / 60;
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("KickLootLastCheck").into(),
            value: if minutes == 0 {
                loc::t("KickLootCheckedNow").to_owned()
            } else {
                loc::t_fmt("KickLootCheckedAgo", &[&minutes.to_string()])
            },
        });
    }
    if let Some(last) = state.claimed.last() {
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("KickLootLastOpened").into(),
            value: last.clone(),
        });
    }
    if let Some(error) = state
        .error
        .as_ref()
        .filter(|_| state.phase != Phase::Watching || state.fetched_at.is_none())
    {
        blocks.push(FlyoutBlock::Note(error.clone().into()));
    }
    let mut buttons = vec![
        FlyoutButton::new(
            KICK_LOOT_REFRESH_ID,
            loc::t("KickLootRefresh").to_owned(),
            true,
        )
        .with_glyph(0xE72C),
    ];
    // Signed in: the sign-in button only lives in the settings drawer.
    if !signed_in(&state) {
        buttons.push(
            FlyoutButton::new(
                KICK_LOOT_LOGIN_ID,
                loc::t("KickLootLogin").to_owned(),
                false,
            )
            .with_glyph(0xE77B),
        );
    }
    buttons.push(
        FlyoutButton::new(
            KICK_LOOT_SETTINGS_ID,
            loc::t("KickLootChannelsButton").to_owned(),
            false,
        )
        .with_glyph(0xE713),
    );
    buttons.push(pause_button(Service::Kick));
    blocks.push(FlyoutBlock::ButtonBar(buttons));
    blocks
}

/// The cases in flyout order: a case to open first, then the unfinished ones by
/// minutes left (fewest first), then the opened ones, the latest opened above the
/// earlier ones. Kick gives no opening time, so cases opened before this session
/// keep Kick's order below those opened in it.
fn ordered_cases(state: &LootState) -> Vec<&super::Challenge> {
    let mut cases: Vec<&super::Challenge> = state.challenges.iter().collect();
    cases.sort_by_key(|case| match case.status {
        ChallengeStatus::Claimable => (0, 0),
        ChallengeStatus::InProgress => (1, state.estimated_remaining(case)),
        ChallengeStatus::Claimed => {
            let opened = state.claimed.iter().rposition(|name| *name == case.name);
            (
                2,
                opened.map_or(u32::MAX, |index| {
                    u32::try_from(state.claimed.len() - index).unwrap_or(u32::MAX)
                }),
            )
        }
    });
    cases
}

/// Kick answered for a signed-in account (level or cases read, or a stream playing).
fn signed_in(state: &LootState) -> bool {
    state.phase != Phase::NeedLogin
        && (state.level.is_some()
            || state.fetched_at.is_some()
            || matches!(
                state.phase,
                Phase::Watching | Phase::AllOffline | Phase::Searching
            ))
}

/// `12345` → `12.345`-style grouping with the locale's separator.
fn group_digits(value: u64) -> String {
    let digits = value.to_string();
    let separator = loc::t("KickLootThousands").to_owned();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push_str(&separator);
        }
        out.push(ch);
    }
    out
}

/// What an opened case gave: the item's name (its picture sits beside it).
fn reward_text(reward: &super::Reward) -> String {
    reward
        .name
        .clone()
        .unwrap_or_else(|| loc::t("KickLootClaimed").to_owned())
}

#[cfg(test)]
mod tests {
    use super::super::{Challenge, ChallengeStatus, LootState};
    use super::ordered_cases;

    fn case(name: &str, status: ChallengeStatus, progress: u32, threshold: u32) -> Challenge {
        Challenge {
            id: name.to_owned(),
            name: name.to_owned(),
            progress,
            threshold,
            status,
            reward: None,
        }
    }

    #[test]
    fn cases_go_ready_then_fewest_minutes_left_then_latest_opened() {
        let state = LootState {
            challenges: vec![
                case("Old", ChallengeStatus::Claimed, 60, 60),
                case("Christmas", ChallengeStatus::InProgress, 8, 180),
                case("Weekly", ChallengeStatus::Claimed, 180, 180),
                case("Daily", ChallengeStatus::InProgress, 50, 60),
                case("Event", ChallengeStatus::Claimable, 30, 30),
                case("Monthly", ChallengeStatus::Claimed, 600, 600),
            ],
            claimed: vec!["Monthly".to_owned(), "Weekly".to_owned()],
            ..LootState::default()
        };
        let names: Vec<&str> = ordered_cases(&state)
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["Event", "Daily", "Christmas", "Weekly", "Monthly", "Old"]
        );
    }
}
