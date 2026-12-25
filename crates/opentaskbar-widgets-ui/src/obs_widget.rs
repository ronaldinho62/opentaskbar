//! OBS Studio widget: dock chip and live flyout over the obs-websocket state read
//! by `telemetry::obs` (recording, streaming, scene and performance).

use opentaskbar_core::i18n as loc;

use crate::WidgetIcon;
use opentaskbar_ui::atmosphere::SurfaceAtmosphere;
use opentaskbar_ui::flyout::{FlyoutBlock, FlyoutButton, FlyoutSpec};
use opentaskbar_widgets::telemetry::{
    ObsCache, ObsSnapshot, obs_bytes_text, obs_cache, obs_duration_text,
};

/// Record dot glyph of the chip and the recording row.
pub const OBS_GLYPH: char = '\u{E7C8}';
const STREAM_GLYPH: char = '\u{E93E}';
const RECORD_RED: opentaskbar_design::Rgb = (0xef, 0x44, 0x44);
const PAUSE_AMBER: opentaskbar_design::Rgb = (0xf5, 0x9e, 0x0b);
const STREAM_VIOLET: opentaskbar_design::Rgb = (0xa7, 0x8b, 0xfa);
const IDLE_GREY: opentaskbar_design::Rgb = (0x94, 0xa3, 0xb8);

/// Flyout button ids: the OBS window monitor buttons.
pub const OBS_PLACE_MAIN_ID: u32 = 7;
pub const OBS_PLACE_SECOND_ID: u32 = 8;
pub const OBS_SAVE_MAIN_ID: u32 = 9;
pub const OBS_SAVE_SECOND_ID: u32 = 10;
const MONITOR_GLYPH: u16 = 0xE7F4;
const SAVE_GLYPH: u16 = 0xE74E;
const CHECK_GLYPH: u16 = 0xE73E;
/// Replay buffer glyph (history) of its row and chip state.
const REPLAY_GLYPH: char = '\u{E81C}';
const REPLAY_GREEN: opentaskbar_design::Rgb = (0x22, 0xc5, 0x5e);

/// Wakes the docks whenever OBS's state changes, so the chip follows a start or
/// stop at once instead of on the next widget tick.
pub fn ensure_dock_listener() {
    static LISTENER: std::sync::OnceLock<std::sync::Arc<dyn Fn() + Send + Sync>> =
        std::sync::OnceLock::new();
    let listener = LISTENER.get_or_init(|| std::sync::Arc::new(crate::notify_widget_data_ready));
    opentaskbar_widgets::telemetry::subscribe_obs_updates(listener);
}

/// Whether the OBS chip shows a running timer and needs a repaint every second.
pub fn obs_chip_ticking() -> bool {
    obs_cache()
        .lock()
        .ok()
        .and_then(|c| c.data.as_ref().map(ObsSnapshot::is_ticking))
        .unwrap_or(false)
}

fn cache() -> ObsCache {
    obs_cache().lock().map(|g| g.clone()).unwrap_or_default()
}

