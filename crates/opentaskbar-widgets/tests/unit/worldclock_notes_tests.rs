use std::collections::HashSet;

use opentaskbar_core::settings::DockSettings;

use super::*;

#[test]
fn worldclock_catalog_has_at_least_24_unique_cities_and_defaults() {
    assert!(
        WORLD_CITIES.len() >= 24,
        "expected >= 24 built-in cities, got {}",
        WORLD_CITIES.len()
    );
    let mut ids = HashSet::new();
    let mut codes = HashSet::new();
    for city in WORLD_CITIES {
        assert!(ids.insert(city.id), "duplicate city id {}", city.id);
        assert!(codes.insert(city.code), "duplicate city code {}", city.code);
        assert_eq!(
            city.code.len(),
            3,
            "city code {} must be 3 chars",
            city.code
        );
        assert_ne!(city.name, "");
        assert_ne!(city.windows_tz_id, "");
    }
    for default_id in DEFAULT_WORLDCLOCK_CITIES {
        assert!(
            find_world_city(default_id).is_some(),
            "missing default city {default_id}"
        );
    }
}

#[test]
fn tracked_world_cities_honors_settings_deduplicates_and_falls_back() {
    let mut settings = DockSettings::default();
    let defaults: Vec<&str> = tracked_world_cities(&settings)
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(defaults, ["istanbul", "london", "new_york", "tokyo"]);

    settings.worldclock_cities = vec![
        "tokyo".to_owned(),
        "NYC".to_owned(),
        "tokyo".to_owned(),
        "nonexistent_city".to_owned(),
        "mumbai".to_owned(),
    ];
    let custom: Vec<&str> = tracked_world_cities(&settings)
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(custom, ["tokyo", "new_york", "mumbai"]);

    // All-invalid watchlist falls back cleanly to defaults.
    settings.worldclock_cities = vec!["invalid_city".to_owned()];
    let fallback: Vec<&str> = tracked_world_cities(&settings)
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(fallback, ["istanbul", "london", "new_york", "tokyo"]);
}

#[test]
fn city_time_math_handles_offsets_half_hours_year_rollover_and_relative_days() {
    let nyc = find_world_city("new_york").expect("nyc");
    let london = find_world_city("london").expect("london");
    let mumbai = find_world_city("mumbai").expect("mumbai");
    let tokyo = find_world_city("tokyo").expect("tokyo");

    // 2025-12-31 22:00 UTC, machine local at UTC+0.
    let utc_late = unix_days_from_civil(2025, 12, 31) * 86_400 + 22 * 3600;
    let nyc_late = city_time_at_utc(nyc, utc_late, 0, -300);
    assert_eq!(
        (nyc_late.year, nyc_late.month, nyc_late.day),
        (2025, 12, 31)
    );
    assert_eq!((nyc_late.hour, nyc_late.minute), (17, 0));
    assert_eq!(nyc_late.relative_day, RelativeDay::Today);
    assert!(!nyc_late.is_night);
    assert_eq!(nyc_late.utc_offset_label(), "UTC-5");

    let tokyo_late = city_time_at_utc(tokyo, utc_late, 0, 540);
    assert_eq!(
        (tokyo_late.year, tokyo_late.month, tokyo_late.day),
        (2026, 1, 1)
    );
    assert_eq!((tokyo_late.hour, tokyo_late.minute), (7, 0));
    assert_eq!(tokyo_late.relative_day, RelativeDay::Tomorrow);
    assert!(!tokyo_late.is_night);
    assert_eq!(tokyo_late.utc_offset_label(), "UTC+9");

    // Half-hour zone: Mumbai UTC+5:30 at 2025-12-31 22:00 UTC -> 2026-01-01 03:30.
    let mumbai_late = city_time_at_utc(mumbai, utc_late, 0, 330);
    assert_eq!(
        (mumbai_late.year, mumbai_late.month, mumbai_late.day),
        (2026, 1, 1)
    );
    assert_eq!((mumbai_late.hour, mumbai_late.minute), (3, 30));
    assert_eq!(mumbai_late.relative_day, RelativeDay::Tomorrow);
    assert!(mumbai_late.is_night);
    assert_eq!(mumbai_late.utc_offset_label(), "UTC+5:30");

    // 2024-03-01 02:00 UTC (leap year!), machine local at UTC+0 -> New York is 2024-02-29 21:00 (Yesterday!).
    let utc_leap = unix_days_from_civil(2024, 3, 1) * 86_400 + 2 * 3600;
    let nyc_leap = city_time_at_utc(nyc, utc_leap, 0, -300);
    assert_eq!((nyc_leap.year, nyc_leap.month, nyc_leap.day), (2024, 2, 29));
    assert_eq!((nyc_leap.hour, nyc_leap.minute), (21, 0));
    assert_eq!(nyc_leap.relative_day, RelativeDay::Yesterday);
    assert!(nyc_leap.is_night);

    let lon_leap = city_time_at_utc(london, utc_leap, 0, 0);
    assert_eq!(lon_leap.relative_day, RelativeDay::Today);
    assert_eq!(lon_leap.utc_offset_label(), "UTC+0");
    assert_eq!(lon_leap.formatted_time(true), "02:00");
}

