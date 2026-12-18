//! Kick Loot widget (fork only): keeps a Kick stream playing in a hidden, muted
//! WebView2 so the signed-in account earns watch time, opens the reward cases
//! (daily, weekly, events) once they are earned, and shows their progress.
//!
//! The stream runs on `player.kick.com/<channel>` (no chat) at the lowest
//! quality, with ads and marketing trackers blocked. The first live channel of the
//! user's list is watched; when it goes offline the next live one takes over.
//! Sign-in happens once, in a window of the same WebView2 profile
//! (`%LOCALAPPDATA%\OpenTaskbar\kick_webview`).

pub(crate) mod host;
mod images;
pub mod parse;
mod view;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use opentaskbar_core::settings::DockSettings;

pub use parse::{Challenge, ChallengeStatus, Level, Reward};
pub use view::*;

/// Widget id.
pub const KICK_LOOT_ID: &str = "kick_loot";
/// Widget extras key: the channels to watch, in order of preference.
pub const KICK_LOOT_CHANNELS_SETTING: &str = "KickLootChannels";

/// What the hidden player is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Not running (widget off or no channels).
    #[default]
    Off,
    /// The WebView2 is starting.
    Starting,
    /// No Kick session in the profile: the user has to sign in.
    NeedLogin,
    /// Asking Kick which channel is live.
    Searching,
    /// A channel is playing.
    Watching,
    /// None of the channels is live; asked again every few minutes.
    AllOffline,
    /// The WebView2 could not start (see `LootState::error`).
    Failed,
}

/// Everything the chip and the flyout show.
#[derive(Clone, Debug, Default)]
pub struct LootState {
    pub phase: Phase,
    /// The channel playing now.
    pub channel: Option<String>,
    pub challenges: Vec<Challenge>,
    /// When the challenges were last read from Kick.
    pub fetched_at: Option<Instant>,
    /// Seconds watched since that read, for a local countdown between reads.
    pub watched_secs_since_fetch: u64,
    /// Cases opened in this session, newest last.
    pub claimed: Vec<String>,
    /// Why the player failed or the last request went wrong.
    pub error: Option<String>,
    /// The sign-in window is open.
    pub login_open: bool,
    /// Account level and XP, from the last read.
    pub level: Option<Level>,
    /// Daily reward streak in days, from the last read.
    pub streak: Option<u32>,
    /// Whether the hidden player's video moved during the last minute (`None`
    /// until it has been measured on the page playing now).
    pub playing: Option<bool>,
    /// Reward pictures saved on disk, by their Kick URL.
    pub reward_images: std::collections::HashMap<String, String>,
}

impl LootState {
    /// Minutes still to watch for `challenge`, counting the time watched since the
    /// last read from Kick.
    #[must_use]
    pub fn estimated_remaining(&self, challenge: &Challenge) -> u32 {
        let watched = u32::try_from(self.watched_secs_since_fetch / 60).unwrap_or(u32::MAX);
        challenge.remaining().saturating_sub(watched)
    }

    /// Minutes watched for `challenge`, including the time since the last read.
    #[must_use]
    pub fn estimated_progress(&self, challenge: &Challenge) -> u32 {
        challenge
            .threshold
            .saturating_sub(self.estimated_remaining(challenge))
            .max(challenge.progress.min(challenge.threshold))
    }
}

fn state_cell() -> &'static Mutex<LootState> {
    static STATE: std::sync::OnceLock<Mutex<LootState>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| Mutex::new(LootState::default()))
}

/// A copy of the current state.
#[must_use]
pub fn state() -> LootState {
    state_cell()
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Changes the state and wakes the docks and any open flyout.
pub(crate) fn update(change: impl FnOnce(&mut LootState)) {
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

/// The channels to watch, in order of preference.
#[must_use]
pub fn channels(settings: &DockSettings) -> Vec<String> {
    crate::widgets::telemetry::kick_channels_from_value(
        crate::widgets::setting_value(settings, KICK_LOOT_CHANNELS_SETTING).as_ref(),
    )
}

/// A part of the widget the user can pause on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Kick,
    Twitch,
}

impl Service {
    const fn index(self) -> usize {
        match self {
            Self::Kick => 0,
            Self::Twitch => 1,
        }
    }

    /// The file whose presence keeps the service paused across restarts.
    fn pause_file(self) -> Option<std::path::PathBuf> {
        let name = match self {
            Self::Kick => "kick_paused",
            Self::Twitch => "twitch_paused",
        };
        let base = std::env::var_os("LOCALAPPDATA")?;
        Some(
            std::path::PathBuf::from(base)
                .join("OpenTaskbar")
                .join(name),
        )
    }
}

fn pause_flags() -> &'static [AtomicBool; 2] {
    static PAUSED: std::sync::OnceLock<[AtomicBool; 2]> = std::sync::OnceLock::new();
    PAUSED.get_or_init(|| {
        [Service::Kick, Service::Twitch]
            .map(|service| AtomicBool::new(service.pause_file().is_some_and(|f| f.exists())))
    })
}

/// Whether the user paused `service`: none of its pages (and no WebView2
/// process of its profile) runs then.
#[must_use]
pub fn paused(service: Service) -> bool {
    pause_flags()[service.index()].load(Ordering::Relaxed)
}

/// Pauses `service` (closes its hidden pages) or resumes it, where its started
/// campaign or channel list carries on from.
pub fn set_paused(service: Service, paused: bool, settings: &DockSettings) {
    pause_flags()[service.index()].store(paused, Ordering::Relaxed);
    if let Some(file) = service.pause_file() {
        let saved = if paused {
            file.parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&file, b""))
        } else {
            std::fs::remove_file(&file).or_else(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(e)
                }
            })
        };
        if let Err(error) = saved {
            opentaskbar_core::log::warn(format!("Drops pause state not saved: {error}"));
        }
    }
    match service {
        Service::Kick => sync(settings),
        Service::Twitch => crate::widgets::twitch_drops::sync(settings),
    }
    notify();
}

/// Starts, reconfigures or stops the hidden player to match the settings and
/// the pause. Cheap when nothing changed; called on every widget tick.
pub fn sync(settings: &DockSettings) {
    static LAST: Mutex<Option<Vec<String>>> = Mutex::new(None);
    let wanted = (settings.is_widget_enabled(KICK_LOOT_ID) && !paused(Service::Kick))
        .then(|| channels(settings))
        .filter(|list| !list.is_empty());
    let Ok(mut last) = LAST.lock() else {
        return;
    };
    if *last == wanted {
        return;
    }
    last.clone_from(&wanted);
    drop(last);
    match wanted {
        Some(list) => host::send(host::Cmd::Configure(list)),
        None => host::send(host::Cmd::Stop),
    }
}

/// Reads the cases again unless the last read is younger than `min_age`.
pub fn refresh(min_age: Duration) {
    host::send(host::Cmd::Refresh(min_age));
}

/// Opens the Kick sign-in window.
pub fn open_login() {
    host::send(host::Cmd::Login);
}

/// Closes the player (app exit).
pub fn shutdown() {
    host::send(host::Cmd::Stop);
}