/// Dock chip of the OBS widget: what is running and for how long, or why OBS is
/// unreachable.
pub fn obs_chip_spec(accent: opentaskbar_design::Rgb) -> crate::WidgetChipSpec {
    let cache = cache();
    let (top, bottom, color) = match &cache.data {
        Some(snap) if snap.recording => (
            obs_duration_text(snap.record_ms_now()),
            if snap.record_paused {
                loc::t("ObsPaused").to_owned()
            } else if snap.streaming {
                format!(
                    "{} · {}",
                    loc::t("ObsRecording").to_owned(),
                    loc::t("ObsStreaming").to_owned()
                )
            } else {
                loc::t("ObsRecording").to_owned()
            },
            if snap.record_paused {
                PAUSE_AMBER
            } else {
                RECORD_RED
            },
        ),
        Some(snap) if snap.streaming => (
            obs_duration_text(snap.stream_ms_now()),
            loc::t("ObsStreaming").to_owned(),
            STREAM_VIOLET,
        ),
        Some(snap) => (
            "OBS".to_owned(),
            if snap.scene.is_empty() {
                loc::t("ObsIdle").to_owned()
            } else {
                snap.scene.clone()
            },
            // A running replay buffer keeps the last minutes: the logo turns green.
            if snap.replay_buffer == Some(true) {
                REPLAY_GREEN
            } else {
                accent
            },
        ),
        None => (
            "OBS".to_owned(),
            loc::t(cache.error.map_or("ObsConnecting", |e| match e {
                opentaskbar_widgets::telemetry::ObsError::NotRunning => "ObsClosedShort",
                _ => "ObsOfflineShort",
            }))
            .to_owned(),
            IDLE_GREY,
        ),
    };
    crate::WidgetChipSpec::Simple {
        icon: opentaskbar_design::brand_paths::brand_path_data("obs")
            .map_or(WidgetIcon::Glyph(OBS_GLYPH as u16), |path| {
                WidgetIcon::PathData(path.to_owned())
            }),
        icon_color: color,
        top,
        bottom,
    }
}

/// Tooltip of the OBS chip.
pub fn obs_tooltip() -> String {
    let cache = cache();
    match (&cache.data, cache.error) {
        (Some(snap), _) => {
            let mut parts = vec![loc::t("WidgetObs").to_owned()];
            if snap.recording {
                parts.push(format!(
                    "{} {}",
                    loc::t("ObsRecording").to_owned(),
                    obs_duration_text(snap.record_ms_now())
                ));
            }
            if snap.streaming {
                parts.push(format!(
                    "{} {}",
                    loc::t("ObsStreaming").to_owned(),
                    obs_duration_text(snap.stream_ms_now())
                ));
            }
            if snap.replay_buffer == Some(true) {
                parts.push(loc::t("ObsReplayBuffer").to_owned());
            }
            if !snap.recording && !snap.streaming && snap.replay_buffer != Some(true) {
                parts.push(loc::t("ObsIdle").to_owned());
            }
            parts.join(" · ")
        }
        (None, Some(error)) => format!(
            "{} · {}",
            loc::t("WidgetObs").to_owned(),
            loc::t(error.status_key())
        ),
        (None, None) => format!(
            "{} · {}",
            loc::t("WidgetObs").to_owned(),
            loc::t("ObsConnecting").to_owned()
        ),
    }
}

fn percent(value: f64) -> String {
    crate::format_percent(value.round().clamp(0.0, 100.0) as u32)
}

fn skipped(skipped: u64, total: u64) -> String {
    if total == 0 {
        return "0".to_owned();
    }
    let share = skipped as f64 * 100.0 / total as f64;
    format!("{skipped} / {total} ({share:.1}%)")
}

fn bitrate(kbps: f64) -> String {
    if kbps >= 1000.0 {
        format!("{:.1} Mb/s", kbps / 1000.0)
    } else {
        format!("{kbps:.0} kb/s")
    }
}

fn on_off(on: bool) -> String {
    loc::t(if on { "ObsOn" } else { "ObsOff" }).to_owned()
}

