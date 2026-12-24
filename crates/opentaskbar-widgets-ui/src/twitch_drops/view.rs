//! The Twitch part of the Kick & Twitch Drops widget: its chip line, tooltip
//! line and flyout section.

use std::sync::Mutex;

use opentaskbar_core::i18n as loc;

use super::{Campaign, DropsState, Phase, now_unix, state};
use opentaskbar_design::Rgb;
use opentaskbar_ui::flyout::{BarTone, FlyoutBlock, FlyoutButton, FlyoutIcon};

/// Glyph of a drop or campaign row without a picture (game controller).
pub const TWITCH_DROPS_GLYPH: u16 = 0xE7FC;
const TWITCH_PURPLE: Rgb = (0xa9, 0x70, 0xff);
const READY_AMBER: Rgb = (0xf5, 0x9e, 0x0b);
const DONE_GREEN: Rgb = (0x22, 0xc5, 0x5e);
const IDLE_GREY: Rgb = (0x94, 0xa3, 0xb8);
const ERROR_RED: Rgb = (0xef, 0x44, 0x44);
const PLAY_GLYPH: u16 = 0xE768;
const STOP_GLYPH: u16 = 0xE71A;

/// Flyout ids of the Twitch section start here, above the Kick section's ids.
pub const TWITCH_DROPS_FIRST_ID: u32 = 10_000;
pub const TWITCH_DROPS_REFRESH_ID: u32 = 10_001;
pub const TWITCH_DROPS_LOGIN_ID: u32 = 10_002;
pub const TWITCH_DROPS_INVENTORY_ID: u32 = 10_003;
pub const TWITCH_DROPS_LINK_ID: u32 = 10_004;
/// A campaign row is `ROW_BASE + index`, its start/stop button `BUTTON_BASE + index`.
pub const TWITCH_DROPS_ROW_BASE: u32 = 11_000;
pub const TWITCH_DROPS_BUTTON_BASE: u32 = 12_000;
/// Rows of the drops of the started campaign (not clickable).
const DROP_ROW_BASE: u32 = 13_000;
/// Most campaigns listed.
const MAX_LISTED: usize = 200;

/// Campaign ids of the rows last drawn, in row order.
static ROWS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The campaign of row `index` of the last drawn flyout.
#[must_use]
pub fn row_campaign(index: u32) -> Option<String> {
    ROWS.lock().ok()?.get(usize::try_from(index).ok()?).cloned()
}

/// The campaigns the flyout lists, one per game, in order: the started one,
/// the queued ones in queue order, those with progress, those whose game
/// account is linked, then the rest; the last three by the closest end. Each
/// game's row stands for all of its campaigns (see [`game_campaigns`]).
/// Finished, not yet started and hidden games' campaigns are left out.
#[must_use]
pub fn listed_campaigns(state: &DropsState) -> Vec<&Campaign> {
    let now = now_unix();
    let mut list: Vec<&Campaign> = state
        .campaigns
        .iter()
        .filter(|c| {
            state.selected.as_deref() == Some(c.id.as_str())
                || state.queue_position(&c.id).is_some()
                || (!c.finished()
                    && c.starts.is_none_or(|at| at <= now)
                    && !state.game_hidden(&c.game))
        })
        .collect();
    list.sort_by_key(|c| {
        let (group, order) = if state.selected.as_deref() == Some(c.id.as_str()) {
            (0, 0)
        } else if let Some(position) = state.queue_position(&c.id) {
            (1, i64::try_from(position).unwrap_or(0))
        } else if c.drops.iter().any(|d| d.watched > 0 && !d.claimed) {
            (2, c.ends.unwrap_or(i64::MAX))
        } else if c.connected {
            (3, c.ends.unwrap_or(i64::MAX))
        } else {
            (4, c.ends.unwrap_or(i64::MAX))
        };
        (group, order)
    });
    let mut shown: Vec<&Campaign> = Vec::new();
    list.retain(|c| {
        if shown.iter().any(|s| super::parse::same_game(s, c)) {
            false
        } else {
            shown.push(c);
            true
        }
    });
    list.truncate(MAX_LISTED);
    list
}

