//! Twitch half of the Kick & Twitch Drops widget (fork only): lists the
//! signed-in account's drop campaigns, and for the one the user starts keeps a
//! fitting live channel playing in a hidden, muted WebView2 so the drops
//! progress, switching channels when one ends, and claims each drop once earned.
//!
//! Two pages share one WebView2 profile (`%LOCALAPPDATA%\OpenTaskbar\twitch_webview`):
//! the player (`www.twitch.tv/<channel>`, 160p, muted, page kept "visible" so
//! Twitch never pauses it in the background) and a reader page that opens
//! Twitch's own drops and inventory pages. The widget reads the answers those
//! pages already receive and claims with the page's own claim button; its own
//! requests are public channel lookups that carry no session.

mod host;
mod images;
pub mod parse;
mod view;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use opentaskbar_core::settings::DockSettings;

pub use parse::{Campaign, Drop};
pub use view::*;

/// What the widget is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Not running (widget off).
    #[default]
    Off,
    /// The WebView2 is starting or the campaigns are being read the first time.
    Starting,
    /// No Twitch session in the profile: the user has to sign in.
    NeedLogin,
    /// Signed in, no campaign started.
    Idle,
    /// Looking for a live channel that offers the started campaign.
    Searching,
    /// A channel is playing for the started campaign.
    Watching,
    /// No live channel offers the campaign; asked again every few minutes.
    NoChannel,
    /// Every drop of the started campaign is claimed.
    Done,
    /// The WebView2 could not start (see `DropsState::error`).
    Failed,
}

/// A decoded picture for a flyout row: width, height, straight BGRA.
pub type Picture = Arc<(u32, u32, Vec<u8>)>;

/// Everything the chip and the flyout show.
#[derive(Clone, Debug, Default)]
pub struct DropsState {
    pub phase: Phase,
    /// Login of the signed-in account.
    pub user: Option<String>,
    pub campaigns: Vec<Campaign>,
    /// The started campaign.
    pub selected: Option<String>,
    /// The channel playing now.
    pub channel: Option<String>,
    /// That channel has been live for many hours (a round-the-clock stream).
    pub channel_always_on: bool,
    /// When the campaigns were last read.
    pub fetched_at: Option<Instant>,
    /// Seconds watched since that read, for a local countdown between reads.
    pub watched_secs_since_fetch: u64,
    /// Drops claimed in this session, newest last.
    pub claimed: Vec<String>,
    /// Why the player failed or the last request went wrong.
    pub error: Option<String>,
    /// The sign-in window is open.
    pub login_open: bool,
    /// Whether the player's video moved during the last minute.
    pub playing: Option<bool>,
    /// Box art and reward pictures, by URL.
    pub pictures: HashMap<String, Picture>,
    /// Games whose campaigns the list leaves out and never starts by itself.
    pub hidden_games: Vec<String>,
    /// Campaigns to start, in order, after the started one is done.
    pub queue: Vec<String>,
    /// Campaigns given up because Twitch counted no progress for them; never
    /// started again by themselves.
    pub stalled: Vec<String>,
}

impl DropsState {
    /// Whether `game`'s campaigns are hidden.
    #[must_use]
    pub fn game_hidden(&self, game: &str) -> bool {
        let game = game.trim();
        !game.is_empty()
            && self
                .hidden_games
                .iter()
                .any(|g| g.eq_ignore_ascii_case(game))
    }

    /// Position of `campaign` in the queue, from 0.
    #[must_use]
    pub fn queue_position(&self, campaign: &str) -> Option<usize> {
        self.queue.iter().position(|id| id == campaign)
    }

    /// The started campaign, when it is in the list.
    #[must_use]
    pub fn selected_campaign(&self) -> Option<&Campaign> {
        let id = self.selected.as_ref()?;
        self.campaigns.iter().find(|c| &c.id == id)
    }

    /// Minutes watched for `drop`, counting the time since the last read for the
    /// drop being earned now.
    #[must_use]
    pub fn estimated_watched(&self, campaign: &Campaign, drop: &Drop) -> u32 {
        let live = self.phase == Phase::Watching
            && self.selected.as_deref() == Some(campaign.id.as_str())
            && campaign
                .current_drop(now_unix())
                .is_some_and(|current| current.id == drop.id);
        let extra = if live {
            u32::try_from(self.watched_secs_since_fetch / 60).unwrap_or(0)
        } else {
            0
        };
        (drop.watched + extra).min(drop.required.max(drop.watched))
    }
}

/// Seconds since 1970.
#[must_use]
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