fn push_status_rows(blocks: &mut Vec<FlyoutBlock>, snap: &ObsSnapshot) {
    let record_value = if snap.recording {
        let mut parts = vec![
            obs_duration_text(snap.record_ms_now()),
            obs_bytes_text(snap.record_bytes),
        ];
        if snap.record_paused {
            parts.push(loc::t("ObsPaused").to_owned());
        } else if snap.record_kbps > 0.0 {
            parts.push(bitrate(snap.record_kbps));
        }
        parts.join(" · ")
    } else {
        loc::t("ObsOff").to_owned()
    };
    blocks.push(FlyoutBlock::HighlightRow {
        glyph: OBS_GLYPH,
        color: match (snap.recording, snap.record_paused) {
            (true, true) => PAUSE_AMBER,
            (true, false) => RECORD_RED,
            _ => IDLE_GREY,
        },
        label: loc::t("ObsRecording").to_owned(),
        value: record_value,
        image: None,
    });
    let stream_value = if snap.streaming {
        let mut parts = vec![obs_duration_text(snap.stream_ms_now())];
        if snap.stream_reconnecting {
            parts.push(loc::t("ObsReconnecting").to_owned());
        } else if snap.stream_kbps > 0.0 {
            parts.push(bitrate(snap.stream_kbps));
        }
        parts.join(" · ")
    } else {
        loc::t("ObsOff").to_owned()
    };
    blocks.push(FlyoutBlock::HighlightRow {
        glyph: STREAM_GLYPH,
        color: if snap.streaming {
            STREAM_VIOLET
        } else {
            IDLE_GREY
        },
        label: loc::t("ObsStreaming").to_owned(),
        value: stream_value,
        image: None,
    });
    if let Some(active) = snap.replay_buffer {
        let value = if active {
            let file = std::path::Path::new(&snap.replay_last)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if file.is_empty() {
                loc::t("ObsOn").to_owned()
            } else {
                loc::t_fmt("ObsReplaySaved", &[file])
            }
        } else {
            loc::t("ObsOff").to_owned()
        };
        blocks.push(FlyoutBlock::HighlightRow {
            glyph: REPLAY_GLYPH,
            color: if active { REPLAY_GREEN } else { IDLE_GREY },
            label: loc::t("ObsReplayBuffer").to_owned(),
            value,
            image: None,
        });
    }
}

fn push_performance_rows(blocks: &mut Vec<FlyoutBlock>, snap: &ObsSnapshot) {
    let mut row = |key: &'static str, value: String| {
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t(key).into(),
            value,
        });
    };
    row("ObsFps", format!("{:.0}", snap.fps));
    row("ObsCpu", percent(snap.cpu_percent));
    row("ObsMemory", format!("{:.0} MB", snap.memory_mb));
    row(
        "ObsRenderSkipped",
        skipped(snap.render_skipped, snap.render_frames),
    );
    row(
        "ObsEncodeSkipped",
        skipped(snap.encode_skipped, snap.encode_frames),
    );
    if snap.streaming {
        row(
            "ObsDropped",
            skipped(snap.stream_dropped, snap.stream_frames),
        );
        row("ObsCongestion", percent(snap.stream_congestion * 100.0));
    }
    if snap.disk_free_mb > 0.0 {
        row(
            "ObsDiskFree",
            obs_bytes_text((snap.disk_free_mb * 1_048_576.0) as u64),
        );
    }
    if let Some(on) = snap.virtual_cam {
        row("ObsVirtualCam", on_off(on));
    }
    if !snap.version.is_empty() {
        row("ObsVersion", snap.version.clone());
    }
}