/// The unfinished, started campaigns of `campaign`'s game, `campaign` first.
#[must_use]
pub fn game_campaigns<'a>(state: &'a DropsState, campaign: &'a Campaign) -> Vec<&'a Campaign> {
    let now = now_unix();
    let mut list = vec![campaign];
    list.extend(state.campaigns.iter().filter(|c| {
        c.id != campaign.id
            && super::parse::same_game(c, campaign)
            && !c.finished()
            && c.starts.is_none_or(|at| at <= now)
            && c.ends.is_none_or(|at| at > now)
    }));
    list
}

/// What the widget is doing, in one short line.
fn phase_text(state: &DropsState) -> String {
    if crate::kick_loot::paused(crate::kick_loot::Service::Twitch) {
        return loc::t("KickLootPaused").to_owned();
    }
    if state.login_open {
        return loc::t("TwitchDropsLoginOpen").to_owned();
    }
    match state.phase {
        Phase::Off | Phase::Starting => loc::t("TwitchDropsStarting").to_owned(),
        Phase::NeedLogin => loc::t("TwitchDropsSignIn").to_owned(),
        Phase::Idle => loc::t("TwitchDropsPickCampaign").to_owned(),
        Phase::Searching => loc::t("TwitchDropsSearching").to_owned(),
        Phase::Watching => state.channel.as_ref().map_or_else(
            || loc::t("TwitchDropsSearching").to_owned(),
            |channel| {
                if state.playing == Some(false) {
                    loc::t_fmt("TwitchDropsStalled", &[channel])
                } else if state.channel_always_on {
                    loc::t_fmt("TwitchDropsWatchingAllDay", &[channel])
                } else {
                    loc::t_fmt("TwitchDropsWatching", &[channel])
                }
            },
        ),
        Phase::NoChannel => loc::t("TwitchDropsNoChannel").to_owned(),
        Phase::Done => loc::t("TwitchDropsDone").to_owned(),
        Phase::Failed => loc::t("TwitchDropsFailed").to_owned(),
    }
}

fn phase_color(state: &DropsState) -> Rgb {
    if crate::kick_loot::paused(crate::kick_loot::Service::Twitch) {
        return crate::kick_loot::PAUSED_RED;
    }
    match state.phase {
        Phase::Watching => TWITCH_PURPLE,
        Phase::NeedLogin | Phase::NoChannel => READY_AMBER,
        Phase::Done => DONE_GREEN,
        Phase::Failed => ERROR_RED,
        _ => IDLE_GREY,
    }
}

/// `90` → `1 sa 30 dk`-style text.
fn duration_text(minutes: u32) -> String {
    let (hours, rest) = (minutes / 60, minutes % 60);
    if hours == 0 {
        loc::t_fmt("TwitchDropsMinutes", &[&rest.to_string()])
    } else if rest == 0 {
        loc::t_fmt("TwitchDropsHours", &[&hours.to_string()])
    } else {
        loc::t_fmt(
            "TwitchDropsHoursMinutes",
            &[&hours.to_string(), &rest.to_string()],
        )
    }
}

/// Time until `end` (Unix seconds), as "3 days left" / "5 h left".
fn ends_text(end: i64) -> String {
    let left = (end - now_unix()).max(0);
    let days = left / 86_400;
    if days >= 1 {
        loc::t_fmt("TwitchDropsEndsDays", &[&days.to_string()])
    } else {
        loc::t_fmt("TwitchDropsEndsHours", &[&(left / 3600).max(1).to_string()])
    }
}