fn state_cell() -> &'static Mutex<DropsState> {
    static STATE: std::sync::OnceLock<Mutex<DropsState>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| {
        let prefs = load_prefs();
        Mutex::new(DropsState {
            selected: prefs.campaign,
            hidden_games: prefs.hidden_games,
            queue: prefs.queue,
            stalled: prefs.stalled,
            ..DropsState::default()
        })
    })
}

/// A copy of the current state.
#[must_use]
pub fn state() -> DropsState {
    state_cell()
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Changes the state and wakes the docks and any open flyout.
pub(crate) fn update(change: impl FnOnce(&mut DropsState)) {
    if let Ok(mut guard) = state_cell().lock() {
        change(&mut guard);
    }
    notify();
}

type Listener = Arc<dyn Fn() + Send + Sync>;
type ListenerList = Mutex<Vec<Weak<dyn Fn() + Send + Sync>>>;

fn listeners() -> &'static ListenerList {
    static LISTENERS: std::sync::OnceLock<ListenerList> = std::sync::OnceLock::new();
    LISTENERS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Calls `listener` after every state change while it is alive.
pub fn subscribe(listener: &Listener) {
    if let Ok(mut list) = listeners().lock() {
        list.retain(|weak| weak.strong_count() > 0);
        if !list
            .iter()
            .any(|weak| weak.upgrade().is_some_and(|l| Arc::ptr_eq(&l, listener)))
        {
            list.push(Arc::downgrade(listener));
        }
    }
}

fn notify() {
    crate::dock::notify_widget_data_ready();
    let alive: Vec<Listener> = listeners()
        .lock()
        .map(|list| list.iter().filter_map(Weak::upgrade).collect())
        .unwrap_or_default();
    for listener in alive {
        listener();
    }
}

fn selection_file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(base)
            .join("OpenTaskbar")
            .join("twitch_drops.json"),
    )
}

/// Games hidden until the user shows them again: ones the user does not play.
const DEFAULT_HIDDEN_GAMES: [&str; 62] = [
    "Madden NFL 27",
    "Teamfight Tactics",
    "Riftbound",
    "EA Sports College Football 27",
    "League of Legends",
    "Poco Loco",
    "ARKNIGHTS: ENDFIELD",
    "Infinity Nikki",
    "Predecessor",
    "Kakele Online - MMORPG",
    "Last Pirates - Die Together",
    "Old School Runescape",
    "Hold Your Horses",
    "Wolvesville",
    "Doomsday: Last Survivors",
    "Lords Mobile",
    "Prism TCG",
    "Two Point Museum",
    "Rivals of Aether II",
    "Coin Pusher Live",
    "Zenless Zone Zero",
    "Blue Protocol: Star Resonance",
    "DK Online",
    "ACE COMBAT 8: WINGS OF THEVE",
    "Freestyle Football 2",
    "Voyagers of Nera",
    "Krunker",
    "GRAIN ROT",
    "Shroud of the Avatar: Forsaken Virtues",
    "West Hunt",
    "Mobile Dungeon",
    "Modern Warships",
    "Legion TD 2",
    "DOFUS Touch",
    "WAKFU",
    "Dofus",
    "Out of the Park Baseball 27",
    "Shakes and Fidget",
    "MARVEL Strike Force",
    "Rewinding Cadence",
    "Night Crows",
    "Ravendawn",
    "Super Animal Royale",
    "Palia",
    "STALZONE",
    "Aniimo",
    "XFL",
    "Star Citizen",
    "Drive UP: Together",
    "Petit Planet",
    "World of Tanks Console",
    "Mir Korabley",
    "Infestation: The New Z",
    "Caliber",
    "MARVEL Contest of Champions",
    "Marbles on Stream",
    "Splinterlands",
    "Stonestorm",
    "Hunt Club On Stream",
    "The Quinfall",
    "Tanki Online",
    "Coryphaeus Championships",
];

/// What `twitch_drops.json` keeps.
#[derive(Default)]
struct Prefs {
    campaign: Option<String>,
    hidden_games: Vec<String>,
    queue: Vec<String>,
    stalled: Vec<String>,
}

fn strings(value: Option<&serde_json::Value>) -> Option<Vec<String>> {
    value.and_then(serde_json::Value::as_array).map(|items| {
        items
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect()
    })
}

