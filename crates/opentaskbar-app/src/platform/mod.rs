//! Windows platform interop, app pin discovery, background icon extraction,
//! update checks, notifications and vendor integrations.
//!
//! Core Win32/WinRT platform modules live in the standalone `opentaskbar-platform`
//! crate (zero `gpui` dependency) and are re-exported here alongside the small
//! set of app-coupled modules (`theme_packs`, `update`, `win32`).

pub use opentaskbar_platform::{
    brightness, core_audio, cursor_auth, explorer_tray, http, hud_monitor, icon_pack, json_ext,
    jumplist, live_tray, logon_task, notification_listener, pins, privacy_dots, radio, render_mode,
    shell_files, shell_shortcuts_ex, start_menu_state, startup_registration, taskbar_overlay,
    taskbar_pin_monitor, toast, tray_host, win32_ex, win32_helpers, wireless_battery,
};

pub mod command_bridge;
pub mod gpu_preference;
pub mod launcher_compat;

pub mod country_city {
    pub use opentaskbar_platform::country_city::*;

    /// Resolves an explicit location fix off the UI thread into `(country, city)`
    /// plus the fix itself as a precise weather place, when its coordinates are usable.
    pub fn resolve_detected_location(
        sample: GeolocationSample,
    ) -> Option<(
        String,
        String,
        Option<opentaskbar_core::settings::WeatherPlace>,
    )> {
        let (country, city) = sample.resolve_with(|lat, lon, lang| {
            crate::widgets::telemetry::reverse_geocode(lat, lon, lang)
                .map(|geo| (geo.country, geo.name))
        })?;
        let place = opentaskbar_core::settings::WeatherPlace {
            name: city.clone(),
            latitude: sample.latitude,
            longitude: sample.longitude,
        };
        // Some civic-address providers report no position (0, 0).
        let has_fix = place.latitude != 0.0 || place.longitude != 0.0;
        Some((
            country,
            city,
            (has_fix && place.is_valid()).then_some(place),
        ))
    }
}

pub mod icon_cache {
    pub use opentaskbar_platform::icon_cache::*;

    /// Converts a cached process executable icon directly into a `FlyoutIcon`.
    pub fn process_flyout_icon(exe_path: &str) -> Option<crate::ui::flyout::FlyoutIcon> {
        let raw = opentaskbar_platform::icon_cache::extract_process_icon_cached(exe_path)?;
        Some(crate::ui::flyout::FlyoutIcon {
            width: raw.width,
            height: raw.height,
            bgra: raw.pixels.to_vec(),
        })
    }
}

pub mod theme_packs;
pub mod update;
pub mod uri_protocol;
pub mod volume_watch;
pub mod win32;