/// The started campaign's next drop and the time it still needs.
fn progress_text(state: &DropsState) -> Option<String> {
    let campaign = state.selected_campaign()?;
    let drop = campaign.current_drop(now_unix())?;
    let watched = state.estimated_watched(campaign, drop);
    let name = drop.benefit.as_deref().unwrap_or(&drop.name);
    Some(format!(
        "{name} · {}",
        loc::t_fmt(
            "TwitchDropsLeft",
            &[&duration_text(drop.required.saturating_sub(watched))]
        )
    ))
}

/// Chip lines `(top, bottom, color)` while a campaign is started, else `None`.
#[must_use]
pub fn chip_lines() -> Option<(String, String, Rgb)> {
    let state = state();
    let campaign = state.selected_campaign()?;
    let bottom = progress_text(&state).unwrap_or_else(|| {
        if campaign.game.is_empty() {
            campaign.name.clone()
        } else {
            campaign.game.clone()
        }
    });
    Some((phase_text(&state), bottom, phase_color(&state)))
}

/// Whether a Twitch stream plays now.
#[must_use]
pub fn watching() -> bool {
    state().phase == Phase::Watching
}

/// The Twitch line of the chip tooltip.
#[must_use]
pub fn tooltip_line() -> String {
    let state = state();
    let mut parts = vec![loc::t("TwitchDropsTitle").to_owned(), phase_text(&state)];
    if let Some(progress) = progress_text(&state) {
        parts.push(progress);
    }
    parts.join(" · ")
}

fn icon(state: &DropsState, url: Option<&String>) -> Option<FlyoutIcon> {
    let picture = state.pictures.get(url?)?;
    let (width, height, bgra) = picture.as_ref();
    Some(FlyoutIcon {
        width: *width,
        height: *height,
        bgra: bgra.clone().into(),
    })
}

/// One note per game whose rewards were watched in full but wait for the game
/// account to be linked: "Diablo IV: link your account to get Jagged Impaler".
fn link_notes(campaigns: &[Campaign]) -> Vec<String> {
    let mut games: Vec<(String, Vec<String>)> = Vec::new();
    for campaign in campaigns {
        for drop in campaign.waiting_for_link() {
            let game = if campaign.game.trim().is_empty() {
                campaign.name.clone()
            } else {
                campaign.game.trim().to_owned()
            };
            let name = drop.benefit.clone().unwrap_or_else(|| drop.name.clone());
            let index = games
                .iter()
                .position(|(g, _)| g.eq_ignore_ascii_case(&game))
                .unwrap_or_else(|| {
                    games.push((game, Vec::new()));
                    games.len() - 1
                });
            if !games[index].1.contains(&name) {
                games[index].1.push(name);
            }
        }
    }
    games
        .into_iter()
        .map(|(game, items)| loc::t_fmt("TwitchDropsLinkToGet", &[&game, &items.join(", ")]))
        .collect()
}

/// Signed in (the campaigns were read or a session is known).
fn signed_in(state: &DropsState) -> bool {
    state.phase != Phase::NeedLogin && (state.user.is_some() || state.fetched_at.is_some())
}

