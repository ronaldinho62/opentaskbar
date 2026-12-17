// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_untyped)]
#![allow(
    clippy::duration_suboptimal_units,
    clippy::redundant_closure_for_method_calls
)]
use super::spec::AnalyticsFlyoutView;
use crate::*;
use opentaskbar_platform::quick_network;
use opentaskbar_ui::flyout::{FlyoutButton, QuickTile};
use std::ops::{Range, RangeInclusive};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// `MessageBeep` type for the "Default Beep" system sound (`MB_OK`).
const VOLUME_FEEDBACK_BEEP: u32 = 0;

/// Sound to play when a volume slider is released, as the Windows volume flyout does:
/// the "Default Beep" at the new level, or nothing while the output is muted. The user's
/// sound scheme decides what (if anything) is heard.
#[must_use]
pub const fn volume_feedback_beep(muted: bool) -> Option<u32> {
    if muted {
        None
    } else {
        Some(VOLUME_FEEDBACK_BEEP)
    }
}

/// Plays [`volume_feedback_beep`] for the current output state.
fn play_volume_feedback() {
    let (_, muted) = get_audio_state();
    if let Some(kind) = volume_feedback_beep(muted) {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBeep(u_type: u32) -> i32;
        }
        // SAFETY: `MessageBeep` is a stateless, asynchronous Win32 sound call.
        unsafe {
            let _ = MessageBeep(kind);
        }
    }
}

#[cfg(test)]
#[test]
fn app_mixer_sliders_are_the_odd_ids_of_their_row_range() {
    assert!(is_app_slider(101, 101..200) && is_app_slider(199, 101..200));
    assert!(is_app_slider(121, 121..132) && is_app_slider(131, 121..132));
    for id in [2, 4, 100, 122, 132, 133] {
        assert!(!is_app_slider(id, 121..132), "{id}");
    }
}

#[cfg(test)]
#[test]
fn releasing_a_volume_slider_beeps_unless_the_output_is_muted() {
    // MB_OK = the "Default Beep" sound the Windows volume flyout plays.
    assert_eq!(volume_feedback_beep(false), Some(0));
    assert_eq!(volume_feedback_beep(true), None);
}

/// Flyout click ID of the first keyboard-layout row in Quick Settings (one per installed layout;
/// `GetKeyboardLayoutList` is read into a 16-entry buffer, so ids stay below `BASE + 16`).
const QUICK_KEYBOARD_ROW_BASE: u32 = 400;
/// Fork: Quick Settings volume wheel step (1%; upstream steps 5%).
const QUICK_SETTINGS_WHEEL_STEP: f32 = 0.01;

/// Slider ids of the Brightness flyout, one per session monitor slot.
pub(crate) const BRIGHTNESS_SLIDERS: RangeInclusive<u32> = 100..=115;

/// Odd ids in an app-mixer row range are its volume sliders (even ids mute).
fn is_app_slider(id: u32, rows: Range<u32>) -> bool {
    rows.contains(&id) && id % 2 == 1
}

/// State of one open Brightness flyout.
#[derive(Default)]
pub(crate) struct BrightnessSession {
    /// Monitor id bound to slider `BRIGHTNESS_SLIDERS.start() + index`.
    pub(crate) slots: Vec<String>,
    /// Slider under the wheel and its unspent wheel delta.
    wheel: (u32, i32),
}

impl BrightnessSession {
    fn monitor(&self, slider_id: u32) -> Option<&str> {
        let slot = slider_id.checked_sub(*BRIGHTNESS_SLIDERS.start())?;
        self.slots.get(slot as usize).map(String::as_str)
    }
}

/// Pre-dispatch routing for widget flyout clicks so unavailable or unconfigured
/// widgets skip unnecessary intermediate popups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WidgetFlyoutRoute {
    OpenFlyout,
    OpenSettings(&'static str),
    DirectScreenshot,
}

#[must_use]
pub(crate) fn resolve_widget_flyout_route(id: &str, settings: &DockSettings) -> WidgetFlyoutRoute {
    match canonical_widget_id(id) {
        "screenshot" => WidgetFlyoutRoute::DirectScreenshot,
        "social_youtube"
            if telemetry::normalize_social_handle(&settings.youtube_channel_id).is_none() =>
        {
            WidgetFlyoutRoute::OpenSettings("social_youtube")
        }
        "social_instagram"
            if telemetry::normalize_social_handle(&settings.social_instagram_handle).is_none() =>
        {
            WidgetFlyoutRoute::OpenSettings("social_instagram")
        }
        "social_x" if telemetry::normalize_social_handle(&settings.social_x_handle).is_none() => {
            WidgetFlyoutRoute::OpenSettings("social_x")
        }
        "twitch" if twitch_channels(settings).is_empty() => {
            WidgetFlyoutRoute::OpenSettings("twitch")
        }
        "kick" if kick_channels(settings).is_empty() => WidgetFlyoutRoute::OpenSettings("kick"),
        _ => WidgetFlyoutRoute::OpenFlyout,
    }
}

impl WidgetRuntime {
    /// Applies one Brightness flyout event. Releasing a slider keeps the flyout open.
    pub(crate) fn brightness_flyout_event(
        &mut self,
        session: &mut BrightnessSession,
        event: LiveEvent,
        settings: &mut DockSettings,
        is_dark: bool,
        settings_changed: &mut bool,
    ) -> LiveOutcome {
        match event {
            LiveEvent::Click(1) => {
                settings.set_brightness_unison(!settings.brightness_unison());
                self.tooltip_text = None;
                *settings_changed = true;
            }
            LiveEvent::Click(2) => self.refresh_brightness_forced(),
            LiveEvent::Click(3) => {
                pins::launch("ms-settings:display".to_owned());
                return LiveOutcome::Close;
            }
            LiveEvent::Slider { id, ratio } if BRIGHTNESS_SLIDERS.contains(&id) => {
                if let Some(monitor) = session.monitor(id) {
                    let level = (ratio.clamp(0.0, 1.0) * 100.0).round() as u8;
                    let _ = self.brightness.set_monitor_brightness(
                        monitor,
                        level,
                        settings.brightness_unison(),
                    );
                    self.tooltip_text = None;
                }
            }
            LiveEvent::SliderEnd { id } if BRIGHTNESS_SLIDERS.contains(&id) => {
                return LiveOutcome::KeepOpen;
            }
            LiveEvent::Wheel { id, delta, .. } if BRIGHTNESS_SLIDERS.contains(&id) => {
                if session.wheel.0 != id {
                    session.wheel = (id, 0);
                }
                let detents = wheel_detents(&mut session.wheel.1, i32::from(delta));
                if detents != 0
                    && let Some(monitor) = session.monitor(id)
                {
                    let step = i32::try_from(settings.brightness_wheel_step()).unwrap_or(5);
                    let _ = self.brightness.step_monitor_brightness(
                        monitor,
                        detents.saturating_mul(step).clamp(-100, 100) as i16,
                        settings.brightness_unison(),
                    );
                    self.tooltip_text = None;
                }
            }
            LiveEvent::Update => {}
            _ => return LiveOutcome::Close,
        }
        LiveOutcome::Update(self.build_brightness_spec(settings, is_dark, &mut session.slots))
    }
}

/// Flyout click ID of the first row in the Keyboard Layout widget flyout.
const KEYBOARD_ROW_BASE: u32 = 100;
/// How long a flyout row pick is shown as active before the live layout is read again; covers
/// the moment the target app needs to handle the posted `WM_INPUTLANGCHANGEREQUEST`.
const KEYBOARD_PICK_HOLD: std::time::Duration = std::time::Duration::from_secs(2);

/// Cached Wi-Fi/Bluetooth lists are reused for this long before a silent
/// background refresh. Reopening the picker inside the window is instant.
const QUICK_NETWORK_CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
struct QuickBluetoothRow {
    name: String,
    battery: Option<u8>,
    glyph: u16,
    device_type_key: &'static str,
    connected: bool,
}

const fn bluetooth_device_type_key(kind: telemetry::BluetoothDeviceKind) -> &'static str {
    match kind {
        telemetry::BluetoothDeviceKind::Headphones => "BluetoothTypeHeadphones",
        telemetry::BluetoothDeviceKind::Mouse => "BluetoothTypeMouse",
        telemetry::BluetoothDeviceKind::Keyboard => "BluetoothTypeKeyboard",
        telemetry::BluetoothDeviceKind::Speaker => "BluetoothTypeSpeaker",
        telemetry::BluetoothDeviceKind::Watch => "BluetoothTypeWatch",
        telemetry::BluetoothDeviceKind::Phone => "BluetoothTypePhone",
        telemetry::BluetoothDeviceKind::Gamepad => "BluetoothTypeGamepad",
        telemetry::BluetoothDeviceKind::Generic => "BluetoothTypeDevice",
    }
}

/// Resolve the visible session icons once per opening, outside the event loop.
fn load_mixer_icons(update: flyout::LiveUpdateHandle) {
    let _ = std::thread::Builder::new()
        .name("mixer-icons".to_owned())
        .spawn(move || {
            for session in media_ext::list_app_sessions().into_iter().take(6) {
                if update.is_closed() {
                    return;
                }
                if let Some(path) = session.exe_path {
                    let _ = opentaskbar_platform::icon_cache::extract_process_icon_cached(&path);
                }
            }
            update.notify();
        });
}

fn wifi_network_detail_label(network: &quick_network::WifiNetwork) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    if network.connected {
        parts.push(loc::t("QuickConnected"));
    }
    if let Some(band) = network.band {
        parts.push(band.label().to_owned());
    }
    match network.security.short_label() {
        Some(sec) => parts.push(sec.to_owned()),
        None => parts.push(loc::t("QuickWifiOpen")),
    }
    parts.join(" · ")
}

#[derive(Default)]
#[allow(clippy::struct_excessive_bools)] // distinct per-radio loading/scanned flags
struct QuickNetworkSnapshot {
    wifi: Vec<quick_network::WifiNetwork>,
    bluetooth: Vec<QuickBluetoothRow>,
    wifi_access_denied: bool,
    loading: bool,
    bluetooth_loading: bool,
    message: Option<String>,
    update: Option<flyout::LiveUpdateHandle>,
    scanned: bool,
    /// Currently expanded Wi-Fi row key (`ssid` or `"__hidden__"`).
    expanded_wifi: Option<String>,
    /// Currently expanded Bluetooth row name.
    expanded_bluetooth: Option<String>,
    /// SSID awaiting a password entry in the picker (secured-network click).
    wifi_password_target: Option<String>,
    /// Last committed password text for `wifi_password_target`; the inline
    /// Connect button connects with it (Enter/click-away only store it).
    wifi_password_value: String,
    /// Committed SSID text for a hidden-network prompt (empty-SSID target).
    wifi_hidden_ssid_value: String,
    refreshed: Option<Instant>,
    bluetooth_refreshed: Option<Instant>,
    /// Radio state when the cached list was produced; a toggle invalidates it.
    radios: (bool, bool),
}

fn quick_network_snapshot() -> &'static Mutex<QuickNetworkSnapshot> {
    static SNAPSHOT: OnceLock<Mutex<QuickNetworkSnapshot>> = OnceLock::new();
    SNAPSHOT.get_or_init(|| Mutex::new(QuickNetworkSnapshot::default()))
}

/// Pairs the WinRT paired-device list with the unified battery snapshot. Matching is
/// MAC-first: the peer's PnP instance and the battery row's stable id must resolve to
/// the same canonical `bt:<MAC12>` (surviving different friendly names), falling back
/// to an exact name match and then the cleaned-name substring heuristic. Only
/// verified-live rows show a battery; a stale or disconnected row (or an unknown
/// level) leaves `battery: None` — never a made-up `0`.
fn quick_bluetooth_rows(
    peers: Vec<quick_network::BluetoothPeer>,
    battery: &[telemetry::BluetoothBatteryDevice],
) -> Vec<QuickBluetoothRow> {
    peers
        .into_iter()
        .map(|peer| {
            let peer_bt = telemetry::canonical_bt_id(&peer.instance_id);
            let lower = peer.name.to_lowercase();
            let meta = peer_bt
                .as_deref()
                .and_then(|bt| {
                    battery.iter().find(|device| {
                        telemetry::canonical_bt_id(&device.id)
                            .is_some_and(|device_bt| device_bt.eq_ignore_ascii_case(bt))
                    })
                })
                .or_else(|| {
                    battery
                        .iter()
                        .find(|device| device.name.eq_ignore_ascii_case(&peer.name))
                })
                .or_else(|| {
                    battery.iter().find(|device| {
                        let name = device.name.to_lowercase();
                        !name.is_empty() && (name.contains(&lower) || lower.contains(&name))
                    })
                });
            let kind = meta.map_or_else(
                || telemetry::classify_bluetooth_device(&peer.name, &peer.instance_id),
                |device| device.kind,
            );
            let live_battery = meta
                .filter(|device| device.is_live())
                .map(|device| device.percent.min(100) as u8);
            QuickBluetoothRow {
                name: peer.name,
                battery: live_battery,
                glyph: kind.fluent_glyph_u16(),
                device_type_key: bluetooth_device_type_key(kind),
                connected: peer.connected || live_battery.is_some(),
            }
        })
        .collect()
}

static QUICK_NETWORK_SCANNING: AtomicBool = AtomicBool::new(false);
static QUICK_BLUETOOTH_SCANNING: AtomicBool = AtomicBool::new(false);

fn start_quick_network_scan(
    update: flyout::LiveUpdateHandle,
    wifi_on: bool,
    bluetooth_on: bool,
    bt_live_battery: Vec<telemetry::BluetoothBatteryDevice>,
) {
    // Wi-Fi and Bluetooth scans run on separate supervised threads: a hung
    // Bluetooth enumeration must not block the Wi-Fi list (or wedge the
    // scanning flag) forever.
    let (start_wifi, start_bluetooth, wifi_silent, bluetooth_silent) = {
        let mut state = quick_network_snapshot()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let radios_changed = state.radios != (wifi_on, bluetooth_on);
        // A denied scan is never reused: the user may have just granted location
        // access in Settings, and the next open must notice it at once.
        let wifi_stale = state.wifi_access_denied
            || state
                .refreshed
                .is_none_or(|at| at.elapsed() >= QUICK_NETWORK_CACHE_TTL);
        let bluetooth_stale = state
            .bluetooth_refreshed
            .is_none_or(|at| at.elapsed() >= QUICK_NETWORK_CACHE_TTL);
        state.update = Some(update);
        state.message = None;
        let start_wifi = radios_changed || wifi_stale;
        let start_bluetooth = radios_changed || bluetooth_stale;
        if start_wifi && (state.refreshed.is_none() || state.wifi_access_denied) {
            state.loading = true;
        }
        if start_bluetooth && state.bluetooth_refreshed.is_none() {
            state.bluetooth_loading = true;
        }
        (
            start_wifi,
            start_bluetooth,
            state.refreshed.is_some(),
            state.bluetooth_refreshed.is_some(),
        )
    };
    if start_wifi && !QUICK_NETWORK_SCANNING.swap(true, Ordering::SeqCst) {
        let spawned = std::thread::Builder::new()
            .name("opentaskbar-quick-network".to_owned())
            .spawn(move || {
                let scan = quick_network::scan_wifi();
                let (handle, changed) = {
                    let mut state = quick_network_snapshot()
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let changed = state.wifi != scan.networks
                        || state.wifi_access_denied
                            != (scan.access == quick_network::WifiAccess::Denied);
                    state.wifi = scan.networks;
                    state.wifi_access_denied = scan.access == quick_network::WifiAccess::Denied;
                    state.loading = false;
                    state.scanned = true;
                    state.refreshed = Some(Instant::now());
                    state.radios = (wifi_on, bluetooth_on);
                    (state.update.clone(), changed)
                };
                QUICK_NETWORK_SCANNING.store(false, Ordering::SeqCst);
                if let Some(update) = handle
                    && (changed || !wifi_silent)
                {
                    update.notify();
                }
            });
        if spawned.is_err() {
            QUICK_NETWORK_SCANNING.store(false, Ordering::SeqCst);
            let mut state = quick_network_snapshot()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.loading = false;
            if !wifi_silent {
                state.message = Some(loc::t("QuickUnavailable"));
            }
        }
    }
    if start_bluetooth && !QUICK_BLUETOOTH_SCANNING.swap(true, Ordering::SeqCst) {
        let spawned = std::thread::Builder::new()
            .name("opentaskbar-quick-bluetooth".to_owned())
            .spawn(move || {
                // Supervised scan: enumeration can hang inside WinRT (observed
                // on Windows 11, where the async status query never returns),
                // so the inner thread is abandoned on timeout instead of
                // wedging this flag (and the Wi-Fi list) forever. The shared
                // cancel flag also stops the abandoned thread's bounded WinRT
                // waits as soon as the supervision window expires.
                let (tx, rx) = std::sync::mpsc::channel();
                let cancel = Arc::new(AtomicBool::new(false));
                let worker_cancel = Arc::clone(&cancel);
                let inner = std::thread::Builder::new()
                    .name("opentaskbar-quick-bluetooth-scan".to_owned())
                    .spawn(move || {
                        let battery = telemetry::query_bluetooth_battery_unified(
                            &worker_cancel,
                            &bt_live_battery,
                        );
                        let rows = quick_bluetooth_rows(quick_network::bluetooth_peers(), &battery);
                        let _ = tx.send(rows);
                    });
                let rows = match inner {
                    Ok(_) => {
                        let rows = rx.recv_timeout(Duration::from_secs(12)).ok();
                        if rows.is_none() {
                            cancel.store(true, Ordering::SeqCst);
                        }
                        rows
                    }
                    Err(_) => None,
                };
                let (handle, changed) = {
                    let mut state = quick_network_snapshot()
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let changed = rows.as_ref().is_some_and(|rows| state.bluetooth != *rows);
                    if let Some(rows) = rows {
                        state.bluetooth = rows;
                    }
                    state.bluetooth_loading = false;
                    state.bluetooth_refreshed = Some(Instant::now());
                    state.radios = (wifi_on, bluetooth_on);
                    (state.update.clone(), changed)
                };
                QUICK_BLUETOOTH_SCANNING.store(false, Ordering::SeqCst);
                if let Some(update) = handle
                    && (changed || !bluetooth_silent)
                {
                    update.notify();
                }
            });
        if spawned.is_err() {
            QUICK_BLUETOOTH_SCANNING.store(false, Ordering::SeqCst);
            let mut state = quick_network_snapshot()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.bluetooth_loading = false;
        }
    }
}

fn start_quick_wifi_connect(
    ssid: String,
    password: Option<String>,
    hidden: bool,
    update: flyout::LiveUpdateHandle,
    wifi_on: bool,
    bluetooth_on: bool,
) {
    {
        let mut state = quick_network_snapshot()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.message = None;
        state.update = Some(update);
    }
    std::thread::Builder::new()
        .name("opentaskbar-quick-wifi".to_owned())
        .spawn(move || {
            let had_password = password.is_some();
            let retry_ssid = ssid.clone();
            let retry_password = password.clone();
            let connected = if hidden {
                quick_network::connect_wifi_hidden(&ssid, password.as_deref().unwrap_or(""))
            } else {
                quick_network::connect_wifi_with_password(&ssid, password.as_deref())
            };
            let update = if connected {
                let scan = quick_network::scan_wifi();
                let mut state = quick_network_snapshot()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                state.wifi = scan.networks;
                state.wifi_access_denied = scan.access == quick_network::WifiAccess::Denied;
                state.loading = false;
                state.scanned = true;
                state.refreshed = Some(Instant::now());
                state.radios = (wifi_on, bluetooth_on);
                state.update.take()
            } else {
                // Keep the cached list: opening the Windows network flyout must not
                // erase the row the user just clicked. A failed password attempt
                // stays in our picker so the user can retry the network.
                if !had_password {
                    pins::launch("ms-availablenetworks:".to_owned());
                }
                let mut state = quick_network_snapshot()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                state.loading = false;
                if had_password {
                    // Reopen the inline prompt under the same row for a retry.
                    state.wifi_password_target = Some(if hidden {
                        String::new()
                    } else {
                        retry_ssid.clone()
                    });
                    state.wifi_password_value = retry_password.clone().unwrap_or_default();
                    if hidden {
                        state.wifi_hidden_ssid_value = retry_ssid;
                    }
                }
                state.message = Some(loc::t(if had_password {
                    "QuickWiFiConnectFailed"
                } else {
                    "QuickChangeFailed"
                }));
                state.update.take()
            };
            if let Some(update) = update {
                update.notify();
            }
        })
        .ok();
}

