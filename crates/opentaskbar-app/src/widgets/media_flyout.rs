//! Media widget flyout builder (`DockFlyout` presentation adapter over `opentaskbar_widgets::media_ext`).

use opentaskbar_core::i18n as loc;
use opentaskbar_core::settings::DockSettings;

use crate::ui::flyout::{BarTone, FlyoutBlock, FlyoutSpec};

use super::media_ext::{AudioAppSession, MediaDetails, format_time, progress_ratio, seek_ratio};

/// Full media flyout: cover + tint header, C2 `SeekSlider`, transport controls, vertical volume
/// section and interactive per-app sessions.
pub fn build_media_flyout(
    details: &MediaDetails,
    sessions: &[AudioAppSession],
    _settings: &DockSettings,
) -> FlyoutSpec {
    // Player-style header: large centered cover (music-note placeholder without artwork).
    const COVER_DIPS: f32 = 160.0;
    let mut blocks = Vec::new();
    if !details.title.is_empty() {
        blocks.push(FlyoutBlock::Image {
            glyph: 0xE93C, // MusicNote
            path: details.cover_path.clone(),
            pixels: details.cover_pixels.clone(),
            size_dips: COVER_DIPS,
            centered: true,
        });
    }
    blocks.push(FlyoutBlock::Hero {
        value: if details.title.is_empty() {
            loc::t("MediaNothingPlaying")
        } else {
            details.title.clone()
        },
        caption: if details.title.is_empty() {
            Some(loc::t("MediaStartPlaybackHint"))
        } else if !details.artist.is_empty() {
            Some(details.artist.clone())
        } else if !details.app_name.is_empty() {
            Some(details.app_name.clone())
        } else {
            None
        },
        centered: true,
        large: false,
        right_meta: None,
    });
    if details.timeline_status.is_ready() && details.duration_secs_f64 > 0.0 {
        let ratio = progress_ratio(details.position_secs_f64, details.duration_secs_f64);
        if details.can_seek {
            // C2 FlyoutBlock::SeekSlider + LiveEvent::Seek.
            blocks.push(FlyoutBlock::SeekSlider {
                id: 50,
                label: String::new(),
                position_secs: details.position_secs as u32,
                duration_secs: details.duration_secs as u32,
                ratio,
            });
        } else {
            blocks.push(FlyoutBlock::ProgressBar {
                label: format_time(details.position_secs),
                value_text: format_time(details.duration_secs),
                ratio,
                tone: BarTone::Accent,
            });
        }
        if details.can_seek {
            blocks.push(FlyoutBlock::StatRow {
                label: format_time(details.position_secs),
                value: format_time(details.duration_secs),
            });
        }
    } else if details.timeline_status.is_live() {
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("MediaLive"),
            value: if details.position_secs > 0 {
                format_time(details.position_secs)
            } else {
                String::new()
            },
        });
    } else if details.duration_secs > 0 {
        // Legacy callers populating only `duration_secs` without `timeline_status`.
        blocks.push(FlyoutBlock::SeekSlider {
            id: 50,
            label: String::new(),
            position_secs: details.position_secs as u32,
            duration_secs: details.duration_secs as u32,
            ratio: seek_ratio(details.position_secs, details.duration_secs),
        });
        blocks.push(FlyoutBlock::StatRow {
            label: format_time(details.position_secs),
            value: format_time(details.duration_secs),
        });
    }
    blocks.push(FlyoutBlock::ButtonBar(vec![
        (1, loc::t("MediaPrevious"), false),
        (
            2,
            if details.playing {
                loc::t("FocusPause")
            } else {
                loc::t("MediaPlay")
            },
            true,
        ),
        (3, loc::t("MediaNext"), false),
    ]));

    // Vertical volume popover (`MediaWidget.VolumeFlyout`), stacked as an AudioSliderSection.
    blocks.push(FlyoutBlock::Separator);
    blocks.push(FlyoutBlock::AudioSliderSection {
        label: loc::t("Volume"),
        device_name: details.app_name.clone(),
        value_text: if details.muted {
            loc::t("AudioMuted")
        } else {
            super::format_percent(details.volume)
        },
        ratio: details.volume as f32 / 100.0,
        muted: details.muted,
        mute_id: 60,
        device_id: None,
        slider_id: 51,
        icon: None,
        compact: false,
    });

    // Per-app session volumes (reference per-app mixer). Slider/mute ids start at 120 so they never
    // collide with the transport / master volume ids above.
    if !sessions.is_empty() {
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("MediaAppVolumes"),
            value: String::new(),
        });
        for (i, session) in sessions.iter().take(6).enumerate() {
            let slot = i as u32;
            let icon = session
                .exe_path
                .as_deref()
                .and_then(crate::platform::icon_cache::process_flyout_icon);
            blocks.push(FlyoutBlock::AudioSliderSection {
                label: String::new(),
                device_name: session.app_name.clone(),
                value_text: if session.muted {
                    loc::t("AudioMuted")
                } else {
                    super::format_percent(session.volume)
                },
                ratio: session.volume as f32 / 100.0,
                muted: session.muted,
                mute_id: 120 + slot * 2,
                device_id: None,
                slider_id: 121 + slot * 2,
                icon,
                compact: true,
            });
        }
        if sessions.len() > 6 {
            blocks.push(FlyoutBlock::Note(format!("+{}", sessions.len() - 6)));
        }
    }
    FlyoutSpec {
        atmosphere: None,
        title: loc::t("DynamicIslandShortMedia"),
        subtitle: None,
        width_dips: 312.0,
        blocks,
    }
}