/// The flyout section: status, the started campaign's drops, then the campaign list.
#[must_use]
pub fn twitch_drops_blocks() -> Vec<FlyoutBlock> {
    let state = state();
    let now = now_unix();
    let selected = state.selected_campaign();
    let subtitle = match (&state.user, state.phase) {
        (Some(user), Phase::Idle) => format!("{} · {user}", phase_text(&state)),
        (_, Phase::Watching) if state.playing != Some(false) => {
            format!(
                "{} · {}",
                phase_text(&state),
                loc::t("TwitchDropsQuality").to_owned()
            )
        }
        _ => phase_text(&state),
    };
    let mut blocks = vec![FlyoutBlock::HeroHeader {
        glyph: opentaskbar_ui::flyout::HERO_BRAND_TWITCH,
        glyph_color: phase_color(&state),
        title: loc::t("TwitchDropsTitle").into(),
        subtitle: Some(subtitle),
        right_value: selected.and_then(|c| {
            let (watched, required) = game_campaigns(&state, c).iter().fold((0, 0), |(w, r), c| {
                let (cw, cr) = c.totals();
                (w + cw, r + cr)
            });
            (required > 0).then(|| {
                format!(
                    "%{}",
                    (u64::from(watched) * 100 / u64::from(required)).min(100)
                )
            })
        }),
    }];
    if let Some(campaign) = selected {
        blocks.push(FlyoutBlock::StatRow {
            label: if campaign.game.is_empty() {
                loc::t("TwitchDropsCampaign").into()
            } else {
                campaign.game.clone().into()
            },
            value: campaign.name.clone(),
        });
        if !campaign.connected {
            blocks.push(FlyoutBlock::Note(loc::t("TwitchDropsLinkNeeded").into()));
        }
        // The started campaign's drops, then those of the game's other
        // campaigns, which are watched for one after the other.
        let game_drops: Vec<(&Campaign, &super::Drop)> = game_campaigns(&state, campaign)
            .into_iter()
            .flat_map(|c| c.drops.iter().map(move |d| (c, d)))
            .collect();
        for (index, (owner, drop)) in game_drops.into_iter().enumerate() {
            let watched = state.estimated_watched(owner, drop);
            let name = drop.benefit.clone().unwrap_or_else(|| drop.name.clone());
            let (subtitle, badge, color) = if drop.claimed {
                (
                    loc::t("TwitchDropsClaimed").to_owned(),
                    Some(loc::t("TwitchDropsClaimedBadge").to_owned()),
                    DONE_GREEN,
                )
            } else if drop.claimable() && !owner.connected {
                (
                    loc::t("TwitchDropsWaitingLink").to_owned(),
                    None,
                    READY_AMBER,
                )
            } else if drop.claimable() {
                (loc::t("TwitchDropsClaiming").to_owned(), None, READY_AMBER)
            } else if !drop.open_at(now) {
                (
                    drop.starts.filter(|at| *at > now).map_or_else(
                        || loc::t("TwitchDropsDropClosed").to_owned(),
                        |_| loc::t("TwitchDropsDropLater").to_owned(),
                    ),
                    None,
                    IDLE_GREY,
                )
            } else {
                (
                    format!(
                        "{} / {}",
                        duration_text(watched),
                        duration_text(drop.required)
                    ),
                    (drop.required > 0).then(|| {
                        format!(
                            "%{}",
                            (u64::from(watched) * 100 / u64::from(drop.required)).min(100)
                        )
                    }),
                    TWITCH_PURPLE,
                )
            };
            blocks.push(FlyoutBlock::RichActionRow {
                id: DROP_ROW_BASE + u32::try_from(index).unwrap_or(0),
                glyph: TWITCH_DROPS_GLYPH,
                glyph_color: color,
                icon: icon(&state, drop.image_url.as_ref()),
                title: name,
                subtitle: Some(subtitle),
                badge,
                button: None,
            });
        }
        if let Some(drop) = campaign.current_drop(now)
            && drop.required > 0
            && !drop.claimable()
        {
            let watched = state.estimated_watched(campaign, drop);
            blocks.push(FlyoutBlock::ProgressBar {
                label: drop.benefit.clone().unwrap_or_else(|| drop.name.clone()),
                value_text: format!(
                    "{} / {}",
                    duration_text(watched),
                    duration_text(drop.required)
                ),
                ratio: (watched as f32 / drop.required as f32).clamp(0.0, 1.0),
                tone: BarTone::Accent,
            });
        }
        if let Some(last) = state.claimed.last() {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("TwitchDropsLastClaimed").into(),
                value: last.clone(),
            });
        }
        blocks.push(FlyoutBlock::Separator);
    }
    // Rewards watched in full that wait for a game account link, by game.
    for note in link_notes(&state.campaigns) {
        blocks.push(FlyoutBlock::Note(note.into()));
    }
    let listed = listed_campaigns(&state);
    if let Ok(mut rows) = ROWS.lock() {
        *rows = listed.iter().map(|c| c.id.clone()).collect();
    }
    if state.phase == Phase::NeedLogin {
        blocks.push(FlyoutBlock::Note(loc::t("TwitchDropsSignInNote").into()));
    } else if state.fetched_at.is_none() {
        blocks.push(FlyoutBlock::Note(loc::t("TwitchDropsLoading").into()));
    } else if listed.is_empty() {
        blocks.push(FlyoutBlock::Note(loc::t("TwitchDropsNoCampaigns").into()));
    } else {
        blocks.push(FlyoutBlock::StatusHeader {
            title: loc::t("TwitchDropsCampaigns").into(),
            status_label: loc::t_fmt("TwitchDropsCampaignCount", &[&listed.len().to_string()]),
            status_color: TWITCH_PURPLE,
            action_id: None,
            action_label: None,
        });
    }
    for (index, campaign) in listed.iter().enumerate() {
        let index = u32::try_from(index).unwrap_or(0);
        let active = state.selected.as_deref() == Some(campaign.id.as_str());
        // The row stands for every campaign of the game.
        let group = game_campaigns(&state, campaign);
        let (watched, required) = group.iter().fold((0, 0), |(w, r), c| {
            let (cw, cr) = c.totals();
            (w + cw, r + cr)
        });
        let mut parts = Vec::new();
        if group.len() > 1 {
            parts.push(loc::t_fmt(
                "TwitchDropsCampaignsInGame",
                &[&group.len().to_string()],
            ));
        }
        if required > 0 {
            parts.push(duration_text(required));
        }
        if let Some(end) = group.iter().filter_map(|c| c.ends).min() {
            parts.push(ends_text(end));
        }
        let mut rewards: Vec<String> = Vec::new();
        for c in &group {
            if c.drops.iter().any(|d| d.benefit.is_some()) {
                for name in c.rewards_text().split(", ") {
                    if !name.is_empty() && !rewards.iter().any(|r| r == name) {
                        rewards.push(name.to_owned());
                    }
                }
            }
        }
        if !rewards.is_empty() {
            parts.push(rewards.join(", "));
        }
        if parts.is_empty() {
            // Nothing else to say: the campaign name, so the row is not bare.
            parts.push(campaign.name.clone());
        }
        let badge = if active {
            Some(loc::t("TwitchDropsActive").to_owned())
        } else if let Some(position) = state.queue_position(&campaign.id) {
            // Queue numbers count the started campaign as the first.
            Some(format!(
                "{}.",
                position + 1 + usize::from(state.selected_campaign().is_some())
            ))
        } else if !group.iter().any(|c| c.connected) {
            Some(loc::t("TwitchDropsNotLinked").to_owned())
        } else if watched > 0 && required > 0 {
            Some(format!(
                "%{}",
                (u64::from(watched) * 100 / u64::from(required)).min(100)
            ))
        } else {
            None
        };
        blocks.push(FlyoutBlock::RichActionRow {
            id: TWITCH_DROPS_ROW_BASE + index,
            glyph: TWITCH_DROPS_GLYPH,
            glyph_color: if active { TWITCH_PURPLE } else { IDLE_GREY },
            icon: icon(&state, campaign.box_art.as_ref()),
            title: if campaign.game.is_empty() {
                campaign.name.clone()
            } else {
                campaign.game.clone()
            },
            subtitle: Some(parts.join(" · ")),
            badge,
            button: Some(if active {
                (TWITCH_DROPS_BUTTON_BASE + index, STOP_GLYPH, ERROR_RED)
            } else {
                (TWITCH_DROPS_BUTTON_BASE + index, PLAY_GLYPH, TWITCH_PURPLE)
            }),
        });
    }
    if let Some(error) = state
        .error
        .as_ref()
        .filter(|_| state.phase != Phase::Watching)
    {
        blocks.push(FlyoutBlock::Note(error.clone().into()));
    }
    let mut buttons = vec![
        FlyoutButton::new(
            TWITCH_DROPS_REFRESH_ID,
            loc::t("TwitchDropsRefresh").to_owned(),
            true,
        )
        .with_glyph(0xE72C),
    ];
    if !signed_in(&state) {
        buttons.push(
            FlyoutButton::new(
                TWITCH_DROPS_LOGIN_ID,
                loc::t("TwitchDropsLogin").to_owned(),
                false,
            )
            .with_glyph(0xE77B),
        );
    }
    if selected.is_some_and(|c| !c.connected && c.link_url.is_some()) {
        buttons.push(
            FlyoutButton::new(
                TWITCH_DROPS_LINK_ID,
                loc::t("TwitchDropsLink").to_owned(),
                false,
            )
            .with_glyph(0xE71B),
        );
    }
    buttons.push(
        FlyoutButton::new(
            TWITCH_DROPS_INVENTORY_ID,
            loc::t("TwitchDropsInventory").to_owned(),
            false,
        )
        .with_glyph(0xE7BF),
    );
    buttons.push(crate::kick_loot::pause_button(
        crate::kick_loot::Service::Twitch,
    ));
    blocks.push(FlyoutBlock::ButtonBar(buttons));
    blocks
}