#[test]
fn world_clock_day_night_and_time_formatting_boundaries() {
    for hour in 0..24u8 {
        let expected_night = !(6..19).contains(&hour);
        assert_eq!(world_clock_is_night(hour), expected_night, "hour={hour}");
    }
    assert_eq!(format_world_time(0, 5, true), "00:05");
    assert_eq!(format_world_time(14, 10, true), "14:10");
    assert!(format_world_time(0, 5, false).starts_with("12:05 "));
    assert!(format_world_time(14, 10, false).starts_with("2:10 "));
    assert_eq!(format_utc_offset(0), "UTC+0");
    assert_eq!(format_utc_offset(180), "UTC+3");
    assert_eq!(format_utc_offset(-300), "UTC-5");
    assert_eq!(format_utc_offset(330), "UTC+5:30");
}

#[test]
fn local_utc_offset_handles_zones_above_utc_plus_12_and_minute_skew() {
    use windows_sys::Win32::Foundation::SYSTEMTIME;

    let st = |y, m, d, h, min| SYSTEMTIME {
        wYear: y,
        wMonth: m,
        wDayOfWeek: 0,
        wDay: d,
        wHour: h,
        wMinute: min,
        wSecond: 0,
        wMilliseconds: 0,
    };

    // Auckland NZDT (+13:00 = +780m): local next day 01:30 vs UTC 12:30.
    assert_eq!(
        utc_offset_minutes_from_system_times(st(2026, 12, 8, 1, 30), st(2026, 12, 7, 12, 30)),
        780
    );
    // Chatham Islands (+12:45 = +765m).
    assert_eq!(
        utc_offset_minutes_from_system_times(st(2026, 12, 8, 1, 15), st(2026, 12, 7, 12, 30)),
        765
    );
    // Kiritimati (+14:00 = +840m).
    assert_eq!(
        utc_offset_minutes_from_system_times(st(2026, 12, 8, 2, 0), st(2026, 12, 7, 12, 0)),
        840
    );
    // Pago Pago (-11:00 = -660m): local previous day 13:00 vs UTC 00:00.
    assert_eq!(
        utc_offset_minutes_from_system_times(st(2026, 12, 6, 13, 0), st(2026, 12, 7, 0, 0)),
        -660
    );
    // 1-minute boundary skew between consecutive GetLocalTime/GetSystemTime calls rounds cleanly.
    assert_eq!(
        utc_offset_minutes_from_system_times(st(2026, 12, 8, 1, 29), st(2026, 12, 7, 12, 30)),
        780
    );
}