fn start_quick_wifi_disconnect(
    update: flyout::LiveUpdateHandle,
    wifi_on: bool,
    bluetooth_on: bool,
) {
    {
        let mut state = quick_network_snapshot()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.message = None;
        state.expanded_wifi = None;
        state.update = Some(update);
    }
    std::thread::Builder::new()
        .name("opentaskbar-quick-wifi-disc".to_owned())
        .spawn(move || {
            let disconnected = quick_network::disconnect_wifi();
            let scan = quick_network::scan_wifi();
            let update = {
                let mut state = quick_network_snapshot()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                state.wifi = scan.networks;
                state.wifi_access_denied = scan.access == quick_network::WifiAccess::Denied;
                state.loading = false;
                state.scanned = true;
                state.refreshed = Some(Instant::now());
                state.radios = (wifi_on, bluetooth_on);
                if !disconnected {
                    state.message = Some(loc::t("QuickChangeFailed"));
                }
                state.update.take()
            };
            if let Some(update) = update {
                update.notify();
            }
        })
        .ok();
}

impl WidgetRuntime {
    fn build_quick_network_spec(
        &self,
        is_dark: bool,
        focus: NetworkPickerFocus,
        show_back: bool,
    ) -> FlyoutSpec {
        let state = quick_network_snapshot()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let wifi_focus = focus == NetworkPickerFocus::Wifi;
        let password_target = state.wifi_password_target.clone();
        let expanded_wifi = state.expanded_wifi.clone();
        let expanded_bt = state.expanded_bluetooth.clone();
        let pal = opentaskbar_design::active_palette(is_dark);
        let tone_rgb = if wifi_focus {
            pal.success
        } else {
            pal.widget_blue
        };
        let mut blocks = vec![FlyoutBlock::RadioHeader {
            back_id: show_back.then_some(10),
            glyph: if wifi_focus { 0xE701 } else { 0xE702 },
            glyph_color: tone_rgb,
            title: loc::t(if wifi_focus { "WiFi" } else { "Bluetooth" }),
            toggle_id: if wifi_focus { 1 } else { 2 },
            enabled: if wifi_focus {
                self.wifi_on
            } else {
                self.bluetooth_on
            },
            accent: tone_rgb,
        }];
        let mut location_button = false;
        if wifi_focus {
            if !self.wifi_on {
                blocks.push(FlyoutBlock::EmptyState {
                    glyph: 0xE701,
                    label: loc::t("QuickWifiOff"),
                    detail: None,
                });
            } else if state.loading && state.wifi.is_empty() {
                blocks.push(FlyoutBlock::Note(loc::t("QuickLoading")));
            } else if state.wifi.is_empty() {
                if state.wifi_access_denied {
                    blocks.push(FlyoutBlock::Note(loc::t("QuickWifiLocationRequired")));
                    location_button = true;
                } else {
                    blocks.push(FlyoutBlock::EmptyState {
                        glyph: 0xE701,
                        label: loc::t("QuickNoNetworks"),
                        detail: None,
                    });
                }
            } else {
                let connected_indices: Vec<usize> = state
                    .wifi
                    .iter()
                    .enumerate()
                    .filter_map(|(i, n)| n.connected.then_some(i))
                    .collect();
                let other_indices: Vec<usize> = state
                    .wifi
                    .iter()
                    .enumerate()
                    .filter_map(|(i, n)| (!n.connected).then_some(i))
                    .collect();
                for index in connected_indices {
                    let network = &state.wifi[index];
                    let row_key = network.ssid.as_str();
                    let is_expanded = expanded_wifi.as_deref() == Some(row_key);
                    blocks.push(FlyoutBlock::WifiNetworkRow {
                        id: 100 + index as u32,
                        ssid: network.ssid.clone(),
                        signal_bars: network.signal_bars,
                        secured: network.secured,
                        connected: true,
                        detail: Some(wifi_network_detail_label(network)),
                        expanded: is_expanded,
                    });
                    if is_expanded {
                        blocks.push(FlyoutBlock::Spacer(8.0));
                        blocks.push(FlyoutBlock::ButtonBar(vec![
                            FlyoutButton::new(304, loc::t("QuickCancel"), false),
                            FlyoutButton::new(305, loc::t("QuickDisconnect"), true)
                                .with_tone(super::team_a_panels::gallery_tones(is_dark).blue),
                        ]));
                    }
                }
                if !other_indices.is_empty() {
                    blocks.push(FlyoutBlock::Spacer(12.0));
                    blocks.push(FlyoutBlock::Note(loc::t("QuickAvailableNetworks")));
                    blocks.push(FlyoutBlock::Spacer(6.0));
                    let mut prompt_shown = false;
                    for index in other_indices {
                        let network = &state.wifi[index];
                        let row_key = network.ssid.as_str();
                        let is_expanded = expanded_wifi.as_deref() == Some(row_key)
                            || password_target.as_deref() == Some(row_key);
                        blocks.push(FlyoutBlock::WifiNetworkRow {
                            id: 100 + index as u32,
                            ssid: if network.hidden {
                                loc::t("QuickHiddenNetwork")
                            } else {
                                network.ssid.clone()
                            },
                            signal_bars: network.signal_bars,
                            secured: network.secured,
                            connected: false,
                            detail: Some(wifi_network_detail_label(network)),
                            expanded: is_expanded,
                        });
                        if !prompt_shown && is_expanded {
                            prompt_shown = true;
                            if network.hidden {
                                blocks.push(FlyoutBlock::TextInput {
                                    id: 401,
                                    label: loc::t("QuickWiFiSsidLabel"),
                                    value: state.wifi_hidden_ssid_value.clone(),
                                    numeric: false,
                                    password: false,
                                    min: 0.0,
                                    max: 0.0,
                                });
                            }
                            if network.hidden || network.secured {
                                blocks.push(FlyoutBlock::TextInput {
                                    id: 400,
                                    label: String::new(),
                                    value: state.wifi_password_value.clone(),
                                    numeric: false,
                                    password: true,
                                    min: 0.0,
                                    max: 0.0,
                                });
                            }
                            blocks.push(FlyoutBlock::Spacer(8.0));
                            blocks.push(FlyoutBlock::ButtonBar(vec![
                                FlyoutButton::new(304, loc::t("QuickCancel"), false),
                                FlyoutButton::new(303, loc::t("QuickWiFiConnect"), true)
                                    .with_tone(super::team_a_panels::gallery_tones(is_dark).blue),
                            ]));
                        }
                    }
                }
            }
        } else if !self.bluetooth_on {
            blocks.push(FlyoutBlock::EmptyState {
                glyph: 0xE702,
                label: loc::t("QuickBluetoothOff"),
                detail: None,
            });
        } else if state.bluetooth_loading && state.bluetooth.is_empty() {
            blocks.push(FlyoutBlock::Note(loc::t("QuickLoading")));
        } else if state.bluetooth.is_empty() {
            blocks.push(FlyoutBlock::EmptyState {
                glyph: 0xE702,
                label: loc::t("BluetoothNoDevices"),
                detail: None,
            });
        } else {
            let connected: Vec<(usize, &QuickBluetoothRow)> = state
                .bluetooth
                .iter()
                .enumerate()
                .filter(|(_, p)| p.connected)
                .collect();
            let paired: Vec<(usize, &QuickBluetoothRow)> = state
                .bluetooth
                .iter()
                .enumerate()
                .filter(|(_, p)| !p.connected)
                .collect();
            if !connected.is_empty() {
                blocks.push(FlyoutBlock::Note(loc::t("QuickBluetoothConnectedDevices")));
                blocks.push(FlyoutBlock::Spacer(7.0));
                for (index, peer) in connected {
                    let is_expanded = expanded_bt.as_deref() == Some(peer.name.as_str());
                    blocks.push(FlyoutBlock::BluetoothPeerRow {
                        id: 200 + index as u32,
                        name: peer.name.clone(),
                        battery: peer.battery,
                        glyph: peer.glyph,
                        device_type: Some(loc::t(peer.device_type_key)),
                        connected: true,
                        expanded: is_expanded,
                    });
                    if is_expanded {
                        blocks.push(FlyoutBlock::Spacer(8.0));
                        blocks.push(FlyoutBlock::ButtonBar(vec![
                            FlyoutButton::new(304, loc::t("QuickCancel"), false),
                            FlyoutButton::new(302, loc::t("QuickBluetoothSettings"), true)
                                .with_tone(super::team_a_panels::gallery_tones(is_dark).blue),
                        ]));
                    }
                }
            }
            if !paired.is_empty() {
                if !blocks.is_empty() {
                    blocks.push(FlyoutBlock::Spacer(9.0));
                }
                blocks.push(FlyoutBlock::Note(loc::t("BluetoothDevices")));
                blocks.push(FlyoutBlock::Spacer(7.0));
                for (index, peer) in paired {
                    let is_expanded = expanded_bt.as_deref() == Some(peer.name.as_str());
                    blocks.push(FlyoutBlock::BluetoothPeerRow {
                        id: 200 + index as u32,
                        name: peer.name.clone(),
                        battery: None,
                        glyph: peer.glyph,
                        device_type: Some(loc::t(peer.device_type_key)),
                        connected: false,
                        expanded: is_expanded,
                    });
                    if is_expanded {
                        blocks.push(FlyoutBlock::Spacer(8.0));
                        blocks.push(FlyoutBlock::ButtonBar(vec![
                            FlyoutButton::new(304, loc::t("QuickCancel"), false),
                            FlyoutButton::new(302, loc::t("QuickBluetoothSettings"), true)
                                .with_tone(super::team_a_panels::gallery_tones(is_dark).blue),
                        ]));
                    }
                }
            }
        }
        if let Some(message) = &state.message {
            blocks.push(FlyoutBlock::Note(message.clone()));
        }
        drop(state);
        if location_button {
            blocks.push(FlyoutBlock::Spacer(12.0));
            blocks.push(FlyoutBlock::FullWidthButton {
                id: 301,
                label: loc::t("QuickOpenLocationSettings"),
                primary: true,
            });
        } else if !wifi_focus && self.bluetooth_on {
            blocks.push(FlyoutBlock::Spacer(12.0));
            blocks.push(FlyoutBlock::FullWidthButton {
                id: 302,
                label: loc::t("QuickBluetoothAddDevice"),
                primary: false,
            });
        }
        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 380.0,
            blocks,
        }
    }

    pub(crate) fn keyboard_flyout_spec(
        &self,
        layouts: &[(isize, String, String)],
        is_dark: bool,
    ) -> FlyoutSpec {
        use opentaskbar_ui::flyout::{GalleryItem, GallerySurface};
        let gallery = crate::flyout_detail::gallery;
        let tones = crate::flyout_detail::gallery_tones(is_dark);
        let mut spec = crate::flyout_detail::gallery_spec(GallerySurface::Neutral, 360.0);
        spec.blocks.push(gallery(
            GalleryItem::Head {
                glyph: 0xe765,
                tone: tones.blue,
                title: loc::t("WidgetKeyboardLayout"),
                right: None,
                select: None,
            },
            16.0,
        ));
        if layouts.is_empty() {
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind: flyout::FlyoutStateKind::Empty,
                title: loc::t("KeyboardNoLayouts"),
                detail: None,
                action_id: None,
                action_label: None,
            });
        }
        let rows = self.keyboard_layout_rows(layouts, KEYBOARD_ROW_BASE);
        let count = rows.len();
        for (index, row) in rows.into_iter().enumerate() {
            if let FlyoutBlock::BadgeRow {
                id,
                code,
                title,
                active,
            } = row
            {
                spec.blocks.push(gallery(
                    GalleryItem::Button {
                        id,
                        label: format!("{code} · {title}"),
                        pressed: active,
                    },
                    if index + 1 == count { 0.0 } else { 9.0 },
                ));
            }
        }
        spec
    }

    /// One selectable row per installed keyboard layout, the active one highlighted.
    fn keyboard_layout_rows(
        &self,
        layouts: &[(isize, String, String)],
        id_base: u32,
    ) -> Vec<FlyoutBlock> {
        let picked = self
            .keyboard_pick
            .filter(|(_, at)| at.elapsed() < KEYBOARD_PICK_HOLD)
            .map(|(hkl, _)| hkl);
        let active_hkl = picked.unwrap_or_else(|| active_keyboard_hkl(self.keyboard_target_hwnd));
        let active_code = active_keyboard_code();
        layouts
            .iter()
            .enumerate()
            .map(|(i, (hkl, code, display))| FlyoutBlock::BadgeRow {
                id: id_base + i as u32,
                code: code.clone(),
                title: display.clone(),
                active: if active_hkl != 0 {
                    *hkl == active_hkl
                } else {
                    code == &active_code
                },
            })
            .collect()
    }

    /// Switches the remembered foreground app (or the system default) to `layouts[index]`.
    fn activate_keyboard_layout_choice(
        &mut self,
        layouts: &[(isize, String, String)],
        index: usize,
    ) {
        let Some((hkl, code, _)) = layouts.get(index) else {
            return;
        };
        if let Some(target) = self.keyboard_target_hwnd {
            telemetry::activate_keyboard_layout_for(target, *hkl);
        } else {
            telemetry::activate_keyboard_layout(*hkl);
        }
        self.keyboard_override = Some((code.clone(), Instant::now()));
        self.keyboard_pick = Some((*hkl, Instant::now()));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_widget_flyout_on_edge(
        &mut self,
        id: &str,
        owner_hwnd: usize,
        is_dark: bool,
        anchor_x: i32,
        anchor_y: i32,
        edge: flyout::FlyoutEdge,
        settings: &mut DockSettings,
    ) -> bool {
        self.open_widget_flyout_with_chip_refresh(
            id,
            owner_hwnd,
            is_dark,
            anchor_x,
            anchor_y,
            edge,
            settings,
            &mut |_| {},
            &mut |_| {},
        )
    }

    /// Like [`Self::open_widget_flyout_on_edge`]; live flyouts whose values the
    /// dock chip also shows pass each fresh chip spec to `refresh_chip`, because
    /// the dock cannot repaint while its flyout runs. Once a second the runtime
    /// also polls as the dock would and hands every chip's spec to
    /// `refresh_all`, so the rest of the dock keeps moving behind the flyout.
    #[allow(clippy::too_many_arguments)]
    pub fn open_widget_flyout_with_chip_refresh(
        &mut self,
        id: &str,
        owner_hwnd: usize,
        is_dark: bool,
        anchor_x: i32,
        anchor_y: i32,
        edge: flyout::FlyoutEdge,
        settings: &mut DockSettings,
        refresh_chip: &mut dyn FnMut(&WidgetChipSpec),
        refresh_all: &mut dyn FnMut(&crate::ChipSpecSource<'_>),
    ) -> bool {
        let background_id = id;
        let canonical = canonical_widget_id(id);
        match resolve_widget_flyout_route(canonical, settings) {
            WidgetFlyoutRoute::OpenSettings(widget_id) => {
                self.open_settings_for_widget(widget_id);
                return false;
            }
            WidgetFlyoutRoute::DirectScreenshot => {
                let _ = widget_screenshot::handle_screenshot_flyout_action(
                    widget_screenshot::SCREENSHOT_ACTION_INSTANT,
                );
                return false;
            }
            WidgetFlyoutRoute::OpenFlyout => {}
        }
        let has_flyout = matches!(
            id,
            "quicknetwork" | "quicknetworkwifi" | "quicknetworkbt" | "quickaudio"
        ) || widget_has_flyout(id)
            || (id == "media" && media_player_flyout_enabled(settings));
        if !has_flyout {
            return false;
        }
        let border = BorderStyle::from_widget_settings(is_dark, settings);
        let mut options = flyout::FlyoutOptions::default().with_edge(edge);
        if canonical_widget_id(id) == "brightness" && settings.brightness_wheel_enabled() {
            options =
                options.with_wheel_any_slider(settings.brightness_wheel_step() as f32 / 100.0);
        }
        // Both run the flyout modally on the dock thread; once a second they
        // let this runtime poll and repaint the dock chips (`refresh_all`).
        macro_rules! show_primary {
            ($spec:expr) => {{
                let spec: FlyoutSpec = $spec;
                flyout::with_background_tick(
                    &mut || self.background_refresh(background_id, settings, is_dark, refresh_all),
                    || {
                        flyout::show_primary_with_options(
                            owner_hwnd, is_dark, anchor_x, anchor_y, spec, border, options,
                        )
                    },
                )
            }};
        }
        macro_rules! show_live {
            ($wid:expr, $init:expr, $handler:expr) => {
                flyout::show_flyout_live_with_options(
                    $wid,
                    owner_hwnd,
                    is_dark,
                    anchor_x,
                    anchor_y,
                    $init,
                    border,
                    options.with_background_events(),
                    |ev| match ev {
                        LiveEvent::Background => {
                            self.background_refresh(background_id, settings, is_dark, refresh_all);
                            LiveOutcome::Unchanged
                        }
                        // A fresh handler per event: it borrows the runtime only
                        // while it runs, which leaves the arm above free to.
                        ev => ($handler)(ev),
                    },
                )
            };
        }
        let toggle_app_mute = |idx: usize| {
            if let Some(session) = media_ext::list_app_sessions().get(idx) {
                let _ = media_ext::set_app_mute(&session.session_id, !session.muted);
            }
        };
        let set_app_vol = |idx: usize, ratio: f32| {
            if let Some(session) = media_ext::list_app_sessions().get(idx) {
                let _ =
                    media_ext::set_app_volume(&session.session_id, (ratio * 100.0).round() as u32);
            }
        };

        if let Some(widget) = telemetry::DeveloperWidget::from_id(id) {
            let mut state = crate::developer::DeveloperFlyoutState::default();
            let init = crate::developer::flyout_with_state(widget, settings, state, is_dark);
            show_live!(id, init, |ev| match ev {
                LiveEvent::Click(action_id) => {
                    match crate::developer::handle_flyout_click(
                        widget, settings, &mut state, action_id,
                    ) {
                        crate::developer::DeveloperClickOutcome::OpenUrl(url) => {
                            pins::launch(url);
                            LiveOutcome::Close
                        }
                        crate::developer::DeveloperClickOutcome::RefreshFeed => {
                            crate::developer::request_refresh(widget);
                            LiveOutcome::Update(crate::developer::flyout_with_state(
                                widget, settings, state, is_dark,
                            ))
                        }
                        crate::developer::DeveloperClickOutcome::Refresh
                        | crate::developer::DeveloperClickOutcome::None => LiveOutcome::Update(
                            crate::developer::flyout_with_state(widget, settings, state, is_dark),
                        ),
                    }
                }
                _ => LiveOutcome::Update(crate::developer::flyout_with_state(
                    widget, settings, state, is_dark,
                )),
            });
            return false;
        }

        if custom_widgets::is_custom(id) {
            let init = custom_widgets::flyout(id).unwrap_or_else(|| FlyoutSpec {
                atmosphere: None,
                title: widget_name(id),
                subtitle: None,
                width_dips: 280.0,
                blocks: vec![FlyoutBlock::Note(loc::t("AiUsageStatusLoading"))],
            });
            show_live!(id, init.clone(), |ev| match ev {
                LiveEvent::Click(action_id) => {
                    custom_widgets::click_widget(id, action_id, settings);
                    LiveOutcome::Close
                }
                _ =>
                    LiveOutcome::Update(custom_widgets::flyout(id).unwrap_or_else(|| init.clone()),),
            });
            return false;
        }

        let raw_id = id;
        let id = canonical_widget_id(id);
        if matches!(id, "quicknotes" | "todo" | "filedrop" | "clipboardhistory")
            && let Ok(mut store) = self.local_widget_store.lock()
        {
            store.ensure_loaded();
        }

        // Full `AiUsageWidget.BuildFlyout` — spend / breakdown / reset / plan chip /
        // severity dot / refresh. Full detail is read from the shared AI fetch cache.
        if let Some(ai) = telemetry::ai_provider_meta(id) {
            // Kick off a full fetch when there is no cached payload yet; the live flyout
            // updates as soon as the background fetch lands (no `AiFullDetail::default()`).
            if self.ai_full_detail(ai.id).is_none() {
                self.refresh_ai_full(ai.id);
            }
            let build_ai_spec = |runtime: &WidgetRuntime, cfg: &DockSettings| {
                let snap = runtime
                    .ai_usage
                    .lock()
                    .ok()
                    .and_then(|g| g.providers.get(ai.id).cloned())
                    .unwrap_or_default();
                let detail = runtime.ai_flyout_detail(ai.id, &snap);
                ai_flyout::build_ai_flyout(ai.id, &snap, &detail, cfg, is_dark)
            };
            let init = build_ai_spec(self, settings);
            show_live!(ai.id, init, |event| match event {
                LiveEvent::Click(1) => {
                    pins::launch(ai.dashboard_url.to_owned());
                    LiveOutcome::Close
                }
                LiveEvent::Click(2) => {
                    self.renew_claude_session_on_click(ai.id);
                    telemetry::refresh_ai_provider(&self.ai_usage, ai.id, true);
                    LiveOutcome::Update(build_ai_spec(self, settings))
                }
                LiveEvent::Click(3) => {
                    self.refresh_ai_full(ai.id);
                    LiveOutcome::Update(build_ai_spec(self, settings))
                }
                LiveEvent::Update => LiveOutcome::Update(build_ai_spec(self, settings)),
                _ => LiveOutcome::Close,
            });
            return false;
        }

        if let Some(analytics) = telemetry::analytics_provider_meta(id) {
            let handle = flyout::LiveUpdateHandle::new();
            if let Ok(mut slot) = self.analytics_live_update.lock() {
                *slot = Some(handle.clone());
            }
            flyout::set_next_live_update_handle(Some(handle));
            let mut view = AnalyticsFlyoutView::default();
            self.refresh_analytics_period(analytics.id, view.period, settings, false);
            let init = self.build_analytics_spec_for(analytics.id, settings, view, is_dark);
            show_live!(analytics.id, init, |ev| match ev {
                LiveEvent::Click(1) => {
                    self.refresh_analytics_provider(analytics.id, settings, true);
                    self.refresh_analytics_period(analytics.id, view.period, settings, true);
                    LiveOutcome::Update(self.build_analytics_spec_for(
                        analytics.id,
                        settings,
                        view,
                        is_dark,
                    ))
                }
                LiveEvent::Click(action_id) if view.click(action_id) => {
                    self.refresh_analytics_period(analytics.id, view.period, settings, false);
                    LiveOutcome::Update(self.build_analytics_spec_for(
                        analytics.id,
                        settings,
                        view,
                        is_dark,
                    ))
                }
                LiveEvent::Click(2) => {
                    let url = telemetry::analytics_dashboard_url(analytics.id, settings);
                    if !url.is_empty() {
                        pins::launch(url);
                    }
                    LiveOutcome::Close
                }
                LiveEvent::Click(3) => {
                    self.open_settings_for_widget(analytics.id);
                    LiveOutcome::Close
                }
                _ => LiveOutcome::Update(self.build_analytics_spec_for(
                    analytics.id,
                    settings,
                    view,
                    is_dark
                )),
            });
            if let Ok(mut slot) = self.analytics_live_update.lock() {
                *slot = None;
            }
            return false;
        }

        match id {
            "quicknotes" => {
                let mut view = local_widgets::QuickNotesView::default();
                let init = if let Ok(store) = self.local_widget_store.lock() {
                    local_widgets::restore_note_draft(&store, &mut view);
                    local_widgets::quick_notes_spec(&store, &view, is_dark)
                } else {
                    FlyoutSpec {
                        atmosphere: None,
                        title: loc::t("WidgetQuickNotes"),
                        subtitle: None,
                        width_dips: 320.0,
                        blocks: vec![FlyoutBlock::Note(loc::t("LocalWidgetDataError"))],
                    }
                };
                show_live!("quicknotes", init.clone(), |ev| match ev {
                    LiveEvent::TextChange { id, text } => {
                        match id {
                            local_widgets::NOTE_TITLE_ID => {
                                view.title = text;
                                view.editor_text =
                                    local_widgets::join_note_text(&view.title, &view.body);
                                view.dirty = true;
                                view.message_key = None;
                            }
                            local_widgets::NOTE_BODY_ID => {
                                let saved_text =
                                    self.local_widget_store.lock().ok().and_then(|s| {
                                        let sel = view.selected_id?;
                                        s.data()?.notes().iter().find(|n| n.id == sel).map(|n| {
                                            local_widgets::join_note_text(&n.title, &n.body)
                                        })
                                    });
                                view.set_editor_text(text, saved_text.as_deref());
                            }
                            _ => {}
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Update => {
                        if view.dirty {
                            let saved = self
                                .local_widget_store
                                .lock()
                                .map_err(|_| {
                                    std::io::Error::other("local widget data lock poisoned")
                                })
                                .and_then(|mut store| {
                                    local_widgets::persist_note_draft(&mut store, &view)
                                });
                            if let Err(error) = saved {
                                view.message_key = Some(local_widgets::error_key(&error));
                            }
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_NEW_ID) => {
                        if view.dirty {
                            view.confirm_discard = true;
                            view.confirm_delete_id = None;
                            view.message_key = None;
                        } else {
                            view.selected_id = None;
                            view.creating = true;
                            view.title.clear();
                            view.body.clear();
                            view.editor_text.clear();
                            view.confirm_delete_id = None;
                            view.confirm_discard = false;
                            view.message_key = None;
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::TextCommit {
                        id: local_widgets::NOTE_TITLE_ID,
                        text,
                    } => {
                        view.title = text;
                        view.editor_text = local_widgets::join_note_text(&view.title, &view.body);
                        view.dirty = true;
                        view.message_key = None;
                        let saved = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                local_widgets::persist_note_draft(&mut store, &view)
                            });
                        if let Err(error) = saved {
                            view.message_key = Some(local_widgets::error_key(&error));
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::TextCommit {
                        id: local_widgets::NOTE_BODY_ID,
                        text,
                    } => {
                        let (title, body) = local_widgets::split_note_text(&text);
                        view.editor_text = text;
                        view.title = title;
                        view.body = body;
                        if !view.title.is_empty() {
                            let save_result = self
                                .local_widget_store
                                .lock()
                                .map_err(|_| {
                                    std::io::Error::other("local widget data lock poisoned")
                                })
                                .and_then(|mut store| {
                                    store.transact(|data| {
                                        let note_id = if let Some(note_id) = view.selected_id {
                                            data.update_note(
                                                note_id,
                                                view.title.clone(),
                                                view.body.clone(),
                                                local_widgets::current_unix_millis(),
                                            )?;
                                            note_id
                                        } else {
                                            data.add_note(
                                                view.title.clone(),
                                                view.body.clone(),
                                                local_widgets::current_unix_millis(),
                                            )?
                                        };
                                        data.clear_quick_note_draft();
                                        Ok(note_id)
                                    })
                                });
                            match save_result {
                                Ok(note_id) => {
                                    view.selected_id = Some(note_id);
                                    view.creating = false;
                                    view.dirty = false;
                                    view.editor_text =
                                        local_widgets::join_note_text(&view.title, &view.body);
                                    view.confirm_discard = false;
                                    view.confirm_delete_id = None;
                                    view.message_key = None;
                                }
                                Err(error) => {
                                    view.message_key = Some(local_widgets::error_key(&error));
                                }
                            }
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_SAVE_ID) => {
                        let (title, body) = local_widgets::split_note_text(&view.editor_text);
                        view.title = title;
                        view.body = body;
                        let save_result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                store.transact(|data| {
                                    let note_id = if let Some(note_id) = view.selected_id {
                                        data.update_note(
                                            note_id,
                                            view.title.clone(),
                                            view.body.clone(),
                                            local_widgets::current_unix_millis(),
                                        )?;
                                        note_id
                                    } else {
                                        data.add_note(
                                            view.title.clone(),
                                            view.body.clone(),
                                            local_widgets::current_unix_millis(),
                                        )?
                                    };
                                    data.clear_quick_note_draft();
                                    Ok(note_id)
                                })
                            });
                        match save_result {
                            Ok(note_id) => {
                                view.selected_id = Some(note_id);
                                view.creating = false;
                                view.dirty = false;
                                view.editor_text =
                                    local_widgets::join_note_text(&view.title, &view.body);
                                view.confirm_discard = false;
                                view.confirm_delete_id = None;
                                view.message_key = None;
                            }
                            Err(error) => view.message_key = Some(local_widgets::error_key(&error)),
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::NOTE_PIN_ROW_BASE
                            ..local_widgets::NOTE_PIN_ROW_BASE + 200)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::NOTE_PIN_ROW_BASE) as usize;
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                let target = store
                                    .data()
                                    .and_then(|data| {
                                        local_widgets::ordered_notes(data).get(index).copied()
                                    })
                                    .map(|note| (note.id, !note.pinned));
                                match target {
                                    Some((note_id, pin)) => {
                                        store.transact(|data| data.set_note_pinned(note_id, pin))
                                    }
                                    None => Ok(()),
                                }
                            });
                        if let Err(error) = result {
                            view.message_key = Some(local_widgets::error_key(&error));
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_PIN_ID) => {
                        let result = view.selected_id.map_or_else(
                            || Err(std::io::Error::other("no note selected")),
                            |note_id| {
                                self.local_widget_store
                                    .lock()
                                    .map_err(|_| {
                                        std::io::Error::other("local widget data lock poisoned")
                                    })
                                    .and_then(|mut store| {
                                        let pin = store
                                            .data()
                                            .and_then(|data| {
                                                data.notes().iter().find(|note| note.id == note_id)
                                            })
                                            .is_some_and(|note| !note.pinned);
                                        store.transact(|data| data.set_note_pinned(note_id, pin))
                                    })
                            },
                        );
                        if let Err(error) = result {
                            view.message_key = Some(local_widgets::error_key(&error));
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_DELETE_ID) => {
                        view.confirm_delete_id = view.selected_id;
                        view.confirm_discard = false;
                        view.message_key = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_CONFIRM_DELETE_ID) => {
                        let result = view.selected_id.map_or_else(
                            || Err(std::io::Error::other("no note selected")),
                            |note_id| {
                                self.local_widget_store
                                    .lock()
                                    .map_err(|_| {
                                        std::io::Error::other("local widget data lock poisoned")
                                    })
                                    .and_then(|mut store| {
                                        store.transact(|data| data.delete_note(note_id))
                                    })
                            },
                        );
                        match result {
                            Ok(()) => {
                                view = local_widgets::QuickNotesView::default();
                                if let Ok(store) = self.local_widget_store.lock()
                                    && let Some(note_id) = local_widgets::default_note_id(&store)
                                {
                                    local_widgets::select_note(&store, &mut view, note_id);
                                }
                            }
                            Err(error) => view.message_key = Some(local_widgets::error_key(&error)),
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_CANCEL_DELETE_ID) => {
                        view.confirm_delete_id = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_DISCARD_ID) => {
                        view.confirm_discard = true;
                        view.confirm_delete_id = None;
                        view.message_key = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_CONFIRM_DISCARD_ID) => {
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                store.transact(|data| {
                                    data.clear_quick_note_draft();
                                    Ok(())
                                })
                            });
                        match result {
                            Ok(()) => {
                                let selected_id = view.selected_id;
                                view = local_widgets::QuickNotesView::default();
                                if let Some(selected_id) = selected_id
                                    && let Ok(store) = self.local_widget_store.lock()
                                {
                                    local_widgets::select_note(&store, &mut view, selected_id);
                                }
                            }
                            Err(error) => view.message_key = Some(local_widgets::error_key(&error)),
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_CANCEL_DISCARD_ID) => {
                        view.confirm_discard = false;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::NOTE_ROW_BASE..local_widgets::NOTE_ROW_BASE + 200)
                            .contains(&id) =>
                    {
                        if view.dirty {
                            view.message_key = Some("QuickNotesDraftUnsaved");
                        } else if let Ok(store) = self.local_widget_store.lock() {
                            let index = (id - local_widgets::NOTE_ROW_BASE) as usize;
                            let note_id = store
                                .data()
                                .and_then(|data| {
                                    local_widgets::ordered_notes(data).get(index).copied()
                                })
                                .map(|note| note.id);
                            if let Some(note_id) = note_id {
                                local_widgets::select_note(&store, &mut view, note_id);
                            }
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::quick_notes_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::NOTE_RETRY_ID) => {
                        if let Ok(mut store) = self.local_widget_store.lock() {
                            store.retry();
                            local_widgets::restore_note_draft(&store, &mut view);
                            LiveOutcome::Update(local_widgets::quick_notes_spec(
                                &store, &view, is_dark,
                            ))
                        } else {
                            LiveOutcome::Update(init.clone())
                        }
                    }
                    _ => LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                        local_widgets::quick_notes_spec(&store, &view, is_dark)
                    } else {
                        init.clone()
                    }),
                });
            }
            "todo" => {
                let mut view = local_widgets::TodoView::default();
                let init = if let Ok(store) = self.local_widget_store.lock() {
                    view.selected_id = local_widgets::default_task_id(&store);
                    local_widgets::todo_spec(&store, &view, is_dark)
                } else {
                    FlyoutSpec {
                        atmosphere: None,
                        title: loc::t("WidgetTodo"),
                        subtitle: None,
                        width_dips: 320.0,
                        blocks: vec![FlyoutBlock::Note(loc::t("LocalWidgetDataError"))],
                    }
                };
                show_live!("todo", init.clone(), |ev| match ev {
                    LiveEvent::TextChange {
                        id: local_widgets::TASK_ADD_ID,
                        text,
                    } => {
                        view.draft_text = text;
                        view.message_key = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::TextCommit {
                        id: local_widgets::TASK_ADD_ID,
                        text,
                    } => {
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                store.transact(|data| {
                                    data.add_task(text, local_widgets::current_unix_millis())
                                })
                            });
                        match result {
                            Ok(task_id) => {
                                view.selected_id = Some(task_id);
                                view.draft_text.clear();
                                view.message_key = None;
                            }
                            Err(error) => view.message_key = Some(local_widgets::error_key(&error)),
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::TASK_ADD_BTN_ID) => {
                        let text = view.draft_text.clone();
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                store.transact(|data| {
                                    data.add_task(text, local_widgets::current_unix_millis())
                                })
                            });
                        match result {
                            Ok(task_id) => {
                                view.selected_id = Some(task_id);
                                view.draft_text.clear();
                                view.message_key = None;
                            }
                            Err(error) => view.message_key = Some(local_widgets::error_key(&error)),
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::TASK_TOGGLE_COMPLETED_ID) => {
                        view.show_completed = !view.show_completed;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::TASK_DELETE_ROW_BASE
                            ..local_widgets::TASK_DELETE_ROW_BASE + 500)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::TASK_DELETE_ROW_BASE) as usize;
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                let target = store
                                    .data()
                                    .and_then(|data| {
                                        local_widgets::ordered_tasks(data).get(index).copied()
                                    })
                                    .map(|task| task.id);
                                match target {
                                    Some(task_id) => {
                                        store.transact(|data| data.delete_task(task_id))
                                    }
                                    None => Ok(()),
                                }
                            });
                        if let Err(error) = result {
                            view.message_key = Some(local_widgets::error_key(&error));
                        } else {
                            view.message_key = None;
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::TASK_COMPLETE_ID) => {
                        let result = view.selected_id.map_or_else(
                            || Err(std::io::Error::other("no task selected")),
                            |task_id| {
                                self.local_widget_store
                                    .lock()
                                    .map_err(|_| {
                                        std::io::Error::other("local widget data lock poisoned")
                                    })
                                    .and_then(|mut store| {
                                        let completed = store
                                            .data()
                                            .and_then(|data| {
                                                data.tasks().iter().find(|task| task.id == task_id)
                                            })
                                            .is_some_and(|task| !task.completed);
                                        store.transact(|data| {
                                            data.set_task_completed(task_id, completed)
                                        })
                                    })
                            },
                        );
                        if let Err(error) = result {
                            view.message_key = Some(local_widgets::error_key(&error));
                        } else {
                            view.message_key = None;
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::TASK_DELETE_ID) => {
                        view.confirm_delete_id = view.selected_id;
                        view.message_key = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::TASK_CONFIRM_DELETE_ID) => {
                        let result = view.selected_id.map_or_else(
                            || Err(std::io::Error::other("no task selected")),
                            |task_id| {
                                self.local_widget_store
                                    .lock()
                                    .map_err(|_| {
                                        std::io::Error::other("local widget data lock poisoned")
                                    })
                                    .and_then(|mut store| {
                                        store.transact(|data| data.delete_task(task_id))
                                    })
                            },
                        );
                        match result {
                            Ok(()) => {
                                view.confirm_delete_id = None;
                                view.message_key = None;
                                if let Ok(store) = self.local_widget_store.lock() {
                                    view.selected_id = local_widgets::default_task_id(&store);
                                }
                            }
                            Err(error) => view.message_key = Some(local_widgets::error_key(&error)),
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::TASK_CANCEL_DELETE_ID) => {
                        view.confirm_delete_id = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::TASK_ROW_BASE..local_widgets::TASK_ROW_BASE + 500)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::TASK_ROW_BASE) as usize;
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                let target = store
                                    .data()
                                    .and_then(|data| {
                                        local_widgets::ordered_tasks(data).get(index).copied()
                                    })
                                    .map(|task| (task.id, !task.completed));
                                match target {
                                    Some((task_id, completed)) => {
                                        view.selected_id = Some(task_id);
                                        view.confirm_delete_id = None;
                                        store.transact(|data| {
                                            data.set_task_completed(task_id, completed)
                                        })
                                    }
                                    None => Ok(()),
                                }
                            });
                        if let Err(error) = result {
                            view.message_key = Some(local_widgets::error_key(&error));
                        } else {
                            view.message_key = None;
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::todo_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::TASK_RETRY_ID) => {
                        if let Ok(mut store) = self.local_widget_store.lock() {
                            store.retry();
                            view.selected_id = local_widgets::default_task_id(&store);
                            LiveOutcome::Update(local_widgets::todo_spec(&store, &view, is_dark))
                        } else {
                            LiveOutcome::Update(init.clone())
                        }
                    }
                    _ => LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                        local_widgets::todo_spec(&store, &view, is_dark)
                    } else {
                        init.clone()
                    }),
                });
            }
            "clipboardhistory" => {
                let mut settings_changed = false;
                let mut view = local_widgets::ClipboardHistoryView::default();
                let unavailable = || FlyoutSpec {
                    atmosphere: None,
                    title: loc::t("WidgetClipboard"),
                    subtitle: None,
                    width_dips: 440.0,
                    blocks: vec![FlyoutBlock::Note(loc::t("LocalWidgetDataError"))],
                };
                let init = if let Ok(mut store) = self.local_widget_store.lock() {
                    local_widgets::open_clipboard_history_spec(
                        &mut store,
                        &view,
                        settings.clipboard_history_enabled(),
                        settings.clipboard_retention_days(),
                        is_dark,
                    )
                } else {
                    unavailable()
                };
                let update = flyout::LiveUpdateHandle::new();
                flyout::set_next_live_update_handle(Some(update.clone()));
                let mut feedback_until = None;
                show_live!("clipboardhistory", init, |ev| match ev {
                    LiveEvent::Update => {
                        if feedback_until.is_some_and(|deadline| Instant::now() >= deadline) {
                            feedback_until = None;
                            view.copy_feedback = None;
                            view.message_key = None;
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::TextChange { id, text }
                        if id == local_widgets::CLIPBOARD_SEARCH_ID =>
                    {
                        view.search = text.chars().take(120).collect();
                        view.enlarged_image_id = None;
                        view.copy_feedback = None;
                        view.message_key = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::TextCommit { id, text }
                        if id == local_widgets::CLIPBOARD_SEARCH_ID =>
                    {
                        view.search = text.chars().take(120).collect();
                        view.enlarged_image_id = None;
                        view.copy_feedback = None;
                        view.message_key = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(local_widgets::CLIPBOARD_ENABLE_ID) => {
                        if !settings.clipboard_history_enabled() {
                            settings.set_clipboard_history_enabled(true);
                            settings_changed = true;
                        }
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(local_widgets::CLIPBOARD_CANCEL_CLEAR_ID)
                        if !settings.clipboard_history_enabled() =>
                        LiveOutcome::Close,
                    LiveEvent::Click(local_widgets::CLIPBOARD_CANCEL_CLEAR_ID) => {
                        view.confirm_clear = false;
                        view.message_key = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(local_widgets::CLIPBOARD_CLEAR_ID) => {
                        view.confirm_clear = true;
                        view.message_key = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(local_widgets::CLIPBOARD_CONFIRM_CLEAR_ID) => {
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                store.transact(|data| {
                                    data.clear_clipboard_history();
                                    Ok(())
                                })
                            });
                        if result.is_ok() {
                            view.clear_cache();
                        }
                        view.confirm_clear = false;
                        view.message_key = Some(if result.is_ok() {
                            "ClipboardCleared"
                        } else {
                            "LocalWidgetDataError"
                        });
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::CLIPBOARD_PIN_BASE
                            ..local_widgets::CLIPBOARD_PIN_BASE
                                + local_widgets::CLIPBOARD_ACTION_STRIDE)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::CLIPBOARD_PIN_BASE) as usize;
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                let (entry_id, _, pinned) = local_widgets::clipboard_text_entry_at(
                                    &store,
                                    index,
                                    &view.search,
                                )?;
                                store.transact(|data| {
                                    data.set_clipboard_entry_pinned(entry_id, !pinned)
                                })
                            });
                        view.message_key = result.is_err().then_some("LocalWidgetDataError");
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::CLIPBOARD_DELETE_BASE
                            ..local_widgets::CLIPBOARD_DELETE_BASE
                                + local_widgets::CLIPBOARD_ACTION_STRIDE)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::CLIPBOARD_DELETE_BASE) as usize;
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                let (entry_id, _, _) = local_widgets::clipboard_text_entry_at(
                                    &store,
                                    index,
                                    &view.search,
                                )?;
                                store.transact(|data| data.delete_clipboard_entry(entry_id))
                            });
                        view.message_key = result.is_err().then_some("LocalWidgetDataError");
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::CLIPBOARD_IMAGE_DELETE_BASE
                            ..local_widgets::CLIPBOARD_IMAGE_DELETE_BASE
                                + local_widgets::CLIPBOARD_ACTION_STRIDE)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::CLIPBOARD_IMAGE_DELETE_BASE) as usize;
                        let deleted_id = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                let (entry_id, _, _) = local_widgets::clipboard_image_entry_at(
                                    &store,
                                    index,
                                    &view.search,
                                )?;
                                store.transact(|data| data.delete_clipboard_entry(entry_id))?;
                                Ok(entry_id)
                            });
                        if let Ok(entry_id) = deleted_id {
                            view.evict_cached_image(entry_id);
                            view.message_key = None;
                        } else {
                            view.message_key = Some("LocalWidgetDataError");
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::CLIPBOARD_IMAGE_COPY_BASE
                            ..local_widgets::CLIPBOARD_IMAGE_COPY_BASE
                                + local_widgets::CLIPBOARD_ACTION_STRIDE)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::CLIPBOARD_IMAGE_COPY_BASE) as usize;
                        let clicked_id = self.local_widget_store.lock().ok().and_then(|store| {
                            local_widgets::clipboard_image_entry_at(&store, index, &view.search)
                                .ok()
                                .map(|(entry_id, _, _)| entry_id)
                        });
                        if let Some(entry_id) = clicked_id {
                            view.enlarged_image_id = if view.enlarged_image_id == Some(entry_id) {
                                None
                            } else {
                                Some(entry_id)
                            };
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(local_widgets::CLIPBOARD_ENLARGED_CLOSE_ID) => {
                        view.enlarged_image_id = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(local_widgets::CLIPBOARD_ENLARGED_COPY_ID) => {
                        let content = view.enlarged_image_id.and_then(|entry_id| {
                            self.local_widget_store.lock().ok().and_then(|store| {
                                local_widgets::clipboard_entry_by_id(&store, entry_id).ok()
                            })
                        });
                        let owner = owner_hwnd as _;
                        if content.is_some_and(|content| {
                            // SAFETY: `owner` is the live flyout window on this UI thread.
                            unsafe {
                                opentaskbar_platform::clipboard_history::write_clipboard_entry(
                                    owner, &content,
                                )
                            }
                        }) {
                            LiveOutcome::Close
                        } else {
                            view.message_key = Some("ErrorClipboardCopy");
                            LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                                local_widgets::clipboard_history_spec(
                                    &store,
                                    &view,
                                    settings.clipboard_history_enabled(),
                                    is_dark,
                                )
                            } else {
                                unavailable()
                            })
                        }
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::CLIPBOARD_OPEN_BASE
                            ..local_widgets::CLIPBOARD_OPEN_BASE
                                + local_widgets::CLIPBOARD_ACTION_STRIDE)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::CLIPBOARD_OPEN_BASE) as usize;
                        let target = self.local_widget_store.lock().ok().and_then(|store| {
                            let (_, content, _) =
                                local_widgets::clipboard_text_entry_at(&store, index, &view.search)
                                    .ok()?;
                            match content {
                                opentaskbar_core::local_widget_data::ClipboardEntryContent::Text(
                                    t,
                                ) => Some(t),
                                opentaskbar_core::local_widget_data::ClipboardEntryContent::PngBase64(_) => {
                                    None
                                }
                            }
                        });
                        if let Some(raw) = target {
                            let trimmed = raw.trim().trim_matches('"');
                            if trimmed.starts_with("https://")
                                || trimmed.starts_with("http://")
                                || std::fs::metadata(trimmed).is_ok()
                            {
                                pins::launch(trimmed.to_owned());
                                return LiveOutcome::Close;
                            }
                        }
                        LiveOutcome::KeepOpen
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::CLIPBOARD_COPY_BASE
                            ..local_widgets::CLIPBOARD_COPY_BASE
                                + local_widgets::CLIPBOARD_ACTION_STRIDE)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::CLIPBOARD_COPY_BASE) as usize;
                        let content = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|store| {
                                local_widgets::clipboard_text_entry_at(&store, index, &view.search)
                            });
                        let owner = owner_hwnd as _;
                        view.copy_feedback = content.ok().map(|(entry, content, _)| {
                            // SAFETY: the owner window is live on this thread.
                            let copied = unsafe {
                                opentaskbar_platform::clipboard_history::write_clipboard_entry(
                                    owner, &content,
                                )
                            };
                            (entry, copied)
                        });
                        view.message_key = view
                            .copy_feedback
                            .is_none()
                            .then_some("ClipboardCopyFailed");
                        let delay = Duration::from_millis(1800);
                        feedback_until = Some(Instant::now() + delay);
                        let notify = update.clone();
                        let _ = std::thread::Builder::new()
                            .name("clipboard-feedback".into())
                            .spawn(move || {
                                std::thread::sleep(delay);
                                notify.notify();
                            });
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::clipboard_history_spec(
                                &store,
                                &view,
                                settings.clipboard_history_enabled(),
                                is_dark,
                            )
                        } else {
                            unavailable()
                        })
                    }
                    LiveEvent::Click(local_widgets::CLIPBOARD_RETRY_ID) => {
                        if let Ok(mut store) = self.local_widget_store.lock() {
                            store.retry();
                            LiveOutcome::Update(local_widgets::open_clipboard_history_spec(
                                &mut store,
                                &view,
                                settings.clipboard_history_enabled(),
                                settings.clipboard_retention_days(),
                                is_dark,
                            ))
                        } else {
                            LiveOutcome::Update(unavailable())
                        }
                    }
                    _ => LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                        local_widgets::clipboard_history_spec(
                            &store,
                            &view,
                            settings.clipboard_history_enabled(),
                            is_dark,
                        )
                    } else {
                        unavailable()
                    }),
                });
                return Self::flyout_settings_changed("clipboardhistory", settings_changed);
            }
            "filedrop" => {
                let mut view = local_widgets::FileDropView::default();
                let init = if let Ok(store) = self.local_widget_store.lock() {
                    local_widgets::file_drop_spec(&store, &view, is_dark)
                } else {
                    FlyoutSpec {
                        atmosphere: None,
                        title: loc::t("WidgetFileDrop"),
                        subtitle: None,
                        width_dips: 320.0,
                        blocks: vec![FlyoutBlock::Note(loc::t("LocalWidgetDataError"))],
                    }
                };
                show_live!("filedrop", init.clone(), |ev| match ev {
                    LiveEvent::Click(local_widgets::FILE_DROP_ZONE_ID) => {
                        let paths = opentaskbar_platform::file_dialog::pick_files(owner_hwnd);
                        if !paths.is_empty() {
                            let result = self
                                .local_widget_store
                                .lock()
                                .map_err(|_| {
                                    std::io::Error::other("local widget data lock poisoned")
                                })
                                .and_then(|mut store| {
                                    local_widgets::add_file_drop_references(
                                        &mut store,
                                        &paths,
                                        settings.shelf_max_items(),
                                    )
                                });
                            view.message = match result {
                                Ok(summary) if summary.limit_reached => {
                                    Some(loc::t("FileDropLimitReached"))
                                }
                                Ok(summary) if summary.added > 0 => None,
                                Ok(summary) if summary.duplicates > 0 => {
                                    Some(loc::t("FileDropAlreadyPresent"))
                                }
                                Ok(_) => Some(loc::t("FileDropNothingToAdd")),
                                Err(error) => {
                                    Some(loc::t(local_widgets::file_drop_data_error_key(&error)))
                                }
                            };
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::file_drop_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::DropFiles {
                        id: local_widgets::FILE_DROP_ZONE_ID,
                        paths,
                    } => {
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                local_widgets::add_file_drop_references(
                                    &mut store,
                                    &paths,
                                    settings.shelf_max_items(),
                                )
                            });
                        view.message = match result {
                            Ok(summary) if summary.limit_reached => {
                                Some(loc::t("FileDropLimitReached"))
                            }
                            Ok(summary) if summary.added > 0 => None,
                            Ok(summary) if summary.duplicates > 0 => {
                                Some(loc::t("FileDropAlreadyPresent"))
                            }
                            Ok(_) => Some(loc::t("FileDropNothingToAdd")),
                            Err(error) => {
                                Some(loc::t(local_widgets::file_drop_data_error_key(&error)))
                            }
                        };
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::file_drop_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::FILE_DROP_CLEAR_ID) => {
                        if settings.shelf_confirm_clear() {
                            view.confirm_clear = true;
                            view.message = None;
                        } else {
                            let result = self
                                .local_widget_store
                                .lock()
                                .map_err(|_| {
                                    std::io::Error::other("local widget data lock poisoned")
                                })
                                .and_then(|mut store| {
                                    store.transact(|data| {
                                        data.clear_file_references();
                                        Ok(())
                                    })
                                });
                            view.message = result.map_or_else(
                                |error| Some(loc::t(local_widgets::error_key(&error))),
                                |()| Some(loc::t("FileDropCleared")),
                            );
                        }
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::file_drop_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::FILE_DROP_CONFIRM_CLEAR_ID) => {
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                store.transact(|data| {
                                    data.clear_file_references();
                                    Ok(())
                                })
                            });
                        view.confirm_clear = false;
                        view.message = result.map_or_else(
                            |error| Some(loc::t(local_widgets::error_key(&error))),
                            |()| Some(loc::t("FileDropCleared")),
                        );
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::file_drop_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::FILE_DROP_CANCEL_CLEAR_ID) => {
                        view.confirm_clear = false;
                        view.message = None;
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::file_drop_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(local_widgets::FILE_DROP_OPEN_FOLDER_ID) => {
                        let folder = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|store| local_widgets::file_drop_path_at(&store, 0))
                            .and_then(|path| {
                                let item_path = std::path::Path::new(&path);
                                let folder = match std::fs::metadata(item_path) {
                                    Ok(metadata) if metadata.is_dir() => item_path.to_path_buf(),
                                    Ok(_) => item_path
                                        .parent()
                                        .map(std::path::Path::to_path_buf)
                                        .ok_or_else(|| {
                                        std::io::Error::new(
                                            std::io::ErrorKind::NotFound,
                                            "file parent not found",
                                        )
                                    })?,
                                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                                        item_path
                                            .parent()
                                            .map(std::path::Path::to_path_buf)
                                            .ok_or(error)?
                                    }
                                    Err(error) => return Err(error),
                                };
                                if folder.try_exists()? {
                                    Ok(folder)
                                } else {
                                    Err(std::io::Error::new(
                                        std::io::ErrorKind::NotFound,
                                        "containing folder not found",
                                    ))
                                }
                            });
                        match folder {
                            Ok(path) => {
                                pins::launch_with_args(
                                    "explorer.exe".to_owned(),
                                    format!("\"{}\"", path.display()),
                                );
                                LiveOutcome::Close
                            }
                            Err(error) => {
                                view.message =
                                    Some(loc::t(local_widgets::file_drop_path_error_key(&error)));
                                LiveOutcome::Update(
                                    if let Ok(store) = self.local_widget_store.lock() {
                                        local_widgets::file_drop_spec(&store, &view, is_dark)
                                    } else {
                                        init.clone()
                                    },
                                )
                            }
                        }
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::FILE_DROP_REMOVE_BASE
                            ..local_widgets::FILE_DROP_REMOVE_BASE + 32)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::FILE_DROP_REMOVE_BASE) as usize;
                        let result = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|mut store| {
                                let file_id = store
                                    .data()
                                    .and_then(|data| {
                                        local_widgets::ordered_file_drop_entries(data)
                                            .get(index)
                                            .map(|entry| entry.id)
                                    })
                                    .ok_or_else(|| {
                                        std::io::Error::new(
                                            std::io::ErrorKind::NotFound,
                                            "file reference not found",
                                        )
                                    })?;
                                store.transact(|data| data.delete_file_reference(file_id))
                            });
                        view.message = result.map_or_else(
                            |error| Some(loc::t(local_widgets::error_key(&error))),
                            |()| None,
                        );
                        LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                            local_widgets::file_drop_spec(&store, &view, is_dark)
                        } else {
                            init.clone()
                        })
                    }
                    LiveEvent::Click(id)
                        if (local_widgets::FILE_DROP_ROW_BASE
                            ..local_widgets::FILE_DROP_ROW_BASE + 32)
                            .contains(&id) =>
                    {
                        let index = (id - local_widgets::FILE_DROP_ROW_BASE) as usize;
                        let path = self
                            .local_widget_store
                            .lock()
                            .map_err(|_| std::io::Error::other("local widget data lock poisoned"))
                            .and_then(|store| local_widgets::file_drop_path_at(&store, index));
                        match path.and_then(|path| std::fs::metadata(&path).map(|_| path)) {
                            Ok(path) => {
                                pins::launch(path);
                                LiveOutcome::Close
                            }
                            Err(error) => {
                                view.message =
                                    Some(loc::t(local_widgets::file_drop_path_error_key(&error)));
                                LiveOutcome::Update(
                                    if let Ok(store) = self.local_widget_store.lock() {
                                        local_widgets::file_drop_spec(&store, &view, is_dark)
                                    } else {
                                        init.clone()
                                    },
                                )
                            }
                        }
                    }
                    LiveEvent::Click(local_widgets::FILE_DROP_RETRY_ID) => {
                        if let Ok(mut store) = self.local_widget_store.lock() {
                            store.retry();
                            LiveOutcome::Update(local_widgets::file_drop_spec(
                                &store, &view, is_dark,
                            ))
                        } else {
                            LiveOutcome::Update(init.clone())
                        }
                    }
                    _ => LiveOutcome::Update(if let Ok(store) = self.local_widget_store.lock() {
                        local_widgets::file_drop_spec(&store, &view, is_dark)
                    } else {
                        init.clone()
                    }),
                });
            }
            // System stats flyout: tabbed CPU/GPU/RAM 60 s interactive chart and sortable process table.
            "stats" => {
                // Opening the flyout refreshes the top-process rows immediately and arms the
                // live handle so `stats_flyout_open` keeps the fast 2 s sweep while it is up
                // (the idle dock otherwise backs the background sweep off to 60 s).
                let live_handle = flyout::LiveUpdateHandle::new();
                if let Ok(mut slot) = self.stats_live_update.lock() {
                    *slot = Some(live_handle.clone());
                }
                flyout::set_next_live_update_handle(Some(live_handle));
                self.ensure_system_info_async();
                self.invalidate_top_processes();
                self.stats_list = StatsList::default();
                let init = self.build_stats_spec(settings, is_dark);
                show_live!("stats", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        pins::launch("taskmgr.exe".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(2) => {
                        pins::launch("perfmon.exe".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(3) => {
                        self.sample_stats(settings, Instant::now());
                        self.invalidate_top_processes();
                        LiveOutcome::Update(self.build_stats_spec(settings, is_dark))
                    }
                    LiveEvent::Click(id) if StatsList::from_click(id).is_some() => {
                        self.stats_list = StatsList::from_click(id).unwrap_or_default();
                        LiveOutcome::Update(self.build_stats_spec(settings, is_dark))
                    }
                    // WM_TIMER-driven LiveEvent::Update (WS-7) refreshes live values.
                    _ => {
                        let spec = self.live_spec("stats", settings, is_dark);
                        refresh_chip(&self.chip_spec("stats", settings, is_dark));
                        LiveOutcome::Update(spec)
                    }
                });
            }
            "prayer" => {
                let handle = flyout::LiveUpdateHandle::new();
                if let Ok(mut slot) = self.prayer_live_update.lock() {
                    *slot = Some(handle.clone());
                }
                flyout::set_next_live_update_handle(Some(handle));
                super::spec::PRAYER_REFRESH_PRESSED
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                let init = self.prayer_flyout_for(background_id, settings, is_dark);
                show_live!("prayer", init, |ev| match ev {
                    LiveEvent::Click(2) => {
                        self.open_settings_for_widget("prayer");
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(1) => {
                        super::spec::PRAYER_REFRESH_PRESSED
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                        self.request_prayer_manual_refresh_for(background_id, settings);
                        LiveOutcome::Update(self.prayer_flyout_for(
                            background_id,
                            settings,
                            is_dark,
                        ))
                    }
                    _ => LiveOutcome::Update(self.prayer_flyout_for(
                        background_id,
                        settings,
                        is_dark
                    )),
                });
                if let Ok(mut slot) = self.prayer_live_update.lock() {
                    *slot = None;
                }
            }
            "releases" => {
                use crate::releases_widget as rw;
                let repos = rw::release_repos(settings);
                let handle = flyout::LiveUpdateHandle::new();
                let listener: std::sync::Arc<dyn Fn() + Send + Sync> = {
                    let handle = handle.clone();
                    std::sync::Arc::new(move || handle.notify())
                };
                telemetry::subscribe_releases_updates(&listener);
                flyout::set_next_live_update_handle(Some(handle));
                // Badges show what was new when the flyout opened; opening it counts
                // as seeing them.
                let mut new_keys = telemetry::releases_unseen_keys();
                telemetry::mark_releases_seen();
                telemetry::refresh_releases(&repos, telemetry::RELEASES_OPEN_REFRESH);
                // An app may have been updated by its own launcher since.
                rw::probe_installed_versions(settings, Duration::from_secs(3));
                let (init, mut urls, mut scripts) = rw::releases_flyout(settings, &new_keys);
                show_live!("releases", init, |ev| match ev {
                    LiveEvent::Click(rw::RELEASES_REFRESH_ID) => {
                        telemetry::refresh_releases(&repos, telemetry::RELEASES_MANUAL_REFRESH);
                        let (spec, rows, row_scripts) = rw::releases_flyout(settings, &new_keys);
                        urls = rows;
                        scripts = row_scripts;
                        LiveOutcome::Update(spec)
                    }
                    LiveEvent::Click(rw::RELEASES_SETTINGS_ID) => {
                        self.open_settings_for_widget("releases");
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(id) if id >= rw::RELEASES_UPDATE_BASE => {
                        if let Some(Some(script)) =
                            scripts.get((id - rw::RELEASES_UPDATE_BASE) as usize)
                        {
                            rw::run_update_script(script);
                        }
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(id) if id >= rw::RELEASES_ROW_BASE => {
                        if let Some(url) = urls.get((id - rw::RELEASES_ROW_BASE) as usize) {
                            pins::launch(url.clone());
                        }
                        LiveOutcome::Close
                    }
                    LiveEvent::Update => {
                        // Releases found while the flyout is open are new too.
                        for key in telemetry::releases_unseen_keys() {
                            if !new_keys.contains(&key) {
                                new_keys.push(key);
                            }
                        }
                        telemetry::mark_releases_seen();
                        let (spec, rows, row_scripts) = rw::releases_flyout(settings, &new_keys);
                        urls = rows;
                        scripts = row_scripts;
                        LiveOutcome::Update(spec)
                    }
                    _ => LiveOutcome::Unchanged,
                });
            }
            "kick_loot" => {
                use crate::{kick_loot, twitch_drops};
                let handle = flyout::LiveUpdateHandle::new();
                let listener: std::sync::Arc<dyn Fn() + Send + Sync> = {
                    let handle = handle.clone();
                    std::sync::Arc::new(move || handle.notify())
                };
                kick_loot::subscribe(&listener);
                twitch_drops::subscribe(&listener);
                flyout::set_next_live_update_handle(Some(handle));
                // Opening the flyout reads the cases and campaigns when the last
                // read is a while ago.
                kick_loot::refresh(std::time::Duration::from_mins(5));
                twitch_drops::refresh(std::time::Duration::from_mins(10));
                // Right-click on a Twitch campaign: start, queue or hide its game.
                let menu_border = BorderStyle::from_menu_settings(is_dark, settings);
                let mut on_secondary = |id: u32| {
                    twitch_drops::twitch_drops_secondary(id, owner_hwnd, is_dark, menu_border)
                };
                let open_settings = self.open_settings_for_widget_cb.clone();
                let handler = |ev| match ev {
                    LiveEvent::Click(kick_loot::KICK_LOOT_REFRESH_ID) => {
                        kick_loot::refresh(std::time::Duration::from_secs(30));
                        LiveOutcome::Unchanged
                    }
                    LiveEvent::Click(kick_loot::KICK_LOOT_LOGIN_ID) => {
                        kick_loot::open_login();
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(kick_loot::KICK_LOOT_SETTINGS_ID) => {
                        if let Some(open) = &open_settings {
                            open(kick_loot::KICK_LOOT_ID);
                        }
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(
                        id
                        @ (kick_loot::KICK_LOOT_TAB_KICK_ID | kick_loot::KICK_LOOT_TAB_TWITCH_ID),
                    ) => {
                        kick_loot::show_twitch_tab(id == kick_loot::KICK_LOOT_TAB_TWITCH_ID);
                        LiveOutcome::Update(kick_loot::kick_loot_flyout(settings))
                    }
                    LiveEvent::Click(id) => match twitch_drops::twitch_drops_click(id) {
                        Some(true) => LiveOutcome::Close,
                        Some(false) => LiveOutcome::Update(kick_loot::kick_loot_flyout(settings)),
                        None => LiveOutcome::Unchanged,
                    },
                    LiveEvent::Update => LiveOutcome::Update(kick_loot::kick_loot_flyout(settings)),
                    _ => LiveOutcome::Unchanged,
                };
                flyout::show_flyout_interactive_live_with_options(
                    "kick_loot",
                    owner_hwnd,
                    is_dark,
                    anchor_x,
                    anchor_y,
                    kick_loot::kick_loot_flyout(settings),
                    Some(&mut on_secondary),
                    border,
                    options.with_background_events(),
                    &mut |ev| match ev {
                        LiveEvent::Background => {
                            self.background_refresh(background_id, settings, is_dark, refresh_all);
                            LiveOutcome::Unchanged
                        }
                        ev => handler(ev),
                    },
                );
            }
            "obs" => {
                use crate::obs_widget;
                telemetry::refresh_obs();
                obs_widget::OBS_STREAM_ARMED.store(false, std::sync::atomic::Ordering::Relaxed);
                let handle = flyout::LiveUpdateHandle::new();
                let listener: std::sync::Arc<dyn Fn() + Send + Sync> = {
                    let handle = handle.clone();
                    std::sync::Arc::new(move || handle.notify())
                };
                telemetry::subscribe_obs_updates(&listener);
                flyout::set_next_live_update_handle(Some(handle));
                show_live!("obs", obs_widget::obs_flyout(), |ev| match ev {
                    LiveEvent::Click(id) => {
                        if obs_widget::obs_click(id) {
                            LiveOutcome::Update(obs_widget::obs_flyout())
                        } else {
                            LiveOutcome::Unchanged
                        }
                    }
                    LiveEvent::Update => {
                        telemetry::refresh_obs();
                        LiveOutcome::Update(obs_widget::obs_flyout())
                    }
                    _ => LiveOutcome::Unchanged,
                });
            }
            "yt_studio" => {
                let live_handle = flyout::LiveUpdateHandle::new();
                flyout::set_next_live_update_handle(Some(live_handle.clone()));
                super::spec::YT_STUDIO_EXPANDED
                    .store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
                super::spec::YT_STUDIO_KICK_EXPANDED
                    .store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
                let init = self.yt_studio_flyout(settings);
                show_live!("yt_studio", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        let notify_handle = live_handle.clone();
                        telemetry::refresh_yt_studio(
                            &crate::yt_studio_kick_slug(settings),
                            true,
                            Some(Box::new(move || notify_handle.notify())),
                        );
                        LiveOutcome::Update(self.yt_studio_flyout(settings))
                    }
                    LiveEvent::Click(2) => {
                        self.open_settings_for_widget("yt_studio");
                        LiveOutcome::Close
                    }
                    // The YouTube / Kick tabs switch the page.
                    LiveEvent::Click(
                        id @ (super::spec::YT_STUDIO_TAB_YOUTUBE_ID
                        | super::spec::YT_STUDIO_TAB_KICK_ID),
                    ) => {
                        super::spec::YT_STUDIO_PAGE.store(
                            u8::from(id == super::spec::YT_STUDIO_TAB_KICK_ID),
                            std::sync::atomic::Ordering::Relaxed,
                        );
                        LiveOutcome::Update(self.yt_studio_flyout(settings))
                    }
                    // Kick broadcast rows expand in place unless the user prefers links.
                    LiveEvent::Click(id)
                        if (super::spec::YT_STUDIO_KICK_VOD_ID
                            ..super::spec::YT_STUDIO_KICK_VOD_OPEN_ID)
                            .contains(&id)
                            && !crate::setting_bool(
                                settings,
                                telemetry::YT_STUDIO_OPEN_LINKS_SETTING,
                                false,
                            ) =>
                    {
                        let idx = (id - super::spec::YT_STUDIO_KICK_VOD_ID) as usize;
                        let slot = &super::spec::YT_STUDIO_KICK_EXPANDED;
                        let now = slot.load(std::sync::atomic::Ordering::Relaxed);
                        slot.store(
                            if now == idx { usize::MAX } else { idx },
                            std::sync::atomic::Ordering::Relaxed,
                        );
                        LiveOutcome::Update(self.yt_studio_flyout(settings))
                    }
                    // Content type rows expand in place.
                    LiveEvent::Click(id)
                        if (super::spec::YT_STUDIO_TYPE_ID..super::spec::YT_STUDIO_TYPE_END_ID)
                            .contains(&id) =>
                    {
                        let idx = (id - super::spec::YT_STUDIO_TYPE_ID) as usize;
                        let slot = &super::spec::YT_STUDIO_EXPANDED;
                        let now = slot.load(std::sync::atomic::Ordering::Relaxed);
                        slot.store(
                            if now == idx { usize::MAX } else { idx },
                            std::sync::atomic::Ordering::Relaxed,
                        );
                        LiveOutcome::Update(self.yt_studio_flyout(settings))
                    }
                    LiveEvent::Click(id) => match self.yt_studio_link(id) {
                        Some(url) => {
                            pins::launch(url);
                            LiveOutcome::Close
                        }
                        None => LiveOutcome::Update(self.yt_studio_flyout(settings)),
                    },
                    _ => LiveOutcome::Update(self.yt_studio_flyout(settings)),
                });
            }
            "social_youtube" => {
                let live_handle = flyout::LiveUpdateHandle::new();
                flyout::set_next_live_update_handle(Some(live_handle.clone()));
                let init = self.social_youtube_flyout(settings);
                show_live!("social_youtube", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        let notify_handle = live_handle.clone();
                        telemetry::refresh_youtube_with_notify(
                            &self.social,
                            &settings.youtube_channel_id,
                            true,
                            Some(Box::new(move || notify_handle.notify())),
                        );
                        LiveOutcome::Update(self.social_youtube_flyout(settings))
                    }
                    LiveEvent::Click(2) => {
                        self.open_settings_for_widget("social_youtube");
                        LiveOutcome::Close
                    }
                    _ => LiveOutcome::Update(self.social_youtube_flyout(settings)),
                });
            }
            "social_twitch" | "social_kick" | "social_instagram" | "social_x" => {
                if let Some(platform) = telemetry::SocialFollowerPlatform::from_widget_id(id) {
                    let handle = match platform {
                        telemetry::SocialFollowerPlatform::Twitch => {
                            settings.social_twitch_handle.as_str()
                        }
                        telemetry::SocialFollowerPlatform::Kick => {
                            settings.social_kick_handle.as_str()
                        }
                        telemetry::SocialFollowerPlatform::Instagram => {
                            settings.social_instagram_handle.as_str()
                        }
                        telemetry::SocialFollowerPlatform::X => settings.social_x_handle.as_str(),
                        telemetry::SocialFollowerPlatform::YouTube => {
                            settings.youtube_channel_id.as_str()
                        }
                    };
                    let init = self.social_follower_flyout(platform, settings);
                    show_live!(platform.widget_id(), init, |ev| match ev {
                        LiveEvent::Click(1) => {
                            telemetry::refresh_social_follower(
                                &self.social,
                                platform,
                                handle,
                                true,
                            );
                            LiveOutcome::Update(self.social_follower_flyout(platform, settings))
                        }
                        LiveEvent::Click(2) => {
                            self.open_settings_for_widget(platform.widget_id());
                            LiveOutcome::Close
                        }
                        _ => LiveOutcome::Update(self.social_follower_flyout(platform, settings)),
                    });
                }
            }
            sticky_notes::WIDGET_ID => {
                let mut panel = sticky_notes::NotesPanel::default();
                let init = panel.spec(self.sticky_notes.book(), is_dark);
                show_live!(sticky_notes::WIDGET_ID, init, |ev| {
                    match ev {
                        LiveEvent::Click(id) => panel.click(id, &mut self.sticky_notes),
                        LiveEvent::TextCommit { text, .. } => {
                            panel.commit(&text, &mut self.sticky_notes);
                        }
                        LiveEvent::Reorder { group, from, to } => {
                            panel.reorder(group, from, to, &mut self.sticky_notes);
                        }
                        _ => {}
                    }
                    LiveOutcome::Update(panel.spec(self.sticky_notes.book(), is_dark))
                });
            }
            // Interactive Calendar flyout with Days/Months/Years drill-up + day notes & reminders
            "clock" => {
                let info = telemetry::local_clock_info();
                let (mut shown_y, mut shown_m) = (info.year, info.month);
                let mut selected: Option<(i32, u32, u32)> = Some((info.year, info.month, info.day));
                let mut view = flyout::CalendarView::Days;
                let mut panel = reminders::ReminderPanel::default();
                let init = self.calendar_spec(
                    (shown_y, shown_m),
                    selected,
                    view,
                    &mut panel,
                    settings,
                    is_dark,
                );
                show_live!("clock", init, |ev| {
                    match ev {
                        LiveEvent::Click(6) => {
                            let now = telemetry::local_clock_info();
                            shown_y = now.year;
                            shown_m = now.month;
                            selected = Some((now.year, now.month, now.day));
                            view = flyout::CalendarView::Days;
                            panel.reset();
                        }
                        LiveEvent::Click(btn @ (1..=5 | 100..=141)) => match btn {
                            1 => {
                                let step = match view {
                                    flyout::CalendarView::Days => 1,
                                    flyout::CalendarView::Months => 10,
                                    flyout::CalendarView::Years => 100,
                                };
                                shown_y = (shown_y - step).max(1970);
                            }
                            2 => match view {
                                flyout::CalendarView::Days => {
                                    if shown_m == 1 {
                                        shown_m = 12;
                                        shown_y = (shown_y - 1).max(1970);
                                    } else {
                                        shown_m -= 1;
                                    }
                                }
                                flyout::CalendarView::Months => {
                                    shown_y = (shown_y - 1).max(1970);
                                }
                                flyout::CalendarView::Years => {
                                    shown_y = (shown_y - 10).max(1970);
                                }
                            },
                            3 => match view {
                                flyout::CalendarView::Days => {
                                    view = flyout::CalendarView::Months;
                                }
                                flyout::CalendarView::Months => {
                                    view = flyout::CalendarView::Years;
                                }
                                flyout::CalendarView::Years => {
                                    let now = telemetry::local_clock_info();
                                    shown_y = now.year;
                                    shown_m = now.month;
                                    selected = Some((now.year, now.month, now.day));
                                    view = flyout::CalendarView::Days;
                                    panel.reset();
                                }
                            },
                            4 => match view {
                                flyout::CalendarView::Days => {
                                    if shown_m == 12 {
                                        shown_m = 1;
                                        shown_y = (shown_y + 1).min(2100);
                                    } else {
                                        shown_m += 1;
                                    }
                                }
                                flyout::CalendarView::Months => {
                                    shown_y = (shown_y + 1).min(2100);
                                }
                                flyout::CalendarView::Years => {
                                    shown_y = (shown_y + 10).min(2100);
                                }
                            },
                            5 => {
                                let step = match view {
                                    flyout::CalendarView::Days => 1,
                                    flyout::CalendarView::Months => 10,
                                    flyout::CalendarView::Years => 100,
                                };
                                shown_y = (shown_y + step).min(2100);
                            }
                            cell_id => {
                                let idx = (cell_id - 100) as i32;
                                match view {
                                    flyout::CalendarView::Days => {
                                        let picked = Self::calendar_cell_date(
                                            shown_y,
                                            shown_m,
                                            idx,
                                            telemetry::first_day_of_week(),
                                        );
                                        selected = Some(picked);
                                        shown_y = picked.0;
                                        shown_m = picked.1;
                                        panel.reset();
                                    }
                                    flyout::CalendarView::Months if (0..12).contains(&idx) => {
                                        shown_m = (idx + 1) as u32;
                                        view = flyout::CalendarView::Days;
                                    }
                                    flyout::CalendarView::Years if (0..12).contains(&idx) => {
                                        let decade_start = (shown_y / 10) * 10;
                                        shown_y = (decade_start - 1 + idx).clamp(1970, 2100);
                                        view = flyout::CalendarView::Months;
                                    }
                                    _ => {}
                                }
                            }
                        },
                        LiveEvent::Click(id) if reminders::owns(id) => {
                            if let Some(day) = selected {
                                let (now, _) = reminders::LocalMoment::now();
                                panel.click(id, day, &mut self.reminders, now);
                            }
                        }
                        LiveEvent::TextChange {
                            id: reminders::QUICK_NOTE_INPUT_ID,
                            text,
                        } => panel.set_quick_note_draft(text),
                        LiveEvent::TextCommit {
                            id: reminders::QUICK_NOTE_INPUT_ID,
                            text,
                        } => {
                            if let Some(day) = selected {
                                panel.submit_quick_note(day, &text, &mut self.reminders);
                            }
                        }
                        LiveEvent::TextCommit { id, text } => panel.commit(id, &text),
                        // Live tick: the header clock moves and a reminder may come due.
                        // The dock's own seconds timer waits while this flyout runs, so
                        // the dock clock is repainted from here.
                        _ => {
                            self.tick_timers(settings);
                            self.show_due_reminders(settings);
                            refresh_chip(&self.chip_spec("clock", settings, is_dark));
                        }
                    }
                    LiveOutcome::Update(self.calendar_spec(
                        (shown_y, shown_m),
                        selected,
                        view,
                        &mut panel,
                        settings,
                        is_dark,
                    ))
                });
            }
            // Multi-monitor Brightness flyout (Monitorian-style per-monitor sliders + Unison toggle)
            "brightness" => {
                let mut settings_changed = false;
                let live_handle = flyout::LiveUpdateHandle::new();
                if let Ok(mut slot) = self.brightness_live_update.lock() {
                    *slot = Some(live_handle.clone());
                }
                flyout::set_next_live_update_handle(Some(live_handle));
                let snap = self.brightness.snapshot();
                if !snap.initialized
                    || self
                        .last_brightness_poll
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
                {
                    self.last_brightness_poll = Some(Instant::now());
                    self.brightness
                        .refresh_async(false, Some(self.brightness_live_notify_cb()));
                }
                let mut session = BrightnessSession::default();
                let init = self.build_brightness_spec(settings, is_dark, &mut session.slots);
                show_live!("brightness", init, |ev| self.brightness_flyout_event(
                    &mut session,
                    ev,
                    settings,
                    is_dark,
                    &mut settings_changed,
                ));
                if let Ok(mut slot) = self.brightness_live_update.lock() {
                    *slot = None;
                }
                return Self::flyout_settings_changed("brightness", settings_changed);
            }
            // Exact `AudioWidget.PopulateFlyout` (live interactive Output + Input mixer!)
            "audio" => {
                let mut picker = None;
                let update = flyout::LiveUpdateHandle::new();
                flyout::set_next_live_update_handle(Some(update.clone()));
                load_mixer_icons(update);
                let init = self.build_audio_mixer_spec(is_dark);
                let audio_options = options.with_wheel_any_slider(0.05).with_background_events();
                flyout::show_flyout_live_with_options(
                    "audio",
                    owner_hwnd,
                    is_dark,
                    anchor_x,
                    anchor_y,
                    init,
                    border,
                    audio_options,
                    |ev| match ev {
                        LiveEvent::Update => LiveOutcome::Update(
                            self.build_audio_mixer_spec_with_picker(is_dark, picker),
                        ),
                        LiveEvent::Background => {
                            self.background_refresh(background_id, settings, is_dark, refresh_all);
                            LiveOutcome::Unchanged
                        }
                        LiveEvent::Click(1) => {
                            toggle_audio_mute();
                            (self.audio_vol, self.audio_muted) = get_audio_state();
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        LiveEvent::Slider { id: 2, ratio } => {
                            set_audio_volume((ratio * 100.0).round() as u32);
                            (self.audio_vol, self.audio_muted) = get_audio_state();
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        LiveEvent::SliderEnd { id: 2 } => {
                            play_volume_feedback();
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        LiveEvent::Click(3) => {
                            telemetry::toggle_mic_mute();
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        LiveEvent::Slider { id: 4, ratio } => {
                            telemetry::set_mic_volume((ratio * 100.0).round() as u32);
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        LiveEvent::Wheel { id, step, delta } => {
                            if id == 2 {
                                let (volume, _) = get_audio_state();
                                if let Some(next) = opentaskbar_ui::flyout::wheel_next_ratio(
                                    volume as f32 / 100.0,
                                    step,
                                    delta,
                                ) {
                                    set_audio_volume((next * 100.0).round() as u32);
                                    (self.audio_vol, self.audio_muted) = get_audio_state();
                                }
                            } else if id == 4 {
                                if let Some((volume, _)) = telemetry::get_mic_state()
                                    && let Some(next) = opentaskbar_ui::flyout::wheel_next_ratio(
                                        volume as f32 / 100.0,
                                        step,
                                        delta,
                                    )
                                {
                                    telemetry::set_mic_volume((next * 100.0).round() as u32);
                                }
                            } else if is_app_slider(id, 101..200) {
                                let idx = ((id - 101) / 2) as usize;
                                if let Some(session) = media_ext::list_app_sessions().get(idx)
                                    && let Some(next) = opentaskbar_ui::flyout::wheel_next_ratio(
                                        session.volume as f32 / 100.0,
                                        step,
                                        delta,
                                    )
                                {
                                    set_app_vol(idx, next);
                                }
                            }
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        LiveEvent::Click(id @ (6 | 7)) => {
                            let input = id == 7;
                            picker = if picker == Some(input) {
                                None
                            } else {
                                Some(input)
                            };
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        LiveEvent::Click(5) => {
                            pins::launch("ms-settings:sound".to_owned());
                            LiveOutcome::Close
                        }
                        // Per-app mixers from diagnostics (ids 100..199).
                        LiveEvent::Click(id) if (100..200).contains(&id) && id % 2 == 0 => {
                            toggle_app_mute(((id - 100) / 2) as usize);
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        LiveEvent::Slider { id, ratio } if is_app_slider(id, 101..200) => {
                            set_app_vol(((id - 101) / 2) as usize, ratio);
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        LiveEvent::SliderEnd { id } if id == 4 || is_app_slider(id, 101..200) => {
                            LiveOutcome::KeepOpen
                        }
                        // C4 `platform::core_audio::set_default_device` — output (200..=299) & input (300..=399).
                        LiveEvent::Click(id @ 200..=399) => {
                            let (devices, base) = if id < 300 {
                                (audio_output_devices(), 200)
                            } else {
                                (audio_input_devices(), 300)
                            };
                            if let Some((device_id, _)) = devices.get((id - base) as usize) {
                                opentaskbar_platform::core_audio::set_default_device(device_id);
                            }
                            picker = None;
                            LiveOutcome::Update(
                                self.build_audio_mixer_spec_with_picker(is_dark, picker),
                            )
                        }
                        _ => LiveOutcome::Close,
                    },
                );
                (self.audio_vol, self.audio_muted) = get_audio_state();
            }
            // Tokenless Twitch Live: live and offline channel rows open the channel in the browser.
            "twitch" => {
                let (spec, row_logins) = self.twitch_flyout_with_logins(settings);
                match show_primary!(spec) {
                    Some(1) => {
                        telemetry::refresh_twitch(&self.twitch, &twitch_channels(settings), true);
                    }
                    Some(2) => self.open_settings_for_widget("twitch"),
                    Some(id @ 100..=199) => {
                        if let Some(login) = row_logins.get((id - 100) as usize) {
                            pins::launch(format!("https://twitch.tv/{login}"));
                        }
                    }
                    _ => {}
                }
            }
            // Zero-login Kick widget: both live and offline channel rows open kick.com/{slug}.
            "kick" => {
                let handle = flyout::LiveUpdateHandle::new();
                if let Ok(mut slot) = self.kick_live_update.lock() {
                    *slot = Some(handle.clone());
                }
                flyout::set_next_live_update_handle(Some(handle.clone()));
                let channels = kick_channels(settings);
                if !channels.is_empty() {
                    let notify = handle.clone();
                    telemetry::refresh_kick_with_notify(
                        &self.kick,
                        &channels,
                        false,
                        Some(move || notify.notify()),
                    );
                }
                let (init, mut row_slugs) = self.kick_flyout_with_logins(settings, is_dark);
                show_live!("kick", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        let notify = handle.clone();
                        telemetry::refresh_kick_with_notify(
                            &self.kick,
                            &kick_channels(settings),
                            true,
                            Some(move || notify.notify()),
                        );
                        let (spec, slugs) = self.kick_flyout_with_logins(settings, is_dark);
                        row_slugs = slugs;
                        LiveOutcome::Update(spec)
                    }
                    LiveEvent::Click(2) => {
                        self.open_settings_for_widget("kick");
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(id @ 100..=199) => {
                        if let Some(slug) = row_slugs.get((id - 100) as usize) {
                            pins::launch(format!("https://kick.com/{slug}"));
                        }
                        LiveOutcome::Close
                    }
                    _ => {
                        let (spec, slugs) = self.kick_flyout_with_logins(settings, is_dark);
                        row_slugs = slugs;
                        LiveOutcome::Update(spec)
                    }
                });
                if let Ok(mut slot) = self.kick_live_update.lock() {
                    *slot = None;
                }
            }
            // Live Weather flyout: in-place refresh + open-only precipitation atmosphere cues.
            "weather" => {
                let init = Self::weather_spec(
                    &self.weather_snapshot_for_widget(background_id, settings),
                    settings,
                    is_dark,
                );
                show_live!("weather", init, |event| match event {
                    LiveEvent::Click(1) => {
                        let city = settings
                            .weather_city_for_widget(background_id)
                            .unwrap_or_default();
                        let place = if city.eq_ignore_ascii_case(settings.weather_city.trim()) {
                            settings.weather_place.as_ref()
                        } else {
                            None
                        };
                        telemetry::refresh_weather(
                            &self.weather_cache_for_widget(background_id, settings),
                            &city,
                            place,
                            true,
                        );
                        self.weather_retry_at =
                            Some(Instant::now() + std::time::Duration::from_secs(30 * 60));
                        LiveOutcome::Update(Self::weather_spec(
                            &self.weather_snapshot_for_widget(background_id, settings),
                            settings,
                            is_dark,
                        ))
                    }
                    LiveEvent::Update => LiveOutcome::Update(Self::weather_spec(
                        &self.weather_snapshot_for_widget(background_id, settings),
                        settings,
                        is_dark,
                    )),
                    _ => LiveOutcome::Close,
                });
            }
            "currency" => {
                let mut amount_text = "1".to_owned();
                let init = Self::currency_spec_with_converter(
                    &self.currency_widget_display(background_id, settings),
                    is_dark,
                    &amount_text,
                );
                show_live!("currency", init, |event| match event {
                    LiveEvent::Click(CURRENCY_ACTION_REFRESH) => {
                        self.refresh_currency_pairs(settings, true);
                        LiveOutcome::Update(Self::currency_spec_with_converter(
                            &self.currency_widget_display(background_id, settings),
                            is_dark,
                            &amount_text,
                        ))
                    }
                    LiveEvent::TextCommit {
                        id: CURRENCY_INPUT_AMOUNT,
                        text,
                    }
                    | LiveEvent::TextChange {
                        id: CURRENCY_INPUT_AMOUNT,
                        text,
                    } => {
                        amount_text = text;
                        LiveOutcome::Update(Self::currency_spec_with_converter(
                            &self.currency_widget_display(background_id, settings),
                            is_dark,
                            &amount_text,
                        ))
                    }
                    LiveEvent::Update => LiveOutcome::Update(Self::currency_spec_with_converter(
                        &self.currency_widget_display(background_id, settings),
                        is_dark,
                        &amount_text,
                    )),
                    _ => LiveOutcome::Close,
                });
            }
            "crypto" => {
                let mut selected_symbol = settings.crypto_symbol_for_widget(background_id);
                let mut settings_changed = false;
                let init = Self::crypto_spec_with_period(
                    &crypto_display_for_symbol_from_shared(
                        &self.crypto,
                        selected_symbol.as_deref(),
                        settings,
                        true,
                    ),
                    is_dark,
                    settings.crypto_period_hours(),
                );
                let cache = Arc::clone(&self.crypto);
                show_live!("crypto", init, |event| match event {
                    LiveEvent::Click(CRYPTO_ACTION_REFRESH) => {
                        telemetry::refresh_crypto(
                            &cache,
                            &settings.crypto_watchlist(),
                            &settings.crypto_quote(),
                            settings.crypto_refresh_minutes(),
                            settings.crypto_period_hours(),
                            true,
                            crate::island_quotes::island_quote_enabled(settings, "crypto"),
                        );
                        LiveOutcome::Update(Self::crypto_spec_with_period(
                            &crypto_display_for_symbol_from_shared(
                                &cache,
                                selected_symbol.as_deref(),
                                settings,
                                true,
                            ),
                            is_dark,
                            settings.crypto_period_hours(),
                        ))
                    }
                    LiveEvent::Click(action_id @ 10..=12) => {
                        let hours = match action_id {
                            10 => 1,
                            12 => 168,
                            _ => 24,
                        };
                        if settings.crypto_period_hours() != hours {
                            settings.set_crypto_period_hours(hours);
                            settings_changed = true;
                        }
                        telemetry::refresh_crypto(
                            &cache,
                            &settings.crypto_watchlist(),
                            &settings.crypto_quote(),
                            settings.crypto_refresh_minutes(),
                            hours,
                            true,
                            crate::island_quotes::island_quote_enabled(settings, "crypto"),
                        );
                        LiveOutcome::Update(Self::crypto_spec_with_period(
                            &crypto_display_for_symbol_from_shared(
                                &cache,
                                selected_symbol.as_deref(),
                                settings,
                                true,
                            ),
                            is_dark,
                            hours,
                        ))
                    }
                    LiveEvent::Click(action_id)
                        if (CRYPTO_ROW_ID_BASE..CRYPTO_PIN_ID_BASE).contains(&action_id) =>
                    {
                        let idx = (action_id - CRYPTO_ROW_ID_BASE) as usize;
                        if let Some(symbol) = settings.crypto_watchlist().get(idx).cloned() {
                            selected_symbol = Some(symbol);
                        }
                        LiveOutcome::Update(Self::crypto_spec_with_period(
                            &crypto_display_for_symbol_from_shared(
                                &cache,
                                selected_symbol.as_deref(),
                                settings,
                                true,
                            ),
                            is_dark,
                            settings.crypto_period_hours(),
                        ))
                    }
                    LiveEvent::Click(action_id) if action_id >= CRYPTO_PIN_ID_BASE => {
                        let idx = (action_id - CRYPTO_PIN_ID_BASE) as usize;
                        if let Some(symbol) = settings.crypto_watchlist().get(idx).cloned() {
                            if settings.crypto_pinned_symbol().as_deref() != Some(symbol.as_str()) {
                                settings.set_crypto_pinned(&symbol);
                                settings_changed = true;
                            }
                            selected_symbol = Some(symbol);
                        }
                        LiveOutcome::Update(Self::crypto_spec_with_period(
                            &crypto_display_for_symbol_from_shared(
                                &cache,
                                selected_symbol.as_deref(),
                                settings,
                                true,
                            ),
                            is_dark,
                            settings.crypto_period_hours(),
                        ))
                    }
                    LiveEvent::Update => LiveOutcome::Update(Self::crypto_spec_with_period(
                        &crypto_display_for_symbol_from_shared(
                            &cache,
                            selected_symbol.as_deref(),
                            settings,
                            true,
                        ),
                        is_dark,
                        settings.crypto_period_hours(),
                    )),
                    _ => LiveOutcome::Close,
                });
                return Self::flyout_settings_changed("crypto", settings_changed);
            }
            "stockmarket" => {
                let symbol = settings
                    .stock_market_symbol_for_widget(background_id)
                    .unwrap_or_else(|| settings.stock_market_symbol());
                let cache = self.stock_market_cache_for(background_id);
                let display = self.stock_market_widget_display(background_id, settings, true);
                let mut show_candles = false;
                let init = Self::stock_market_spec_with_mode(&display, is_dark, show_candles);
                let mut settings_changed = false;
                show_live!("stockmarket", init, |event| match event {
                    LiveEvent::Click(action_id @ 10..=13) => {
                        let period = match action_id {
                            10 => opentaskbar_core::settings::StockMarketPeriod::Day,
                            11 => opentaskbar_core::settings::StockMarketPeriod::Week,
                            12 => opentaskbar_core::settings::StockMarketPeriod::Month,
                            _ => opentaskbar_core::settings::StockMarketPeriod::Year,
                        };
                        if settings.stock_market_period() != period {
                            settings.set_stock_market_period(period);
                            settings_changed = true;
                        }
                        telemetry::refresh_stock_market(
                            &cache,
                            &symbol,
                            &settings.stock_market_exchange(),
                            settings.stock_market_credential_revision(),
                            settings.stock_market_refresh_minutes(),
                            period,
                            true,
                            false,
                        );
                        LiveOutcome::Update(Self::stock_market_spec_with_mode(
                            &self.stock_market_widget_display(background_id, settings, true),
                            is_dark,
                            show_candles,
                        ))
                    }
                    LiveEvent::Click(14) => {
                        show_candles = !show_candles;
                        LiveOutcome::Update(Self::stock_market_spec_with_mode(
                            &self.stock_market_widget_display(background_id, settings, true),
                            is_dark,
                            show_candles,
                        ))
                    }
                    LiveEvent::Click(2) => {
                        self.open_settings_for_widget("stockmarket");
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(1) => {
                        let period = settings.stock_market_period();
                        telemetry::refresh_stock_market(
                            &cache,
                            &symbol,
                            &settings.stock_market_exchange(),
                            settings.stock_market_credential_revision(),
                            settings.stock_market_refresh_minutes(),
                            period,
                            true,
                            false,
                        );
                        LiveOutcome::Update(Self::stock_market_spec_with_mode(
                            &self.stock_market_widget_display(background_id, settings, true),
                            is_dark,
                            show_candles,
                        ))
                    }
                    LiveEvent::Update => LiveOutcome::Update(Self::stock_market_spec_with_mode(
                        &self.stock_market_widget_display(background_id, settings, true),
                        is_dark,
                        show_candles,
                    )),
                    _ => LiveOutcome::Update(Self::stock_market_spec_with_mode(
                        &self.stock_market_widget_display(background_id, settings, true),
                        is_dark,
                        show_candles,
                    )),
                });
                return Self::flyout_settings_changed("stockmarket", settings_changed);
            }
            "gitstatus" => {
                let init = self.git_status_spec(
                    &self.git_status_display_for_id(raw_id),
                    settings,
                    is_dark,
                );
                let cache = self
                    .git_status_cache_for_id(raw_id)
                    .unwrap_or_else(|| Arc::clone(&self.git_status));
                let instance_path = Self::git_status_path_for_id(settings, raw_id);
                show_live!("gitstatus", init, |event| match event {
                    LiveEvent::Click(1) => {
                        if !instance_path.is_empty() {
                            pins::launch(instance_path.clone());
                        }
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(2) => {
                        // Flyout refresh targets this chip's repository only.
                        telemetry::refresh_git_status(
                            &cache,
                            &instance_path,
                            settings.git_status_refresh_seconds(),
                            true,
                        );
                        LiveOutcome::Update(self.git_status_spec(
                            &git_status_display_from_shared(&cache),
                            settings,
                            is_dark,
                        ))
                    }
                    LiveEvent::Update => LiveOutcome::Update(self.git_status_spec(
                        &git_status_display_from_shared(&cache),
                        settings,
                        is_dark,
                    )),
                    _ => LiveOutcome::Close,
                });
            }
            "githubactivity" => {
                let init = self.github_activity_spec(
                    &self.github_activity_display_for_id(raw_id),
                    settings,
                    is_dark,
                );
                let cache = self
                    .github_activity_cache_for_id(raw_id)
                    .unwrap_or_else(|| Arc::clone(&self.github_activity));
                let instance_username = match github_activity_instance_index(raw_id) {
                    Some(index @ 1..) => settings
                        .github_activity_extra_usernames()
                        .get(index - 1)
                        .cloned(),
                    _ => None,
                };
                show_live!("githubactivity", init, |event| match event {
                    LiveEvent::Click(1) => {
                        if let Some(username) = &instance_username {
                            pins::launch(format!("https://github.com/{username}"));
                        } else if let Some(repository) =
                            opentaskbar_core::settings::normalized_github_repository(
                                &settings.github_activity_repository(),
                            )
                        {
                            pins::launch(format!("https://github.com/{repository}"));
                        }
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(id @ 100..115) => {
                        let display = github_activity_display_from_shared(&cache);
                        if let Some(url) = display.item_url_for_flyout_id(id)
                            && telemetry::is_safe_github_html_url(url)
                        {
                            pins::launch(url.to_owned());
                        }
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(2) => {
                        // Flyout refresh targets this chip's user only.
                        if let Some(username) = &instance_username {
                            telemetry::refresh_github_activity_user(
                                &cache,
                                username,
                                settings.github_activity_credential_revision(),
                                settings.github_activity_refresh_minutes(),
                                true,
                            );
                        } else {
                            telemetry::refresh_github_activity(
                                &cache,
                                &settings.github_activity_repositories(),
                                settings.github_activity_credential_revision(),
                                settings.github_activity_refresh_minutes(),
                                true,
                            );
                        }
                        LiveOutcome::Update(self.github_activity_spec(
                            &github_activity_display_from_shared(&cache),
                            settings,
                            is_dark,
                        ))
                    }
                    LiveEvent::Update => LiveOutcome::Update(self.github_activity_spec(
                        &github_activity_display_from_shared(&cache),
                        settings,
                        is_dark,
                    )),
                    _ => LiveOutcome::Close,
                });
            }
            "email" => {
                let mut expanded_index: Option<usize> = None;
                let init = self.email_activity_spec_with_expanded(
                    id,
                    &email_activity_display_from_shared(&self.email_activity),
                    settings,
                    is_dark,
                    expanded_index,
                );
                let cache = Arc::clone(&self.email_activity);
                show_live!("email", init, |event| match event {
                    LiveEvent::Click(1) => {
                        let display = email_activity_display_from_shared(&cache);
                        let account = email::email_account_for_page(&display, id);
                        if settings.email_client_id().is_empty()
                            && settings.google_email_client_id().is_empty()
                        {
                            self.open_settings_for_widget("email");
                        } else if let Some(account) = account {
                            let gmail_index = display
                                .accounts
                                .iter()
                                .take_while(|a| !std::ptr::eq(*a, account))
                                .filter(|a| a.provider == telemetry::EmailProvider::Gmail)
                                .count();
                            pins::launch(telemetry::email_inbox_url_for_account(
                                account.provider,
                                &account.address,
                                gmail_index,
                            ));
                        } else {
                            pins::launch("https://outlook.office.com/mail/inbox".to_owned());
                        }
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(2) => {
                        telemetry::refresh_email_activity(
                            &cache,
                            &settings.email_client_id(),
                            &settings.google_email_client_id(),
                            settings.email_credential_revision(),
                            settings.email_refresh_minutes(),
                            true,
                        );
                        LiveOutcome::Update(self.email_activity_spec_with_expanded(
                            id,
                            &email_activity_display_from_shared(&cache),
                            settings,
                            is_dark,
                            expanded_index,
                        ))
                    }
                    LiveEvent::Click(row_id) if row_id >= EMAIL_ROW_ID_BASE => {
                        let idx = (row_id - EMAIL_ROW_ID_BASE) as usize;
                        expanded_index = if expanded_index == Some(idx) {
                            None
                        } else {
                            Some(idx)
                        };
                        LiveOutcome::Update(self.email_activity_spec_with_expanded(
                            id,
                            &email_activity_display_from_shared(&cache),
                            settings,
                            is_dark,
                            expanded_index,
                        ))
                    }
                    LiveEvent::Update =>
                        LiveOutcome::Update(self.email_activity_spec_with_expanded(
                            id,
                            &email_activity_display_from_shared(&cache),
                            settings,
                            is_dark,
                            expanded_index,
                        )),
                    _ => LiveOutcome::Close,
                });
            }
            // `NetSpeedWidget`: live 2-column download/upload area sparklines and connection row.
            "netspeed" => {
                let build = |runtime: &Self| runtime.build_netspeed_gallery_spec(is_dark);
                let init = build(self);
                show_live!("netspeed", init, |ev| match ev {
                    LiveEvent::Update => {
                        // The widget tick waits while this flyout is open.
                        self.sample_net_speed();
                        refresh_chip(&self.chip_spec("netspeed", settings, is_dark));
                        LiveOutcome::Update(build(self))
                    }
                    _ => LiveOutcome::KeepOpen,
                });
                return false;
            }
            // `StorageWidget` expanded drives flyout with inline safe Disk Cleanup workflow.
            "storage" => {
                let drives = self.poll_snapshot.fixed_drives().to_vec();
                let letters: Vec<char> = drives.iter().map(|d| d.letter).collect();
                let live_handle = flyout::LiveUpdateHandle::new();
                flyout::set_next_live_update_handle(Some(live_handle.clone()));
                let shared = Arc::new(Mutex::new(StorageFlyoutState::new(drives)));
                if !letters.is_empty() {
                    spawn_drive_media_probe(Arc::clone(&shared), letters, live_handle.clone());
                }
                let init = {
                    let guard = shared
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    build_storage_gallery_spec(&guard, is_dark)
                };
                show_live!("storage", init, |ev| match ev {
                    LiveEvent::Click(click_id) => {
                        let (effect, next_spec) = {
                            let mut guard = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            let effect = apply_storage_click(&mut guard, click_id);
                            let spec = build_storage_gallery_spec(&guard, is_dark);
                            drop(guard);
                            (effect, spec)
                        };
                        match effect {
                            StorageEffect::None => LiveOutcome::Update(next_spec),
                            StorageEffect::OpenDrive(letter) => {
                                pins::launch(format!("{letter}:\\"));
                                LiveOutcome::Close
                            }
                            StorageEffect::ScanDrive(letter) => {
                                spawn_drive_cleanup_scan(
                                    Arc::clone(&shared),
                                    letter,
                                    live_handle.clone(),
                                );
                                LiveOutcome::Update(next_spec)
                            }
                            StorageEffect::CleanDrive(letter, kinds) => {
                                spawn_drive_cleanup_execute(
                                    Arc::clone(&shared),
                                    letter,
                                    kinds,
                                    live_handle.clone(),
                                );
                                LiveOutcome::Update(next_spec)
                            }
                        }
                    }
                    LiveEvent::Update => {
                        let guard = shared
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        LiveOutcome::Update(build_storage_gallery_spec(&guard, is_dark))
                    }
                    _ => LiveOutcome::KeepOpen,
                });
                return false;
            }
            // Keyboard layout switcher (`GalleryHeader` + selectable `BadgeRow` list with active checkmark)
            "keyboard" => {
                let layouts = telemetry::installed_keyboard_layouts();
                let spec = self.keyboard_flyout_spec(&layouts, is_dark);
                if let Some(act) = show_primary!(spec)
                    && act >= KEYBOARD_ROW_BASE
                {
                    self.activate_keyboard_layout_choice(
                        &layouts,
                        (act - KEYBOARD_ROW_BASE) as usize,
                    );
                }
            }
            "dayprogress" | "weekprogress" | "monthprogress" | "yearprogress" => {
                let init = Self::build_period_progress_spec(id, is_dark);
                show_live!(id, init, |_ev| LiveOutcome::Update(
                    Self::build_period_progress_spec(id, is_dark)
                ));
            }
            // `FocusWidget.BuildFocusFlyout` — Break phase + session number + pulse.
            "awake" => {
                self.tick_timers(settings);
                let mut settings_changed = false;
                let mut menu_open = false;
                let build = |runtime: &Self, settings: &DockSettings, menu_open: bool| {
                    awake::build_awake_flyout(
                        &runtime.awake.snapshot(settings, Instant::now()),
                        menu_open,
                        is_dark,
                    )
                };
                let init = build(self, settings, menu_open);
                show_live!("awake", init, |ev| {
                    self.tick_timers(settings);
                    let now = Instant::now();
                    match ev {
                        LiveEvent::Click(awake::AWAKE_ACTION_TOGGLE) => {
                            menu_open = false;
                            self.awake.toggle(settings, now);
                        }
                        LiveEvent::Click(awake::AWAKE_ACTION_SELECT) => {
                            menu_open = !menu_open;
                        }
                        LiveEvent::Click(
                            id @ (awake::AWAKE_ACTION_KEEP_DISPLAY
                            | awake::AWAKE_ACTION_SYSTEM_ONLY),
                        ) => {
                            let keep = id == awake::AWAKE_ACTION_KEEP_DISPLAY;
                            if settings.awake_keep_display != keep {
                                settings.awake_keep_display = keep;
                                settings_changed = true;
                                // Apply the new scope to a running session right away.
                                let _ = self.awake.tick(settings, now);
                            }
                        }
                        LiveEvent::Click(id) => {
                            if let Some(minutes) = awake::preset_for_action(id) {
                                menu_open = false;
                                // The picked duration is also the middle-click default.
                                if settings.awake_default_minutes != minutes {
                                    settings.awake_default_minutes = minutes;
                                    settings_changed = true;
                                }
                                let snapshot = self.awake.snapshot(settings, now);
                                if snapshot.mood.is_active() {
                                    self.awake
                                        .activate(minutes, settings.awake_keep_display, now);
                                }
                            }
                        }
                        _ => {}
                    }
                    self.tooltip_text = None;
                    LiveOutcome::Update(build(self, settings, menu_open))
                });
                return Self::flyout_settings_changed("awake", settings_changed);
            }
            "focus" => {
                self.tick_timers(settings);
                self.focus.with_mut(|s| s.sync_from_settings(settings));
                self.sync_focus_mirrors();
                let build = |runtime: &Self| {
                    focus_break::build_focus_flyout(&runtime.focus.snapshot(), is_dark)
                };
                let init = build(self);
                show_live!("focus", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        self.tick_timers(settings);
                        self.focus.with_mut(|s| {
                            if !s.duration_invalid {
                                s.toggle();
                            }
                        });
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::Click(2) => {
                        self.tick_timers(settings);
                        self.focus.with_mut(|s| s.reset_current_mode());
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::Click(4) => {
                        self.tick_timers(settings);
                        let event = self.focus.with_mut(|s| {
                            s.skip_phase();
                            FocusEvent::PhaseEnded(s.phase)
                        });
                        if matches!(event, Some(FocusEvent::PhaseEnded(_))) {
                            play_break_chime();
                        }
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::Click(
                        tab @ (focus_break::FOCUS_TAB_FOCUS_ID
                        | focus_break::FOCUS_TAB_SHORT_BREAK_ID
                        | focus_break::FOCUS_TAB_LONG_BREAK_ID),
                    ) => {
                        self.tick_timers(settings);
                        let mode = (tab - focus_break::FOCUS_TAB_FOCUS_ID) as usize;
                        self.focus.with_mut(|s| {
                            if !s.running {
                                s.select_mode(mode);
                            }
                        });
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::TextChange {
                        id: focus_break::FOCUS_DURATION_INPUT_ID,
                        text,
                    }
                    | LiveEvent::TextCommit {
                        id: focus_break::FOCUS_DURATION_INPUT_ID,
                        text,
                    } => {
                        self.tick_timers(settings);
                        self.focus.with_mut(|s| {
                            if !s.running {
                                s.apply_duration_input(&text);
                            }
                        });
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::Click(mins @ (15 | 25 | 50)) => {
                        self.tick_timers(settings);
                        self.focus
                            .with_mut(|s| s.set_focus_minutes(u64::from(mins)));
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::Update => {
                        self.tick_timers(settings);
                        LiveOutcome::Update(build(self))
                    }
                    _ => LiveOutcome::Update(build(self)),
                });
            }
            // Exact `TimedWidgetPanel.xaml` Stopwatch (live Lap / Start / Pause / Reset)
            "stopwatch" => {
                self.tick_timers(settings);
                let init = self.build_stopwatch_spec(is_dark);
                show_live!("stopwatch", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        self.tick_timers(settings);
                        self.stopwatch_running = !self.stopwatch_running;
                        LiveOutcome::Update(self.build_stopwatch_spec(is_dark))
                    }
                    LiveEvent::Click(2) => {
                        self.tick_timers(settings);
                        if self.stopwatch_running
                            || self.stopwatch_secs > 0
                            || self.stopwatch_cs > 0
                        {
                            self.stopwatch_running = false;
                            self.stopwatch_secs = 0;
                            self.stopwatch_cs = 0;
                            self.stopwatch_debt_secs = 0.0;
                            self.stopwatch_laps.clear();
                        }
                        LiveOutcome::Update(self.build_stopwatch_spec(is_dark))
                    }
                    LiveEvent::Click(3) => {
                        self.tick_timers(settings);
                        if self.stopwatch_running {
                            let cur = self.stopwatch_secs.saturating_mul(100)
                                + u64::from(self.stopwatch_cs);
                            let prev = self
                                .stopwatch_laps
                                .last()
                                .map_or(0, |&(s, cs)| s.saturating_mul(100) + u64::from(cs));
                            if cur > prev {
                                self.stopwatch_laps
                                    .push((self.stopwatch_secs, self.stopwatch_cs));
                            }
                        }
                        LiveOutcome::Update(self.build_stopwatch_spec(is_dark))
                    }
                    LiveEvent::Update => {
                        self.tick_timers(settings);
                        LiveOutcome::Update(self.live_spec("stopwatch", settings, is_dark))
                    }
                    _ => LiveOutcome::Update(self.live_spec("stopwatch", settings, is_dark)),
                });
            }
            // Exact `TimedWidgetPanel.xaml` Countdown (live 5/10/15/30 presets + Start/Pause/Reset)
            "countdown" => {
                self.tick_timers(settings);
                let init = self.build_countdown_spec(is_dark);
                show_live!("countdown", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        self.tick_timers(settings);
                        if !self.countdown_duration_invalid
                            && (self.countdown_running || self.countdown_remaining_secs > 0)
                        {
                            self.countdown_running = !self.countdown_running;
                        }
                        LiveOutcome::Update(self.build_countdown_spec(is_dark))
                    }
                    LiveEvent::Click(2) => {
                        self.tick_timers(settings);
                        self.countdown_running = false;
                        self.countdown_remaining_secs = self.countdown_total_secs;
                        self.countdown_duration_draft = None;
                        self.countdown_duration_invalid = false;
                        LiveOutcome::Update(self.build_countdown_spec(is_dark))
                    }
                    LiveEvent::Click(mins @ (5 | 10 | 15 | 30)) => {
                        self.tick_timers(settings);
                        self.countdown_total_secs = u64::from(mins) * 60;
                        self.countdown_remaining_secs = self.countdown_total_secs;
                        self.countdown_running = false;
                        self.countdown_duration_draft = None;
                        self.countdown_duration_invalid = false;
                        LiveOutcome::Update(self.build_countdown_spec(is_dark))
                    }
                    // Custom duration with 1-1440 minute validation.
                    LiveEvent::TextChange { id: 50, text }
                    | LiveEvent::TextCommit { id: 50, text } => {
                        self.tick_timers(settings);
                        if !self.countdown_running {
                            if let Ok(mins) = text.trim().parse::<u64>()
                                && (1..=1440).contains(&mins)
                            {
                                self.countdown_total_secs = mins * 60;
                                self.countdown_remaining_secs = self.countdown_total_secs;
                                self.countdown_duration_draft = None;
                                self.countdown_duration_invalid = false;
                            } else {
                                self.countdown_duration_draft = Some(text);
                                self.countdown_duration_invalid = true;
                            }
                        }
                        LiveOutcome::Update(self.build_countdown_spec(is_dark))
                    }
                    LiveEvent::Update => {
                        self.tick_timers(settings);
                        LiveOutcome::Update(self.live_spec("countdown", settings, is_dark))
                    }
                    _ => LiveOutcome::Update(self.live_spec("countdown", settings, is_dark)),
                });
            }
            // `MediaWidget` live flyout: multi-session SMTC switcher + seek anchor + per-app mixer + N6 lyrics.
            "media" => {
                let mut settings_changed = false;
                // Session the volume drag writes to, resolved once per drag.
                let mut drag_session: Option<Option<String>> = None;
                let rendered_smtc_ids: std::cell::RefCell<Vec<String>> =
                    std::cell::RefCell::new(Vec::new());
                telemetry::refresh_media_session(&self.media_session, true);
                let build = |runtime: &mut Self, cfg: &DockSettings| {
                    let snap = runtime.media_snapshot();
                    let details =
                        media_ext::get_details(&snap, runtime.audio_vol, runtime.audio_muted);
                    let sessions = media_ext::list_app_sessions();
                    let mut spec = media_ext::build_media_flyout(&details, &sessions, cfg);
                    spec.atmosphere = media_ext::media_cover_atmosphere(
                        runtime.media_ambient_palette().as_ref(),
                        &details,
                        cfg,
                    );
                    // Multi-session SMTC switcher when 2+ media players are active/paused.
                    let smtc_sessions = snap.active_sessions.clone();
                    *rendered_smtc_ids.borrow_mut() = smtc_sessions
                        .iter()
                        .take(6)
                        .map(|s| s.source_app_id.clone())
                        .collect();
                    if smtc_sessions.len() >= 2 {
                        let pal = design::palette(is_dark);
                        let mut session_blocks = Vec::with_capacity(smtc_sessions.len().min(6) + 2);
                        session_blocks.push(FlyoutBlock::Separator);
                        session_blocks.push(FlyoutBlock::StatRow {
                            label: loc::t("MediaSwitchSource"),
                            value: smtc_sessions.len().to_string(),
                        });
                        for (idx, s) in smtc_sessions.iter().take(6).enumerate() {
                            let is_active =
                                s.source_app_id.eq_ignore_ascii_case(&snap.source_app_id);
                            let track_line = if s.artist.trim().is_empty() {
                                s.title.clone()
                            } else {
                                format!("{} — {}", s.title, s.artist)
                            };
                            let status = if s.playing {
                                loc::t("MediaPlay")
                            } else {
                                loc::t("FocusPause")
                            };
                            session_blocks.push(FlyoutBlock::GlyphActionRow {
                                id: 200 + idx as u32,
                                glyph: if s.playing { 0xE768 } else { 0xE769 },
                                glyph_color: if is_active {
                                    pal.accent
                                } else {
                                    pal.text_secondary
                                },
                                title: s.app_name.clone(),
                                subtitle: Some(track_line),
                                badge: Some(if is_active { loc::t("Active") } else { status }),
                            });
                        }
                        // Insert directly after transport controls (before volume separator)
                        // so active players are immediately visible without scrolling.
                        let insert_at = spec
                            .blocks
                            .iter()
                            .position(|b| matches!(b, FlyoutBlock::Separator))
                            .unwrap_or(spec.blocks.len());
                        spec.blocks.splice(insert_at..insert_at, session_blocks);
                    }
                    if cfg.media_lyrics_enabled() && !snap.title.trim().is_empty() {
                        let pos_secs = snap.effective_position_secs_f64();
                        let dur_f64 = snap.effective_duration_secs_f64();
                        let dur = (dur_f64 > 0.0).then_some(dur_f64.round() as u64);
                        let cache = runtime
                            .lyrics
                            .get_or_insert_with(|| Box::new(lyrics::LyricsCache::new()));
                        if let Some(synced) =
                            cache.poll_for_track(true, &snap.title, &snap.artist, dur)
                        {
                            let window = synced.window_around_secs(pos_secs, 1, 1);
                            if !window.is_empty() {
                                let pal = design::palette(is_dark);
                                spec.blocks.push(FlyoutBlock::Separator);
                                for (line_idx, line, is_current) in window {
                                    spec.blocks.push(FlyoutBlock::GlyphActionRow {
                                        id: 1000 + line_idx as u32,
                                        glyph: if is_current { 0xE768 } else { 0xE8D2 },
                                        glyph_color: if is_current {
                                            pal.accent
                                        } else {
                                            pal.text_secondary
                                        },
                                        title: line.text.clone(),
                                        subtitle: None,
                                        badge: Some(media_ext::format_time(line.time_ms / 1000)),
                                    });
                                }
                            }
                        }
                    }
                    let lyrics_on = cfg.media_lyrics_enabled();
                    let lyrics_label = format!(
                        "{}: {}",
                        loc::t("WidgetLyrics"),
                        loc::t(if lyrics_on { "QuickOn" } else { "QuickOff" })
                    );
                    spec.blocks.push(FlyoutBlock::Separator);
                    spec.blocks.push(FlyoutBlock::ButtonBar(vec![
                        FlyoutButton::new(6, lyrics_label, lyrics_on),
                        FlyoutButton::new(5, loc::t("MediaSwitchSource"), false).with_glyph(0xE8AB),
                    ]));
                    let mut footer = Vec::with_capacity(2);
                    if !snap.source_app_id.trim().is_empty() && !snap.title.is_empty() {
                        // Quick exclusion for a player the user never wants on the chip (e.g.
                        // a browser tab with a live stream left open); undo in settings.
                        footer.push(
                            FlyoutButton::new(
                                7,
                                loc::t_fmt(
                                    "MediaHideSource",
                                    &[&media_ext::friendly_source_app_name(&snap.source_app_id)],
                                ),
                                false,
                            )
                            .with_glyph(0xED1A),
                        );
                    }
                    footer.push(FlyoutButton::new(
                        4,
                        loc::t_fmt("RadioSettings", &[&loc::t("LauncherSound")]),
                        false,
                    ));
                    spec.blocks.push(FlyoutBlock::ButtonBar(footer));
                    spec
                };
                let init = build(self, settings);
                show_live!("media", init, |ev| match ev {
                    LiveEvent::Click(btn @ 1..=3) => {
                        let vk = match btn {
                            1 => VK_MEDIA_PREV_TRACK,
                            2 => VK_MEDIA_PLAY_PAUSE,
                            _ => VK_MEDIA_NEXT_TRACK,
                        };
                        self.dispatch_media_command(vk);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(4) => {
                        pins::launch("ms-settings:sound".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(5) => {
                        self.cancel_media_drag();
                        self.media_seek.reset();
                        media_ext::cycle_media_session();
                        telemetry::schedule_fast_media_refresh(&self.media_session);
                        telemetry::refresh_media_session(&self.media_session, true);
                        refresh_chip(&self.chip_spec("media", settings, is_dark));
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(7) => {
                        let source = self.media_snapshot().source_app_id;
                        if !source.trim().is_empty() {
                            settings.set_media_source_excluded(&source, true);
                            self.sync_media_exclusions(settings);
                            settings_changed = true;
                            telemetry::schedule_fast_media_refresh(&self.media_session);
                        }
                        // The dock waits while this flyout runs: repaint its chip here.
                        refresh_chip(&self.chip_spec("media", settings, is_dark));
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(6) => {
                        let next = !settings.media_lyrics_enabled();
                        settings.set_media_lyrics_enabled(next);
                        self.sync_lazy_subsystems(settings);
                        settings_changed = true;
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(id @ 200..=209) => {
                        let idx = (id - 200) as usize;
                        if let Some(source_id) = rendered_smtc_ids.borrow().get(idx).cloned() {
                            self.cancel_media_drag();
                            // Show the picked player's listed track before SMTC answers.
                            self.media_seek.reset();
                            telemetry::preview_media_source(&self.media_session, &source_id);
                            media_ext::select_media_source_id(Some(source_id));
                            telemetry::refresh_media_session(&self.media_session, true);
                            telemetry::schedule_fast_media_refresh(&self.media_session);
                        }
                        // The dock waits while this flyout runs: repaint its chip here.
                        refresh_chip(&self.chip_spec("media", settings, is_dark));
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(60) => {
                        if let Some(session) = self.media_app_session() {
                            let _ = media_ext::set_app_mute(&session.session_id, !session.muted);
                        } else {
                            toggle_audio_mute();
                        }
                        (self.audio_vol, self.audio_muted) = get_audio_state();
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(id) if id >= 1000 => {
                        let snap = self.media_snapshot();
                        let dur_f64 = snap.effective_duration_secs_f64();
                        let dur = (dur_f64 > 0.0).then_some(dur_f64.round() as u64);
                        let line_idx = (id - 1000) as usize;
                        let target_ms = self.lyrics.as_mut().and_then(|cache| {
                            cache
                                .poll_for_track(true, &snap.title, &snap.artist, dur)
                                .and_then(|synced| synced.lines.get(line_idx))
                                .map(|line| line.time_ms)
                        });
                        if let Some(ms) = target_ms
                            && snap.can_seek
                            && snap.timeline_status.is_ready()
                            && dur_f64 > 0.0
                        {
                            let target_secs = (ms as f64 / 1000.0).clamp(0.0, dur_f64);
                            let now = self.now_secs();
                            confirm_seek(&mut self.media_timeline, target_secs, now);
                            self.seek_media_coalesced(target_secs);
                            telemetry::schedule_fast_media_refresh(&self.media_session);
                        }
                        LiveOutcome::Update(build(self, settings))
                    }
                    // C2 LiveEvent::SeekStart/Seek/SeekEnd — the drag owns the displayed position; provider
                    // samples cannot move it, and seeks are coalesced onto a worker thread.
                    LiveEvent::SeekStart { id: 50, ratio } => {
                        self.begin_media_drag(ratio);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Seek { id: 50, ratio } => {
                        if self.media_drag.is_some() && ratio.is_finite() {
                            self.update_media_drag(ratio);
                        } else {
                            let (can_seek, dur) =
                                self.media_session.lock().ok().map_or((false, 0.0), |g| {
                                    (
                                        g.can_seek && g.timeline_status.is_ready(),
                                        g.effective_duration_secs_f64(),
                                    )
                                });
                            if can_seek && dur > 0.0 {
                                let target = media_ext::seek_position_secs(ratio, dur);
                                let now = self.now_secs();
                                confirm_seek(&mut self.media_timeline, target, now);
                                self.seek_media_coalesced(target);
                                telemetry::schedule_fast_media_refresh(&self.media_session);
                            }
                        }
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::SeekEnd { id: 50, ratio } => {
                        self.finish_media_drag(ratio);
                        LiveOutcome::Update(build(self, settings))
                    }
                    // The flyout draws the thumb itself while dragging; only the volume
                    // is written here, the panel is rebuilt once the drag ends.
                    LiveEvent::Slider { id: 51, ratio } => {
                        let pct = (ratio * 100.0).round() as u32;
                        let target = drag_session
                            .get_or_insert_with(|| self.media_app_session().map(|s| s.session_id));
                        if let Some(sid) = target.as_deref() {
                            let _ = media_ext::set_app_volume(sid, pct);
                        } else {
                            set_audio_volume(pct);
                            (self.audio_vol, self.audio_muted) = get_audio_state();
                        }
                        LiveOutcome::Unchanged
                    }
                    LiveEvent::SliderEnd { id: 51 } => {
                        if drag_session.take().flatten().is_none() {
                            play_volume_feedback();
                        }
                        LiveOutcome::Update(build(self, settings))
                    }
                    // Per-app mixer rows (ids 120..=131) from `media_ext::list_app_sessions`.
                    LiveEvent::Click(id) if (120..132).contains(&id) && id % 2 == 0 => {
                        toggle_app_mute(((id - 120) / 2) as usize);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Slider { id, ratio } if (121..132).contains(&id) && id % 2 == 1 => {
                        set_app_vol(((id - 121) / 2) as usize, ratio);
                        LiveOutcome::Unchanged
                    }
                    LiveEvent::SliderEnd { .. } => LiveOutcome::Update(build(self, settings)),
                    LiveEvent::Update => {
                        telemetry::refresh_media_session(&self.media_session, false);
                        if let Ok(guard) = self.media_session.lock() {
                            let now = self.now_secs();
                            let sample =
                                media_ext::timeline_from_snapshot(&guard, self.timeline_epoch);
                            let rate = guard.effective_playback_rate();
                            self.media_timeline.update(sample, rate, now, now);
                        }
                        // Clear a drag whose track/session went away (no seek is sent).
                        self.clear_stale_media_drag();
                        // Source switches, track changes and play/pause also show on the
                        // dock chip, which cannot repaint itself while this flyout runs.
                        refresh_chip(&self.chip_spec("media", settings, is_dark));
                        LiveOutcome::Update(build(self, settings))
                    }
                    _ => LiveOutcome::Close,
                });
                return Self::flyout_settings_changed("media", settings_changed);
            }
            // Fork: the Quick Settings volume chevron, a small output picker.
            "quickaudio" => {
                let build = || {
                    let (vol, muted) = get_audio_state();
                    let out_name = telemetry::default_audio_device_name(false)
                        .unwrap_or_else(|| loc::t("Speakers"));
                    let mut blocks = vec![FlyoutBlock::AudioSliderSection {
                        label: loc::t("AudioOutput"),
                        device_name: out_name.clone(),
                        value_text: if muted {
                            format_percent(0)
                        } else {
                            format_percent(vol)
                        },
                        ratio: vol.min(100) as f32 / 100.0,
                        muted,
                        mute_id: 1,
                        slider_id: 2,
                        icon: None,
                        compact: false,
                    }];
                    let devices = audio_output_devices();
                    if !devices.is_empty() {
                        blocks.push(FlyoutBlock::Separator);
                        blocks.push(FlyoutBlock::StatRow {
                            label: loc::t("AudioOutputDevices"),
                            value: String::new(),
                        });
                        for (index, (_, name)) in devices.iter().take(8).enumerate() {
                            blocks.push(FlyoutBlock::BadgeRow {
                                id: 200 + index as u32,
                                code: "\u{E7F5}".to_owned(),
                                title: name.clone(),
                                active: name.eq_ignore_ascii_case(&out_name),
                            });
                        }
                    }
                    // Every app: the flyout scrolls; ids stay below the device rows (200+).
                    blocks.extend(Self::app_mixer_blocks_limited(48));
                    blocks.push(FlyoutBlock::Spacer(10.0));
                    blocks.push(FlyoutBlock::ButtonBar(vec![
                        FlyoutButton::new(5, loc::t("QuickSoundSettings"), false)
                            .with_glyph(0xE767),
                    ]));
                    FlyoutSpec {
                        atmosphere: None,
                        title: loc::t("Volume"),
                        subtitle: None,
                        width_dips: 320.0,
                        blocks,
                    }
                };
                // Only the output slider takes the wheel; app sliders are dragged.
                options = options.with_wheel_slider(2, 0.01);
                show_live!(id, build(), |ev| match ev {
                    LiveEvent::Click(1) => {
                        toggle_audio_mute();
                        LiveOutcome::Update(build())
                    }
                    LiveEvent::Slider { id: 2, ratio } => {
                        set_audio_volume((ratio * 100.0).round() as u32);
                        LiveOutcome::Unchanged
                    }
                    LiveEvent::SliderEnd { id: 2 } => {
                        play_volume_feedback();
                        LiveOutcome::Update(build())
                    }
                    LiveEvent::Wheel { id: 2, step, delta } => {
                        let (volume, _) = get_audio_state();
                        if let Some(next) = opentaskbar_ui::flyout::wheel_next_ratio(
                            volume as f32 / 100.0,
                            step,
                            delta,
                        ) {
                            set_audio_volume((next * 100.0).round() as u32);
                        }
                        LiveOutcome::Update(build())
                    }
                    LiveEvent::Click(id @ 200..=299) => {
                        let devices = audio_output_devices();
                        if let Some((device_id, _)) = devices.get((id - 200) as usize) {
                            opentaskbar_platform::core_audio::set_default_device(device_id);
                        }
                        LiveOutcome::Update(build())
                    }
                    // Per-app mixer: mute 100 + 2i, slider 101 + 2i.
                    LiveEvent::Click(id) if (100..200).contains(&id) && id % 2 == 0 => {
                        toggle_app_mute(((id - 100) / 2) as usize);
                        LiveOutcome::Update(build())
                    }
                    LiveEvent::Slider { id, ratio } if (101..200).contains(&id) && id % 2 == 1 => {
                        set_app_vol(((id - 101) / 2) as usize, ratio);
                        LiveOutcome::Unchanged
                    }
                    LiveEvent::SliderEnd { .. } => LiveOutcome::Update(build()),
                    LiveEvent::Click(5) => {
                        pins::launch("ms-settings:sound".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Update => LiveOutcome::Update(build()),
                    _ => LiveOutcome::Unchanged,
                });
                return false;
            }
            "quicknetwork" | "quicknetworkwifi" | "quicknetworkbt" => {
                let focus = if id == "quicknetworkbt" {
                    NetworkPickerFocus::Bluetooth
                } else {
                    NetworkPickerFocus::Wifi
                };
                let update = flyout::LiveUpdateHandle::new();
                flyout::set_next_live_update_handle(Some(update.clone()));
                let bt_live_battery = self.bt_battery.lock().map_or_else(
                    |poisoned| poisoned.into_inner().devices.clone(),
                    |cache| cache.devices.clone(),
                );
                start_quick_network_scan(
                    update.clone(),
                    self.wifi_on,
                    self.bluetooth_on,
                    bt_live_battery,
                );
                let init = self.build_quick_network_spec(is_dark, focus, false);
                let connect_update = update.clone();
                show_live!(id, init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        self.toggle_radio("wifi");
                        {
                            let mut state = quick_network_snapshot()
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            state.expanded_wifi = None;
                            state.wifi_password_target = None;
                            state.wifi_password_value.clear();
                            state.wifi_hidden_ssid_value.clear();
                        }
                        if self.wifi_on {
                            let bt_live = self.bt_battery.lock().map_or_else(
                                |p| p.into_inner().devices.clone(),
                                |c| c.devices.clone(),
                            );
                            start_quick_network_scan(
                                connect_update.clone(),
                                self.wifi_on,
                                self.bluetooth_on,
                                bt_live,
                            );
                        }
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    LiveEvent::Click(2) => {
                        self.toggle_radio("bluetooth");
                        {
                            let mut state = quick_network_snapshot()
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            state.expanded_bluetooth = None;
                        }
                        if self.bluetooth_on {
                            let bt_live = self.bt_battery.lock().map_or_else(
                                |p| p.into_inner().devices.clone(),
                                |c| c.devices.clone(),
                            );
                            start_quick_network_scan(
                                connect_update.clone(),
                                self.wifi_on,
                                self.bluetooth_on,
                                bt_live,
                            );
                        }
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    LiveEvent::Click(id @ 100..=199) => {
                        let network = quick_network_snapshot()
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .wifi
                            .get((id - 100) as usize)
                            .cloned();
                        if let Some(network) = network {
                            let mut state = quick_network_snapshot()
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if state.expanded_wifi.as_deref() == Some(network.ssid.as_str()) {
                                state.expanded_wifi = None;
                                state.wifi_password_target = None;
                                state.wifi_password_value.clear();
                                state.wifi_hidden_ssid_value.clear();
                            } else {
                                state.expanded_wifi = Some(network.ssid.clone());
                                state.wifi_password_value.clear();
                                state.wifi_hidden_ssid_value.clear();
                                state.wifi_password_target = (!network.connected
                                    && (network.hidden || network.secured))
                                    .then_some(network.ssid);
                            }
                        }
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    LiveEvent::Click(id @ 200..=299) => {
                        let mut state = quick_network_snapshot()
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if let Some(peer) = state.bluetooth.get((id - 200) as usize) {
                            let name = peer.name.clone();
                            state.expanded_bluetooth =
                                if state.expanded_bluetooth.as_deref() == Some(name.as_str()) {
                                    None
                                } else {
                                    Some(name)
                                };
                        }
                        drop(state);
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    LiveEvent::Click(300) => {
                        pins::launch("ms-settings:network".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(301) => {
                        pins::launch("ms-settings:privacy-location".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(302) => {
                        pins::launch("ms-settings:bluetooth".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(303) => {
                        let (target, expanded, password, hidden_ssid) = {
                            let mut state = quick_network_snapshot()
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            (
                                state.wifi_password_target.take(),
                                state.expanded_wifi.take(),
                                std::mem::take(&mut state.wifi_password_value),
                                std::mem::take(&mut state.wifi_hidden_ssid_value),
                            )
                        };
                        if let Some(target) = target {
                            if target.is_empty() {
                                if !hidden_ssid.is_empty() && !password.is_empty() {
                                    start_quick_wifi_connect(
                                        hidden_ssid,
                                        Some(password),
                                        true,
                                        connect_update.clone(),
                                        self.wifi_on,
                                        self.bluetooth_on,
                                    );
                                }
                            } else if !password.is_empty() {
                                start_quick_wifi_connect(
                                    target,
                                    Some(password),
                                    false,
                                    connect_update.clone(),
                                    self.wifi_on,
                                    self.bluetooth_on,
                                );
                            }
                        } else if let Some(ssid) = expanded
                            && !ssid.is_empty()
                        {
                            start_quick_wifi_connect(
                                ssid,
                                None,
                                false,
                                connect_update.clone(),
                                self.wifi_on,
                                self.bluetooth_on,
                            );
                        }
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    LiveEvent::Click(304) => {
                        {
                            let mut state = quick_network_snapshot()
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            state.expanded_wifi = None;
                            state.expanded_bluetooth = None;
                            state.wifi_password_target = None;
                            state.wifi_password_value.clear();
                            state.wifi_hidden_ssid_value.clear();
                        }
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    LiveEvent::Click(305) => {
                        start_quick_wifi_disconnect(
                            connect_update.clone(),
                            self.wifi_on,
                            self.bluetooth_on,
                        );
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    LiveEvent::TextCommit { id: 400, text } => {
                        quick_network_snapshot()
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .wifi_password_value = text;
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    LiveEvent::TextCommit { id: 401, text } => {
                        quick_network_snapshot()
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .wifi_hidden_ssid_value = text;
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    LiveEvent::Update => {
                        LiveOutcome::Update(self.build_quick_network_spec(is_dark, focus, false))
                    }
                    _ => LiveOutcome::Close,
                });
                return false;
            }
            "quicksettings" => {
                let build_qs_spec =
                    |runtime: &Self, qs_settings: &DockSettings, output_picker_open: bool| {
                        let mic_muted = telemetry::get_mic_state().is_some_and(|(_, muted)| muted);
                        let (out_vol, out_muted) = get_audio_state();
                        let out_name = telemetry::default_audio_device_name(false)
                            .unwrap_or_else(|| loc::t("Speakers"));
                        let mut blocks = vec![
                            FlyoutBlock::IconBar {
                                // One compact 3x3 grid: each control appears exactly once.
                                buttons: opentaskbar_ui::quick_chip::QuickChipItem::ALL
                                    .into_iter()
                                    .filter(|item| item.in_flyout_grid())
                                    .map(|item| {
                                        use opentaskbar_ui::quick_chip::QuickChipItem;
                                        let on = match item {
                                            QuickChipItem::Wifi => runtime.wifi_on,
                                            QuickChipItem::Bluetooth => runtime.bluetooth_on,
                                            QuickChipItem::NightLight => runtime.night_light_on,
                                            QuickChipItem::Microphone => mic_muted,
                                            QuickChipItem::Ethernet => runtime.ethernet_on,
                                            _ => false,
                                        };
                                        (
                                            item.flyout_id(),
                                            loc::t(item.label_key()),
                                            item.state_glyph(on),
                                            on,
                                        )
                                    })
                                    .collect(),
                                columns: 3,
                            },
                            FlyoutBlock::Separator,
                            FlyoutBlock::AudioSliderSection {
                                label: loc::t("AudioOutput"),
                                device_name: out_name.clone(),
                                value_text: if out_muted {
                                    format_percent(0)
                                } else {
                                    format_percent(out_vol)
                                },
                                ratio: out_vol.min(100) as f32 / 100.0,
                                muted: out_muted,
                                mute_id: 1,
                                slider_id: 2,
                                icon: None,
                                compact: false,
                            },
                        ];
                        let devices = audio_output_devices();
                        if output_picker_open && devices.len() > 1 {
                            blocks.push(FlyoutBlock::StatRow {
                                label: loc::t("AudioOutputDevices"),
                                value: String::new(),
                            });
                            for (index, (_, name)) in devices.iter().take(6).enumerate() {
                                blocks.push(FlyoutBlock::BadgeRow {
                                    id: 200 + index as u32,
                                    code: "\u{E7F5}".to_owned(),
                                    title: name.clone(),
                                    active: name.eq_ignore_ascii_case(&out_name),
                                });
                            }
                        }
                        // Fork: the installed keyboard layouts, one click to switch (a single
                        // layout has nothing to switch to).
                        if quick_settings_keyboard_layout_enabled(qs_settings) {
                            let layouts = telemetry::installed_keyboard_layouts();
                            if layouts.len() >= 2 {
                                blocks.push(FlyoutBlock::Separator);
                                blocks.push(FlyoutBlock::StatRow {
                                    label: loc::t("WidgetKeyboardLayout"),
                                    value: String::new(),
                                });
                                blocks.extend(
                                    runtime.keyboard_layout_rows(&layouts, QUICK_KEYBOARD_ROW_BASE),
                                );
                            }
                        }
                        if qs_settings.quick_power_actions_enabled()
                            && runtime
                                .shutdown_timer
                                .show_in_quick_settings(Instant::now())
                        {
                            blocks.push(FlyoutBlock::Separator);
                            blocks.extend(runtime.shutdown_timer.blocks(
                                telemetry::local_seconds_of_day(),
                                Instant::now(),
                                qs_settings.clock_24_hour,
                                is_dark,
                            ));
                        }
                        FlyoutSpec {
                            atmosphere: Some(
                                opentaskbar_ui::atmosphere::SurfaceAtmosphere::ControlCenter {
                                    night_light: runtime.night_light_on,
                                    focus: qs_settings.focus_mode,
                                },
                            ),
                            title: loc::t("WidgetQuickSettings"),
                            subtitle: runtime.radio_loading.then(|| loc::t("QuickLoading")),
                            width_dips: 320.0,
                            blocks,
                        }
                    };
                let mut output_picker_open = false;
                let init = build_qs_spec(self, settings, output_picker_open);
                // Fork: the wheel over the volume slider steps 1% at a time.
                let qs_options = options
                    .with_wheel_slider(2, QUICK_SETTINGS_WHEEL_STEP)
                    .with_background_events();
                flyout::show_flyout_live_with_options(
                    "quicksettings",
                    owner_hwnd,
                    is_dark,
                    anchor_x,
                    anchor_y,
                    init,
                    border,
                    qs_options,
                    |ev| match ev {
                        LiveEvent::Background => {
                            self.background_refresh(background_id, settings, is_dark, refresh_all);
                            LiveOutcome::Unchanged
                        }
                        LiveEvent::Click(1) => {
                            toggle_audio_mute();
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        LiveEvent::Click(6) => {
                            if audio_output_devices().len() > 1 {
                                output_picker_open = !output_picker_open;
                            }
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        LiveEvent::Slider { id: 2, ratio } => {
                            set_audio_volume((ratio * 100.0).round() as u32);
                            LiveOutcome::Unchanged
                        }
                        LiveEvent::Click(id @ 200..=299) => {
                            let devices = audio_output_devices();
                            if let Some((device_id, _)) = devices.get((id - 200) as usize) {
                                opentaskbar_platform::core_audio::set_default_device(device_id);
                            }
                            output_picker_open = false;
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        LiveEvent::SliderEnd { id: 2 } => {
                            play_volume_feedback();
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        LiveEvent::Wheel { id: 2, step, delta } => {
                            let (volume, _) = get_audio_state();
                            if let Some(next) = opentaskbar_ui::flyout::wheel_next_ratio(
                                volume as f32 / 100.0,
                                step,
                                delta,
                            ) {
                                set_audio_volume((next * 100.0).round() as u32);
                            }
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        LiveEvent::Click(102) => {
                            if telemetry::toggle_night_light() {
                                self.night_light_on =
                                    telemetry::read_night_light().unwrap_or(!self.night_light_on);
                                self.last_night_light_check = Some(Instant::now());
                            } else {
                                pins::launch("ms-settings:nightlight".to_owned());
                            }
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        LiveEvent::Click(120) => {
                            telemetry::toggle_mic_mute();
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        LiveEvent::Click(id @ 100..=117) => {
                            pins::launch(shortcut_uri(id).to_owned());
                            LiveOutcome::Close
                        }
                        LiveEvent::Click(id)
                            if (QUICK_KEYBOARD_ROW_BASE..QUICK_KEYBOARD_ROW_BASE + 16)
                                .contains(&id) =>
                        {
                            let layouts = telemetry::installed_keyboard_layouts();
                            self.activate_keyboard_layout_choice(
                                &layouts,
                                (id - QUICK_KEYBOARD_ROW_BASE) as usize,
                            );
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        LiveEvent::TextCommit {
                            id: super::shutdown_timer::SHUTDOWN_TIME_ID,
                            text,
                        } => {
                            self.shutdown_timer.commit_time(&text);
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        LiveEvent::Click(id)
                            if super::shutdown_timer::SHUTDOWN_IDS.contains(&id) =>
                        {
                            self.shutdown_timer.click(
                                id,
                                telemetry::local_seconds_of_day(),
                                Instant::now(),
                                super::shutdown_timer::run_shutdown_exe,
                            );
                            LiveOutcome::Update(build_qs_spec(self, settings, output_picker_open))
                        }
                        _ => LiveOutcome::Close,
                    },
                );
                return false;
            }
            _ => {}
        }
        false
    }
}

#[cfg(test)]
mod quick_bluetooth_tests {
    use super::*;

    fn peer(name: &str, instance_id: &str) -> quick_network::BluetoothPeer {
        quick_network::BluetoothPeer {
            name: name.to_owned(),
            instance_id: instance_id.to_owned(),
            connected: false,
        }
    }

    fn live_row(id: &str, name: &str, percent: u32) -> telemetry::BluetoothBatteryDevice {
        telemetry::BluetoothBatteryDevice::new(
            id.to_owned(),
            name.to_owned(),
            percent,
            telemetry::BluetoothDeviceKind::Headphones,
        )
    }

    #[test]
    fn mac_identity_matches_even_when_names_differ() {
        // Dual-mode devices report different friendly names per PnP function; the
        // canonical `bt:<MAC12>` identity must still pair the peer with its battery.
        let rows = quick_bluetooth_rows(
            vec![peer("Studio Cans", r"BTHENUM\DEV_AABBCCDDEEFF\7&1&0")],
            &[live_row("bt:AABBCCDDEEFF", "Completely Different Name", 77)],
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].battery, Some(77));
        assert_eq!(
            rows[0].glyph,
            telemetry::BluetoothDeviceKind::Headphones.fluent_glyph_u16()
        );

        // A different MAC (and unrelated name) on the battery row is not this peer's
        // battery: MAC-first must not fall through to a foreign device.
        let rows = quick_bluetooth_rows(
            vec![peer("Studio Cans", r"BTHENUM\DEV_AABBCCDDEEFF\7&1&0")],
            &[live_row("bt:112233445566", "Other Cans", 30)],
        );
        assert_eq!(rows[0].battery, None);
    }

    #[test]
    fn name_fallback_matches_cleaned_names_and_drops_unrelated() {
        // No MAC in the peer instance: the cleaned-name exact -> substring fallback
        // pairs "Buds Pro" with its "Hands-Free AG" battery row.
        let rows = quick_bluetooth_rows(
            vec![peer("Buds Pro", r"BTHHFENUM\BthHFPAudio\8&3A2B&0&97")],
            &[live_row("bt-pnp:LEGACY", "Buds Pro Hands-Free AG", 55)],
        );
        assert_eq!(rows[0].battery, Some(55));

        // Unrelated names never borrow a battery.
        let rows = quick_bluetooth_rows(
            vec![peer("Car Kit", r"BTHHFENUM\BthHFPAudio\8&3A2B&0&97")],
            &[live_row("bt-pnp:LEGACY", "Buds Pro Hands-Free AG", 55)],
        );
        assert_eq!(rows[0].battery, None);
    }

    #[test]
    fn stale_or_disconnected_rows_never_show_a_battery() {
        let mut stale = live_row("bt:AABBCCDDEEFF", "Studio Cans", 0);
        stale.stale = true;
        stale.connected = false;
        let rows = quick_bluetooth_rows(
            vec![peer("Studio Cans", r"BTHENUM\DEV_AABBCCDDEEFF\7&1&0")],
            &[stale],
        );
        // Unknown / disconnected stale rows must stay `None`, never `Some(0)`.
        assert_eq!(rows[0].battery, None);

        let mut stale_known = live_row("bt:AABBCCDDEEFF", "Studio Cans", 50);
        stale_known.stale = true;
        stale_known.connected = false;
        let rows = quick_bluetooth_rows(
            vec![peer("Studio Cans", r"BTHENUM\DEV_AABBCCDDEEFF\7&1&0")],
            &[stale_known],
        );
        assert_eq!(rows[0].battery, None);

        // A genuine live 0% is still a real reading and stays visible.
        let rows = quick_bluetooth_rows(
            vec![peer("Studio Cans", r"BTHENUM\DEV_AABBCCDDEEFF\7&1&0")],
            &[live_row("bt:AABBCCDDEEFF", "Studio Cans", 0)],
        );
        assert_eq!(rows[0].battery, Some(0));
    }

    #[test]
    fn flyout_route_skips_or_redirects_unconfigured_and_unavailable_widgets() {
        let mut settings = DockSettings::default();

        // 1. Screenshot always triggers direct capture, never a flyout.
        assert_eq!(
            resolve_widget_flyout_route("screenshot", &settings),
            WidgetFlyoutRoute::DirectScreenshot
        );
        assert!(!widget_has_flyout("screenshot"));

        // Social & stream widgets open settings when unconfigured.
        assert_eq!(
            resolve_widget_flyout_route("social_instagram", &settings),
            WidgetFlyoutRoute::OpenSettings("social_instagram")
        );
        assert_eq!(
            resolve_widget_flyout_route("social_x", &settings),
            WidgetFlyoutRoute::OpenSettings("social_x")
        );
        assert_eq!(
            resolve_widget_flyout_route("social_youtube", &settings),
            WidgetFlyoutRoute::OpenSettings("social_youtube")
        );
        assert_eq!(
            resolve_widget_flyout_route("twitch", &settings),
            WidgetFlyoutRoute::OpenSettings("twitch")
        );
        assert_eq!(
            resolve_widget_flyout_route("kick", &settings),
            WidgetFlyoutRoute::OpenSettings("kick")
        );

        // Once configured, all 5 open their flyouts normally.
        settings.social_instagram_handle = "@opentaskbar".to_owned();
        settings.social_x_handle = "@opentaskbar".to_owned();
        settings.youtube_channel_id = "@opentaskbar".to_owned();
        settings.extra.insert(
            TWITCH_CHANNELS_SETTING.to_owned(),
            serde_json::json!(["elraenn"]),
        );
        settings.extra.insert(
            KICK_CHANNELS_SETTING.to_owned(),
            serde_json::json!(["elraenn"]),
        );

        for id in [
            "social_instagram",
            "social_x",
            "social_youtube",
            "twitch",
            "kick",
        ] {
            assert_eq!(
                resolve_widget_flyout_route(id, &settings),
                WidgetFlyoutRoute::OpenFlyout,
                "configured {id} should open its flyout"
            );
        }
    }
}