/// Handles a click in the Twitch section: `None` for an id of another
/// section, else whether the flyout should close.
pub fn twitch_drops_click(id: u32) -> Option<bool> {
    if id < TWITCH_DROPS_FIRST_ID {
        return None;
    }
    Some(match id {
        TWITCH_DROPS_REFRESH_ID => {
            super::refresh(std::time::Duration::from_secs(20));
            false
        }
        TWITCH_DROPS_LOGIN_ID => {
            super::open_login();
            true
        }
        TWITCH_DROPS_INVENTORY_ID => {
            opentaskbar_platform::pins::launch("https://www.twitch.tv/drops/inventory".to_owned());
            true
        }
        TWITCH_DROPS_LINK_ID => {
            if let Some(url) = state().selected_campaign().and_then(|c| c.link_url.clone()) {
                opentaskbar_platform::pins::launch(url);
            }
            true
        }
        _ => {
            let index = if (TWITCH_DROPS_BUTTON_BASE..DROP_ROW_BASE).contains(&id) {
                id - TWITCH_DROPS_BUTTON_BASE
            } else if (TWITCH_DROPS_ROW_BASE..TWITCH_DROPS_BUTTON_BASE).contains(&id) {
                id - TWITCH_DROPS_ROW_BASE
            } else {
                return Some(false);
            };
            if let Some(campaign) = row_campaign(index) {
                let active = state().selected.as_deref() == Some(campaign.as_str());
                super::select((!active).then_some(campaign));
            }
            false
        }
    })
}

