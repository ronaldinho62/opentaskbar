//! Media widget flyout builder (`DockFlyout` presentation adapter over `opentaskbar_widgets::media_ext`).

use opentaskbar_core::i18n as loc;
use opentaskbar_core::settings::DockSettings;

use std::cell::RefCell;
use std::sync::Arc;

use crate::dock::dynamic_island::SurfaceAtmosphere;
use crate::ui::flyout::{BarTone, FlyoutBlock, FlyoutSpec};

use super::media_ext::{AudioAppSession, MediaDetails, format_time, progress_ratio, seek_ratio};

type CoverPixels = Arc<(u32, u32, Vec<u8>)>;

thread_local! {
    /// Last cover and its wash color, so live ticks do not re-sample the same artwork.
    static COVER_TINT: RefCell<Option<(CoverPixels, Option<(u8, u8, u8)>)>> =
        const { RefCell::new(None) };
}

/// Most vivid of the cover's dominant colors, or `None` for a monochrome cover.
fn cover_tint(details: &MediaDetails) -> Option<(u8, u8, u8)> {
    let pixels = details.cover_pixels.clone().or_else(|| {
        details
            .cover_path
            .as_ref()
            .and_then(|path| super::widget_icons::load_bgra(std::path::Path::new(path)))
    })?;
    COVER_TINT.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((cached, tint)) = cache.as_ref()
            && (Arc::ptr_eq(cached, &pixels) || cached.2 == pixels.2)
        {
            return *tint;
        }
        let (w, h, bgra) = &*pixels;
        let tint = super::media_ambient::extract_ambient_palette(*w, *h, bgra)
            .filter(|palette| !palette.is_monochrome)
            .and_then(|palette| {
                palette.colors.into_iter().max_by_key(|&(r, g, b)| {
                    let hi = r.max(g).max(b);
                    let lo = r.min(g).min(b);
                    hi - lo
                })
            });
        *cache = Some((pixels, tint));
        tint
    })
}

/// Full media flyout: cover + tint header, C2 `SeekSlider`, transport controls, vertical volume
/// section and interactive per-app sessions.
pub fn build_media_flyout(
    details: &MediaDetails,
    sessions: &[AudioAppSession],
    settings: &DockSettings,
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
    // Icon transport row as music players draw it: previous, a filled play / pause
    // disc, next.
    blocks.push(FlyoutBlock::TransportBar(vec![
        (1, 0xE892, false),
        (2, if details.playing { 0xE769 } else { 0xE768 }, true),
        (3, 0xE893, false),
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
        atmosphere: (settings.media_color_intensity() > 0 && !details.title.is_empty())
            .then(|| cover_tint(details))
            .flatten()
            .map(|rgb| SurfaceAtmosphere::MediaCover { rgb }),
        title: loc::t("DynamicIslandShortMedia"),
        subtitle: None,
        width_dips: 312.0,
        blocks,
    }
}