/// The saved choices; a file without a hidden list gets the default one.
fn load_prefs() -> Prefs {
    let value: serde_json::Value = selection_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(serde_json::Value::Null);
    let mut hidden = strings(value.get("hidden_games")).unwrap_or_else(|| {
        DEFAULT_HIDDEN_GAMES
            .iter()
            .map(|g| (*g).to_owned())
            .collect()
    });
    let mut seen = std::collections::HashSet::new();
    hidden.retain(|g| seen.insert(g.to_lowercase()));
    Prefs {
        campaign: value
            .get("campaign")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        hidden_games: hidden,
        queue: strings(value.get("queue")).unwrap_or_default(),
        stalled: strings(value.get("stalled")).unwrap_or_default(),
    }
}

fn save_prefs(state: &DropsState) {
    let Some(file) = selection_file() else {
        return;
    };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(
        file,
        serde_json::json!({
            "campaign": state.selected,
            "hidden_games": state.hidden_games,
            "queue": state.queue,
            "stalled": state.stalled,
        })
        .to_string(),
    );
}

/// Changes the state, saves the choices and wakes the views.
fn update_prefs(change: impl FnOnce(&mut DropsState)) {
    if let Ok(mut guard) = state_cell().lock() {
        change(&mut guard);
        save_prefs(&guard);
    }
    notify();
}

/// The hidden games, in the order they were hidden.
#[must_use]
pub fn hidden_games() -> Vec<String> {
    state().hidden_games
}

/// Hides (`true`) or shows `game`'s campaigns.
pub fn set_game_hidden(game: &str, hidden: bool) {
    let game = game.trim().to_owned();
    if game.is_empty() {
        return;
    }
    update_prefs(|s| {
        s.hidden_games.retain(|g| !g.eq_ignore_ascii_case(&game));
        if hidden {
            s.hidden_games.push(game.clone());
            // A queued campaign of a hidden game leaves the queue.
            let gone: Vec<String> = s
                .campaigns
                .iter()
                .filter(|c| c.game.eq_ignore_ascii_case(&game))
                .map(|c| c.id.clone())
                .collect();
            s.queue.retain(|id| !gone.contains(id));
        }
    });
}

/// Shows every hidden game again.
pub fn show_all_games() {
    update_prefs(|s| s.hidden_games.clear());
}

/// Adds `campaign` to the end of the queue, or takes it out.
pub fn toggle_queued(campaign: &str) {
    update_prefs(|s| {
        if s.queue.iter().any(|id| id == campaign) {
            s.queue.retain(|id| id != campaign);
        } else if s.selected.as_deref() != Some(campaign) {
            s.queue.push(campaign.to_owned());
        }
    });
}

/// Remembers that Twitch counted no progress for `campaign`, so it is not
/// started again by itself. Campaigns no longer offered are forgotten.
pub(crate) fn give_up(campaign: &str) {
    update_prefs(|s| {
        let offered: Vec<&str> = s.campaigns.iter().map(|c| c.id.as_str()).collect();
        if !offered.is_empty() {
            s.stalled.retain(|id| offered.contains(&id.as_str()));
        }
        if !s.stalled.iter().any(|id| id == campaign) {
            s.stalled.push(campaign.to_owned());
        }
    });
}

/// Starts or stops the hidden pages with the widget and its pause. Cheap when
/// nothing changed; called on every widget tick.
pub fn sync(settings: &DockSettings) {
    static LAST: Mutex<bool> = Mutex::new(false);
    let wanted = settings.is_widget_enabled(crate::widgets::kick_loot::KICK_LOOT_ID)
        && !crate::widgets::kick_loot::paused(crate::widgets::kick_loot::Service::Twitch);
    let Ok(mut last) = LAST.lock() else {
        return;
    };
    if *last == wanted {
        return;
    }
    *last = wanted;
    drop(last);
    host::send(if wanted {
        host::Cmd::Start
    } else {
        host::Cmd::Stop
    });
}

/// Reads the campaigns again unless the last read is younger than `min_age`.
pub fn refresh(min_age: Duration) {
    host::send(host::Cmd::Refresh(min_age));
}

/// Opens the Twitch sign-in window.
pub fn open_login() {
    host::send(host::Cmd::Login);
}

/// Starts watching for `campaign`, or stops with `None`.
pub fn select(campaign: Option<String>) {
    update_prefs(|s| {
        s.selected.clone_from(&campaign);
        if let Some(id) = &campaign {
            s.queue.retain(|queued| queued != id);
            // Started by hand: it may be watched again.
            s.stalled.retain(|stalled| stalled != id);
        }
        s.channel = None;
        s.playing = None;
    });
    host::send(host::Cmd::Select(campaign));
}