/// Right-click on a campaign row: a small menu to start or stop it, queue it
/// or hide its game. Returns whether the flyout should close.
pub fn twitch_drops_secondary(
    id: u32,
    owner_hwnd: usize,
    is_dark: bool,
    border: opentaskbar_ui::menu::BorderStyle,
) -> bool {
    use opentaskbar_ui::menu::{self, MenuEntry, MenuIcon};
    const START: u32 = 1;
    const QUEUE: u32 = 2;
    const HIDE: u32 = 3;
    let index = if (TWITCH_DROPS_BUTTON_BASE..DROP_ROW_BASE).contains(&id) {
        id - TWITCH_DROPS_BUTTON_BASE
    } else if (TWITCH_DROPS_ROW_BASE..TWITCH_DROPS_BUTTON_BASE).contains(&id) {
        id - TWITCH_DROPS_ROW_BASE
    } else {
        return false;
    };
    let Some(campaign_id) = row_campaign(index) else {
        return false;
    };
    let current = state();
    let Some(campaign) = current.campaigns.iter().find(|c| c.id == campaign_id) else {
        return false;
    };
    let active = current.selected.as_deref() == Some(campaign_id.as_str());
    let queued = current.queue_position(&campaign_id).is_some();
    let mut entries = vec![if active {
        MenuEntry::item(START, MenuIcon::Close, loc::t("TwitchDropsStop").to_owned())
    } else {
        MenuEntry::item(START, MenuIcon::Play, loc::t("TwitchDropsStart").to_owned())
    }];
    if !active {
        entries.push(if queued {
            MenuEntry::item(
                QUEUE,
                MenuIcon::Close,
                loc::t("TwitchDropsUnqueue").to_owned(),
            )
        } else {
            MenuEntry::item(
                QUEUE,
                MenuIcon::Layers,
                loc::t("TwitchDropsQueue").to_owned(),
            )
        });
    }
    if !campaign.game.trim().is_empty() {
        entries.push(MenuEntry::Separator);
        entries.push(MenuEntry::item(
            HIDE,
            MenuIcon::Trash,
            loc::t_fmt("TwitchDropsHideGame", &[campaign.game.trim()]),
        ));
    }
    let game = campaign.game.clone();
    // The menu opens at the click, read before the cursor can move.
    let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    // SAFETY: `point` is a valid out parameter for the cursor position.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&raw mut point) };
    let chosen = menu::with_explicit_menu_origin(point, None, || {
        menu::show_popup_menu_with_anchor(owner_hwnd, is_dark, &entries, border, None)
    });
    match chosen {
        Some(START) => super::select((!active).then_some(campaign_id)),
        Some(QUEUE) => super::toggle_queued(&campaign_id),
        Some(HIDE) => {
            if active {
                super::select(None);
            }
            super::set_game_hidden(&game, true);
        }
        _ => {}
    }
    false
}