/// The OBS flyout: the running output and its time, scene, recording and streaming
/// cards, performance, and the window monitor buttons.
pub fn obs_flyout() -> FlyoutSpec {
    let cache = cache();
    let mut blocks = Vec::new();
    let mut atmosphere = None;
    if let Some(snap) = &cache.data {
        let (value, badge) = if snap.recording {
            (
                obs_duration_text(snap.record_ms_now()),
                Some(
                    loc::t(if snap.record_paused {
                        "ObsPaused"
                    } else {
                        "ObsRecBadge"
                    })
                    .to_owned(),
                ),
            )
        } else if snap.streaming {
            (
                obs_duration_text(snap.stream_ms_now()),
                Some(loc::t("ObsLiveBadge").to_owned()),
            )
        } else {
            (loc::t("ObsIdle").to_owned(), None)
        };
        blocks.push(FlyoutBlock::Hero {
            value,
            caption: (!snap.scene.is_empty()).then(|| loc::t_fmt("ObsScene", &[&snap.scene])),
            right_meta: badge,
            centered: false,
            large: true,
        });
        blocks.push(FlyoutBlock::Separator);
        push_status_rows(&mut blocks, snap);
        blocks.push(FlyoutBlock::Separator);
        push_performance_rows(&mut blocks, snap);
        blocks.push(FlyoutBlock::Separator);
        atmosphere = if snap.recording && !snap.record_paused {
            Some(SurfaceAtmosphere::MediaCover {
                rgb: (0xb9, 0x1c, 0x1c),
            })
        } else if snap.streaming {
            Some(SurfaceAtmosphere::MediaCover {
                rgb: (0x6d, 0x28, 0xd9),
            })
        } else {
            None
        };
    } else {
        let key = cache.error.map_or("ObsConnecting", |e| e.status_key());
        blocks.push(FlyoutBlock::Note(loc::t(key).into()));
        if cache.error == Some(opentaskbar_widgets::telemetry::ObsError::ServerOff) {
            blocks.push(FlyoutBlock::Note(loc::t("ObsServerOffHelp").into()));
        }
        if cache.error == Some(opentaskbar_widgets::telemetry::ObsError::AuthFailed) {
            blocks.push(FlyoutBlock::Note(loc::t("ObsAuthFailedHelp").into()));
        }
    }
    push_window_rows(&mut blocks);
    FlyoutSpec {
        atmosphere,
        title: loc::t("WidgetObs").into(),
        subtitle: None,
        width_dips: 340.0,
        blocks,
    }
}

/// Buttons that put OBS's window on either monitor, and save where it is now
/// for each of them.
fn push_window_rows(blocks: &mut Vec<FlyoutBlock>) {
    use crate::obs_window::{self, ObsSlot};
    blocks.push(FlyoutBlock::Separator);
    let running = obs_window::obs_window_exists();
    let saved_main = obs_window::has_saved(ObsSlot::Main);
    let saved_second = obs_window::has_saved(ObsSlot::Second);
    if running && !saved_main && !saved_second {
        blocks.push(FlyoutBlock::Note(loc::t("ObsWindowHint").into()));
    }
    blocks.push(FlyoutBlock::ButtonBar(vec![
        FlyoutButton::new(OBS_PLACE_MAIN_ID, loc::t("ObsWindowMain").to_owned(), false)
            .with_glyph(MONITOR_GLYPH),
        FlyoutButton::new(
            OBS_PLACE_SECOND_ID,
            loc::t("ObsWindowSecond").to_owned(),
            false,
        )
        .with_glyph(MONITOR_GLYPH),
    ]));
    if running {
        let save = |id, slot, key| {
            if obs_window::recently_saved(slot) {
                FlyoutButton::new(id, loc::t("ObsWindowSaved").to_owned(), true)
                    .with_glyph(CHECK_GLYPH)
            } else {
                FlyoutButton::new(id, loc::t(key), false).with_glyph(SAVE_GLYPH)
            }
        };
        blocks.push(FlyoutBlock::ButtonBar(vec![
            save(OBS_SAVE_MAIN_ID, ObsSlot::Main, "ObsWindowSaveMain"),
            save(OBS_SAVE_SECOND_ID, ObsSlot::Second, "ObsWindowSaveSecond"),
        ]));
    }
}

/// Handles a window button; `None` when `id` is not one.
fn window_click(id: u32) -> Option<bool> {
    use crate::obs_window::{self, ObsSlot};
    match id {
        OBS_PLACE_MAIN_ID => obs_window::place(ObsSlot::Main),
        OBS_PLACE_SECOND_ID => obs_window::place(ObsSlot::Second),
        OBS_SAVE_MAIN_ID => return Some(obs_window::save_current(ObsSlot::Main)),
        OBS_SAVE_SECOND_ID => return Some(obs_window::save_current(ObsSlot::Second)),
        _ => return None,
    }
    Some(false)
}

/// Handles a flyout button; `true` when the flyout should be rebuilt.
pub fn obs_click(id: u32) -> bool {
    window_click(id).unwrap_or(false)
}
