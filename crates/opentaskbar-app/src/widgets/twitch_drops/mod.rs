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
}

impl DropsState {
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
        Mutex::new(DropsState {
            selected: load_selection(),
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

fn load_selection() -> Option<String> {
    let raw = std::fs::read_to_string(selection_file()?).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    value
        .get("campaign")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn save_selection(campaign: Option<&str>) {
    let Some(file) = selection_file() else {
        return;
    };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(
        file,
        serde_json::json!({ "campaign": campaign }).to_string(),
    );
}

/// Starts or stops the hidden pages with the widget. Cheap when nothing
/// changed; called on every widget tick.
pub fn sync(settings: &DockSettings) {
    static LAST: Mutex<bool> = Mutex::new(false);
    let wanted = settings.is_widget_enabled(crate::widgets::kick_loot::KICK_LOOT_ID);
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
    save_selection(campaign.as_deref());
    update(|s| {
        s.selected.clone_from(&campaign);
        s.channel = None;
        s.playing = None;
    });
    host::send(host::Cmd::Select(campaign));
}