#[cfg(test)]
mod tests {
    use super::super::{Campaign, Drop, DropsState};
    use super::listed_campaigns;

    fn campaign(id: &str, ends: i64, connected: bool, watched: u32) -> Campaign {
        Campaign {
            id: id.to_owned(),
            ends: Some(ends),
            connected,
            drops: vec![Drop {
                id: format!("{id}-d"),
                required: 60,
                watched,
                ..Drop::default()
            }],
            drops_known: true,
            ..Campaign::default()
        }
    }

    #[test]
    fn started_then_in_progress_then_linked_then_rest() {
        let far = i64::MAX / 2;
        let state = DropsState {
            campaigns: vec![
                campaign("rest", far - 5, false, 0),
                campaign("linked", far, true, 0),
                campaign("progress", far, false, 10),
                campaign("started", far, false, 0),
                campaign("linked-soon", far - 10, true, 0),
            ],
            selected: Some("started".to_owned()),
            ..DropsState::default()
        };
        let order: Vec<&str> = listed_campaigns(&state)
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(
            order,
            ["started", "progress", "linked-soon", "linked", "rest"]
        );
    }

    #[test]
    fn rewards_waiting_for_a_link_get_one_note_per_game() {
        let mut unlinked = campaign("d4", 0, false, 60);
        unlinked.game = "Diablo IV".to_owned();
        unlinked.drops[0].benefit = Some("Jagged Impaler".to_owned());
        let mut other = campaign("d4b", 0, false, 120);
        other.game = "diablo iv".to_owned();
        other.drops[0].benefit = Some("Hoarfrost".to_owned());
        let mut linked = campaign("rust", 0, true, 60);
        linked.game = "Rust".to_owned();
        let in_progress = campaign("x", 0, false, 10);
        let notes = super::link_notes(&[unlinked, other, linked, in_progress]);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("Diablo IV"));
        assert!(notes[0].contains("Jagged Impaler, Hoarfrost"));
    }
}
