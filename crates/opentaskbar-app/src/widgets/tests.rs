use super::*;

const EXPECTED_BUILTIN_CATALOG_WIDGETS: &[(&str, &str)] = &[
    ("clock", "Time & Weather"),
    ("prayer", "Time & Weather"),
    ("weather", "Time & Weather"),
    ("dayprogress", "Time & Weather"),
    ("stopwatch", "Time & Weather"),
    ("countdown", "Time & Weather"),
    ("stats", "System & Hardware"),
    ("netspeed", "System & Hardware"),
    ("battery", "System & Hardware"),
    ("bluetoothbattery", "System & Hardware"),
    ("storage", "System & Hardware"),
    ("aiusage_claude", "AI Quotas"),
    ("aiusage_codex", "AI Quotas"),
    ("aiusage_opencode", "AI Quotas"),
    ("aiusage_copilot", "AI Quotas"),
    ("aiusage_deepseek", "AI Quotas"),
    ("aiusage_ollama", "AI Quotas"),
    ("aiusage_kimi", "AI Quotas"),
    ("aiusage_openrouter", "AI Quotas"),
    ("aiusage_cursor", "AI Quotas"),
    ("dev_resend", "Developer"),
    ("dev_linear", "Developer"),
    ("dev_supabase", "Developer"),
    ("dev_github_notifications", "Developer"),
    ("dev_github_activity", "Developer"),
    ("dev_github_overview", "Developer"),
    ("dev_leetcode", "Developer"),
    ("media", "Media & Controls"),
    ("audio", "Media & Controls"),
    ("quicksettings", "Media & Controls"),
    ("keyboard", "Media & Controls"),
    ("focus", "Productivity"),
    ("stickynotes", "Productivity"),
    ("screenshot", "Productivity"),
];

#[test]
fn builtin_catalog_entries_have_valid_categories() {
    let catalog: Vec<_> = registry::BUILTINS
        .iter()
        .filter(|widget| widget.catalog)
        .collect();
    let expected_ids: std::collections::HashSet<_> = EXPECTED_BUILTIN_CATALOG_WIDGETS
        .iter()
        .map(|(id, _)| *id)
        .collect();
    let actual_ids: std::collections::HashSet<_> = catalog.iter().map(|widget| widget.id).collect();

    assert_eq!(
        catalog.len(),
        actual_ids.len(),
        "built-in catalog contains duplicate IDs"
    );
    assert_eq!(
        actual_ids, expected_ids,
        "built-in catalog IDs differ from the expected inventory"
    );

    for &(id, expected_category) in EXPECTED_BUILTIN_CATALOG_WIDGETS {
        let widget = registry::BUILTINS
            .iter()
            .find(|widget| widget.id == id)
            .expect("expected built-in descriptor must exist");
        assert!(widget.catalog, "{id} must be a catalog entry");
        assert!(widget.dock_descriptor, "{id} must have a dock descriptor");
        assert!(!widget.virtual_widget, "{id} must be a standard widget");
        assert_eq!(
            widget.category, expected_category,
            "wrong category for {id}"
        );
        assert!(
            WIDGET_CATEGORIES.contains(&widget.category),
            "unknown category {} for {}",
            widget.category,
            widget.id
        );
        assert!(widget.width_dips >= 48.0);
    }
    assert!(widget_descriptor("clock").is_some());
    assert!(widget_descriptor("aiusage_claude").is_some());
    assert!(widget_descriptor("aiusage_cursor").is_some());
    assert!(widget_descriptor("bluetoothbattery").is_some());
    assert!(widget_descriptor("dayprogress").is_some());
    assert!(widget_descriptor("keyboard").is_some());
}

#[test]
fn flyout_gate_covers_every_flyout_widget() {
    // Derived from the descriptor table so a newly added flyout widget is covered
    // automatically; AI providers and custom widgets have their own dispatch branches.
    for w in registry::BUILTINS {
        // Media keeps its catalog descriptor flag but is explicitly excluded from the
        // flyout gate (body clicks are handled directly).
        let expected = w.has_flyout && w.id != "media";
        assert_eq!(
            widget_has_flyout(w.id),
            expected,
            "descriptor/gate mismatch for {}",
            w.id
        );
        assert_eq!(widget_has_flyout(&w.id.to_uppercase()), expected);
    }
    assert!(!widget_has_flyout("media"));
    assert!(widget_has_flyout("keyboard"));
    for ai in telemetry::AI_PROVIDERS {
        assert!(
            !widget_has_flyout(ai.id),
            "{} should not have a flyout",
            ai.id
        );
    }
    assert!(widget_has_flyout("CUSTOM:demo"));
    for disabled in ["battery", "unknown"] {
        assert!(
            !widget_has_flyout(disabled),
            "{disabled} should not have a flyout"
        );
    }
}

#[test]
fn calendar_cell_mapping_follows_culture_first_day() {
    // 2024-01-01 was a Monday (.NET weekday 1).
    // en-US: Sunday-first -> one leading blank.
    let en_us = 0;
    assert_eq!(telemetry::calendar_leading_blanks(en_us, 1), 1);
    assert_eq!(
        WidgetRuntime::calendar_cell_date(2024, 1, 0, en_us),
        (2023, 12, 31)
    );
    assert_eq!(
        WidgetRuntime::calendar_cell_date(2024, 1, 1, en_us),
        (2024, 1, 1)
    );
    // Arabic: Saturday-first -> two leading blanks.
    let ar_sa = 6;
    assert_eq!(telemetry::calendar_leading_blanks(ar_sa, 1), 2);
    assert_eq!(
        WidgetRuntime::calendar_cell_date(2024, 1, 0, ar_sa),
        (2023, 12, 30)
    );
    assert_eq!(
        WidgetRuntime::calendar_cell_date(2024, 1, 2, ar_sa),
        (2024, 1, 1)
    );
    // Monday-first (de-DE) keeps the historical no-blank mapping for Monday.
    assert_eq!(telemetry::calendar_leading_blanks(1, 1), 0);
    assert_eq!(
        WidgetRuntime::calendar_cell_date(2024, 1, 0, 1),
        (2024, 1, 1)
    );
}

#[test]
fn calendar_cell_mapping_handles_sunday_first_months_and_month_edges() {
    // 2023-10-01 was a Sunday: no blanks in en-US, six in Monday-first.
    assert_eq!(telemetry::weekday_of(2023, 10, 1), 0);
    assert_eq!(telemetry::calendar_leading_blanks(0, 0), 0);
    assert_eq!(telemetry::calendar_leading_blanks(1, 0), 6);
    assert_eq!(
        WidgetRuntime::calendar_cell_date(2023, 10, 0, 0),
        (2023, 10, 1)
    );
    assert_eq!(
        WidgetRuntime::calendar_cell_date(2023, 10, 0, 1),
        (2023, 9, 25)
    );
    // Trailing cells still roll into the next month.
    assert_eq!(
        WidgetRuntime::calendar_cell_date(2024, 1, 32, 0),
        (2024, 2, 1)
    );
    assert!(telemetry::first_day_of_week() <= 6);
}

#[test]
fn hover_does_not_request_settings_reload() {
    // WS-1 regression: opening a flyout on hover (no live user event) must
    // never report "settings changed" to the dock, even for the
    // bluetoothbattery widget that used to return `true` unconditionally.
    assert!(!WidgetRuntime::flyout_settings_changed(
        "bluetoothbattery",
        false
    ));
    assert!(!WidgetRuntime::flyout_settings_changed(
        "quicksettings",
        false
    ));
    assert!(!WidgetRuntime::flyout_settings_changed("stats", false));
    // Real click/commit paths keep the previous save + live-reload behaviour.
    assert!(WidgetRuntime::flyout_settings_changed(
        "bluetoothbattery",
        true
    ));
    assert!(WidgetRuntime::flyout_settings_changed(
        "quicksettings",
        true
    ));
    // Widgets without a click-driven settings mutation never request a reload.
    assert!(!WidgetRuntime::flyout_settings_changed("stats", true));
}

#[test]
fn widget_poll_snapshot_has_one_second_ttl() {
    assert_eq!(POLL_TTL, std::time::Duration::from_secs(1));
    let now = Instant::now();
    let mut snap = WidgetPollSnapshot::with_samples(Vec::new(), "EN".to_owned(), now);
    assert!(snap.is_fresh(now + std::time::Duration::from_millis(900)));
    assert!(!snap.is_fresh(now + POLL_TTL));
    // A subsequent refresh produces an empty drive list without touching the cache timestamp.
    snap.drives.clear();
    assert_eq!(snap.keyboard_code, "EN");
}

#[test]
fn long_pause_advances_timers_by_real_elapsed_time() {
    let mut runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    runtime.stopwatch_running = true;
    runtime.countdown_running = true;
    runtime.countdown_remaining_secs = 3600;
    // Display off / session lock for 10 minutes, then a single resume tick.
    runtime.advance_timers(&settings, 600.0);
    assert_eq!(runtime.stopwatch_secs, 600);
    assert_eq!(runtime.countdown_remaining_secs, 3000);
    // Garbage input never advances anything.
    runtime.advance_timers(&settings, f64::NAN);
    runtime.advance_timers(&settings, -5.0);
    assert_eq!(runtime.stopwatch_secs, 600);
    runtime.advance_timers(&settings, f64::INFINITY);
    assert_eq!(runtime.countdown_remaining_secs, 3000);
}

#[test]
fn long_focus_pause_matches_regular_progression() {
    for break_minutes in [0, 5] {
        let initial = FocusSession {
            running: true,
            break_minutes,
            ..FocusSession::default()
        };
        let elapsed = (initial.focus_minutes + break_minutes) * 60 * 100 + 300;
        let mut expected = initial.clone();
        let event = expected.tick(elapsed);
        let mut resumed = initial;
        assert_eq!(advance_focus(&mut resumed, elapsed), event);
        assert_eq!(resumed.phase, expected.phase);
        assert_eq!(resumed.remaining_secs, expected.remaining_secs);
        assert_eq!(resumed.sessions_completed, expected.sessions_completed);
        assert_eq!(resumed.session_number, expected.session_number);
        assert_eq!(resumed.focus_minutes_total, expected.focus_minutes_total);
    }
}

#[test]
fn animation_tick_does_not_change_poll_snapshot() {
    let mut runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    let before = runtime.poll_snapshot.sampled_at();
    runtime.poll_snapshot.refresh();
    let after = runtime.poll_snapshot.sampled_at();
    assert!(!runtime.animation_tick(&settings));
    assert_eq!(runtime.poll_snapshot.sampled_at(), after);
    assert_ne!(before, after);
}

#[test]
fn fast_ticks_accumulate_into_whole_seconds_with_centisecond_carry() {
    let mut runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    runtime.stopwatch_running = true;
    runtime.countdown_running = true;
    runtime.countdown_remaining_secs = 10;
    for _ in 0..60 {
        runtime.advance_timers(&settings, 0.016);
    }
    assert_eq!(
        runtime.stopwatch_secs, 0,
        "0.96 s must not become a second yet"
    );
    assert_eq!(runtime.stopwatch_cs, 96);
    assert_eq!(runtime.countdown_remaining_secs, 10);
    runtime.advance_timers(&settings, 0.05);
    assert_eq!(runtime.stopwatch_secs, 1);
    assert_eq!(runtime.stopwatch_cs, 1);
    assert_eq!(runtime.countdown_remaining_secs, 9);
    let before = (runtime.stopwatch_secs, runtime.stopwatch_cs);
    assert!(!runtime.animation_tick(&settings));
    assert_eq!((runtime.stopwatch_secs, runtime.stopwatch_cs), before);
}

#[test]
fn focus_secondary_click_resets_the_shared_session() {
    let mut runtime = WidgetRuntime::default();
    runtime.focus.with_mut(|s| {
        s.running = true;
        s.remaining_secs = 1;
    });
    runtime.focus_running = true;
    runtime.focus_remaining_secs = 1;
    let mut settings = DockSettings::default();
    assert!(matches!(
        runtime.handle_secondary_click("focus", &mut settings),
        Some(DirectClickOutcome::Handled)
    ));
    let snap = runtime.focus.snapshot();
    assert!(!snap.running);
    assert_eq!(snap.remaining_secs, snap.focus_minutes * 60);
    assert_eq!(runtime.focus_remaining_secs, snap.remaining_secs);
    assert_eq!(runtime.focus_running, snap.running);
}

#[test]
fn weather_override_is_shared_by_chip_flyout_and_tooltip() {
    let mut settings = DockSettings::default();
    settings
        .extra
        .insert("WeatherUnit".into(), serde_json::json!("Fahrenheit"));
    let snap = telemetry::WeatherCache {
        temp_c_val: Some(0.0),
        feels_like_c_val: Some(10.0),
        today_hi_c: Some(5.0),
        today_lo_c: Some(-5.0),
        city: "Izmir".to_owned(),
        ..Default::default()
    };
    let (temp, feels, range) = weather_display(&snap, &settings);
    assert_eq!(temp, "32°F");
    assert_eq!(feels, "50°F");
    assert_eq!(range, "41°F / 23°F");
    let runtime = WidgetRuntime::default();
    *runtime.weather.lock().unwrap() = snap;
    let chip = runtime.chip_spec("weather", &settings, true);
    let WidgetChipSpec::Weather {
        temp, today_range, ..
    } = chip
    else {
        panic!("expected weather chip");
    };
    assert_eq!(temp, "32°F");
    assert_eq!(today_range.as_deref(), Some("41°F / 23°F"));
}

#[test]
fn tooltip_cache_invalidates_on_settings_change() {
    let mut runtime = WidgetRuntime::default();
    let mut settings = DockSettings {
        weather_city: "Izmir".to_owned(),
        ..Default::default()
    };
    let _ = runtime.hover_tooltip("weather", None, &settings);
    let first_key = runtime.tooltip_text.as_ref().unwrap().settings_key.clone();
    settings.weather_city = "Ankara".to_owned();
    let _ = runtime.hover_tooltip("weather", None, &settings);
    let second_key = runtime.tooltip_text.as_ref().unwrap().settings_key.clone();
    assert_ne!(first_key, second_key);
    assert!(second_key.contains("Ankara"));
}

#[test]
fn live_stats_tick_keeps_the_cached_top_process_list() {
    let mut runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    let stamp = Instant::now();
    runtime.last_stats_top = Some(stamp);
    let _ = runtime.live_spec("stats", &settings, true);
    assert_eq!(runtime.last_stats_top, Some(stamp));
}

#[test]
fn stats_top_processes_back_off_while_the_flyout_is_closed() {
    // Interval selection: fast while the Stats flyout is open, slow otherwise.
    assert_eq!(
        WidgetRuntime::stats_top_process_interval(true),
        Duration::from_secs(5)
    );
    assert_eq!(
        WidgetRuntime::stats_top_process_interval(false),
        Duration::from_mins(1)
    );

    let mut runtime = WidgetRuntime::default();
    let stamp = Instant::now()
        .checked_sub(Duration::from_secs(6))
        .expect("now is well after the Unix epoch");
    runtime.last_stats_top = Some(stamp);
    // Flyout closed: 6 s is far below the 60 s background interval - no resample spawn,
    // and the TTL early return must not leave `in_flight` wedged set.
    runtime.sample_top_processes_async(Instant::now());
    assert_eq!(runtime.last_stats_top, Some(stamp));
    assert!(!runtime.stats_top_in_flight.load(Ordering::Acquire));

    // A live handle that has not been detached counts as an open flyout.
    let handle = flyout::LiveUpdateHandle::new();
    if let Ok(mut slot) = runtime.stats_live_update.lock() {
        *slot = Some(handle);
    }
    assert!(runtime.stats_flyout_open());
}

#[test]
fn bluetooth_summary_pairs_reuse_the_cache_until_the_revision_moves() {
    let runtime = WidgetRuntime::default();
    let first = runtime.wireless_battery_summary_pairs();
    assert_eq!(first, [] as [(std::string::String, u8); 0]);
    // Same (empty) revision: the cached Vec is reused verbatim.
    assert_eq!(runtime.wireless_battery_summary_pairs(), first);
}

#[test]
fn media_runtime_exposes_timeline_position_without_rebuilding_state() {
    let mut runtime = WidgetRuntime::default();
    let mut snapshot = telemetry::MediaSessionSnapshot::default();
    snapshot.title = "Song".into();
    snapshot.artist = "Artist".into();
    snapshot.playing = true;
    snapshot.position_secs = 10;
    snapshot.duration_secs = 100;
    {
        let mut guard = runtime.media_session.lock().unwrap();
        *guard = snapshot;
    }
    let sample = media_ext::timeline_from_snapshot(
        &runtime.media_session.lock().unwrap(),
        runtime.timeline_epoch,
    );
    runtime
        .media_timeline
        .update(sample, 1.0, runtime.now_secs(), runtime.now_secs());
    let shown = runtime.media_snapshot().position_secs;
    assert!(
        shown >= 10,
        "extrapolated position must not rewind the SMTC sample"
    );
}

fn wireless_sample(id: &str, level_01: f32, stale: bool) -> wireless_battery::WirelessReading {
    wireless_battery::WirelessReading {
        id: id.to_owned(),
        name: "Arctis Nova Pro Wireless".to_owned(),
        level_01,
        sampled_at: Instant::now(),
        is_connected: !stale,
        is_charging: true,
        source: wireless_battery::BatterySource::SteelSeriesHid,
        stale,
        device_kind: wireless_battery::WirelessDeviceKind::Headphones,
        secondary_level: Some(0.5),
    }
}

#[test]
fn wireless_rows_carry_every_sample_field_together() {
    let row = wireless_reading_to_row(wireless_sample("hid:1038:12E0:A", 0.75, false))
        .expect("known level");
    assert_eq!(row.percent, 75);
    assert_eq!(row.secondary_level, Some(50));
    assert!(row.sampled_at.is_some());
    assert!(row.is_live() && row.charging);
    assert_eq!(row.kind, BluetoothDeviceKind::Headphones);

    // A retained last-known row is not live and never "charging".
    let stale = wireless_reading_to_row(wireless_sample("hid:1038:12E0:B", 0.75, true))
        .expect("known level");
    assert!(!stale.is_live() && !stale.charging);

    // Unknown charge is dropped rather than rendered as 0%.
    assert!(wireless_reading_to_row(wireless_sample("hid:1038:12E0:C", -1.0, false)).is_none());
}

#[test]
fn wireless_ignore_binds_to_the_stable_id() {
    let a = wireless_reading_to_row(wireless_sample("hid:1038:12E0:A", 0.5, false)).unwrap();
    let b = wireless_reading_to_row(wireless_sample("hid:1038:12E0:B", 0.5, false)).unwrap();
    let ignored = vec![a.id.clone()];
    assert!(bt_is_ignored(&ignored, &a));
    assert!(
        !bt_is_ignored(&ignored, &b),
        "same-name device must stay visible"
    );
}

#[test]
fn wireless_pnp_fallback_respects_disabled_vendors_and_ignores() {
    let mut settings = DockSettings::default();
    assert!(should_run_pnp_fallback(&settings, true, false));
    // Native Bluetooth saw a device (e.g. hidden via ignore list): skip the fallback.
    assert!(!should_run_pnp_fallback(&settings, true, true));
    // Explicitly disabling Bluetooth must also suppress the PnP fallback.
    settings.set_wireless_disabled_vendors(vec!["bluetooth".to_owned()]);
    assert!(!should_run_pnp_fallback(&settings, true, false));

    let mut policy_settings = DockSettings::default();
    policy_settings
        .ignored_wireless_devices
        .push("bt:AABBCCDDEEFF".to_owned());
    policy_settings
        .wireless_device_aliases
        .insert("bt:112233445566".to_owned(), "Work Buds".to_owned());
    let rows = vec![
        BluetoothBatteryDevice::new(
            "bt:AABBCCDDEEFF".to_owned(),
            "Hidden".to_owned(),
            70,
            BluetoothDeviceKind::Headphones,
        ),
        BluetoothBatteryDevice::new(
            "bt:112233445566".to_owned(),
            "Buds".to_owned(),
            85,
            BluetoothDeviceKind::Headphones,
        ),
    ];
    let filtered = filter_pnp_fallback_rows(&policy_settings, rows);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, "bt:112233445566");
    assert_eq!(filtered[0].name, "Work Buds");
}

#[test]
fn wireless_stale_label_formats_percent_and_name_without_double_percent() {
    let pct = format_percent(75);
    let stale_pct = loc::t_fmt("WirelessBatteryStale", &[&pct]);
    assert!(stale_pct.contains("75"));
    assert!(stale_pct.contains('%'));
    assert!(!stale_pct.contains("%%"));

    let stale_name = loc::t_fmt("WirelessBatteryStale", &["AirPods Pro"]);
    assert!(stale_name.contains("AirPods Pro"));
    assert!(!stale_name.contains('%'));
}

#[test]
fn wireless_refresh_guard_clears_queue_and_loading_on_unwind() {
    let queue = Arc::new(Mutex::new(WirelessRefreshQueue {
        in_flight: true,
        pending: Some((DockSettings::default(), true)),
    }));
    let cache = Arc::new(Mutex::new(telemetry::BluetoothBatteryCache {
        loading: true,
        ..Default::default()
    }));
    let live_update = Arc::new(Mutex::new(None));
    let q2 = Arc::clone(&queue);
    let c2 = Arc::clone(&cache);
    let l2 = Arc::clone(&live_update);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _guard = WirelessRefreshGuard {
            queue: q2,
            cache: c2,
            live_update: l2,
            completed: false,
        };
        panic!("simulated worker panic");
    }));
    let q = queue.lock().unwrap();
    assert!(!q.in_flight);
    assert!(q.pending.is_none());
    drop(q);
    assert!(!cache.lock().unwrap().loading);
}

#[test]
fn wireless_poll_cadence_uses_the_validated_range() {
    let mut settings = DockSettings {
        wireless_battery_poll_seconds: 5,
        ..Default::default()
    };
    assert_eq!(wireless_poll_secs(&settings), 15);
    settings.wireless_battery_poll_seconds = 45;
    assert_eq!(wireless_poll_secs(&settings), 45);
}

#[test]
fn bluetooth_threshold_cycles_zero_ten_twenty_thirty() {
    assert_eq!(bt_next_threshold(20), 30);
    assert_eq!(bt_next_threshold(30), 0);
    assert_eq!(bt_next_threshold(0), 10);
    assert_eq!(bt_next_threshold(-1), 0);
}

#[test]
fn gpu_thermal_hysteresis_uses_five_entries_and_two_exits() {
    let mut runtime = WidgetRuntime::default();
    assert_eq!(thermal_band(69), 0);
    assert_eq!(thermal_band(70), 1);
    assert_eq!(thermal_band(85), 2);
    for _ in 0..4 {
        assert_eq!(runtime.update_gpu_thermal(Some(72)), 0);
    }
    assert_eq!(runtime.update_gpu_thermal(Some(72)), 1);
    assert_eq!(runtime.update_gpu_thermal(Some(64)), 1);
    assert_eq!(runtime.update_gpu_thermal(Some(64)), 0);
}

#[test]
fn live_spec_rebuilds_clock_and_stats_from_current_state() {
    let mut runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    let clock = runtime.live_spec("clock", &settings, true);
    assert!(
        clock
            .blocks
            .iter()
            .any(|b| matches!(b, FlyoutBlock::Hero { .. }))
    );
    assert!(
        clock
            .blocks
            .iter()
            .any(|b| matches!(b, FlyoutBlock::CalendarGrid { .. }))
    );
    let stats = runtime.live_spec("stats", &settings, true);
    assert!(
        stats
            .blocks
            .iter()
            .any(|b| matches!(b, FlyoutBlock::Chart { .. }))
    );
    let stopwatch = runtime.live_spec("stopwatch", &settings, true);
    assert_ne!(stopwatch.blocks, [] as [FlyoutBlock; 0]);
    let countdown = runtime.live_spec("countdown", &settings, true);
    assert_ne!(countdown.blocks, [] as [FlyoutBlock; 0]);
}

#[test]
fn quick_settings_registers_seventeen_distinct_shortcuts() {
    assert_eq!(QUICK_SETTINGS_SHORTCUT_COUNT, 17);
    let mut uris = std::collections::HashSet::new();
    for id in 100..=116 {
        let uri = shortcut_uri(id);
        assert_ne!(uri, "ms-settings:", "shortcut {id} must have a URI");
        assert!(uris.insert(uri), "duplicate shortcut URI for {id}");
    }
}

#[test]
fn catalog_and_ai_flyout_use_the_registered_providers() {
    assert!(
        !catalog()
            .iter()
            .any(|w| w.id.eq_ignore_ascii_case("aiusage_ag"))
    );
    assert_eq!(
        catalog()
            .iter()
            .filter(|w| w.id.starts_with("aiusage_"))
            .count(),
        9
    );
    // The Settings catalog exposes only the individual providers in this category.
    assert_eq!(
        catalog()
            .iter()
            .filter(|w| w.category == "AI Quotas")
            .count(),
        9
    );
    assert_eq!(canonical_widget_id("btbattery"), "bluetoothbattery");
}

#[test]
fn cloud_balance_chips_share_dock_and_island_values() {
    let mut runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    for (id, name, ratio) in [
        ("aiusage_ollama", "Ollama", Some(0.75)),
        ("aiusage_kimi", "Kimi", None),
    ] {
        runtime.ai_usage.lock().unwrap().providers.insert(
            id.to_owned(),
            telemetry::AiUsageSnapshot {
                has_cred: true,
                balance_text: Some("$75.00".to_owned()),
                credit_ratio: ratio,
                ..Default::default()
            },
        );
        let chip = runtime.chip_spec(id, &settings, true);
        assert!(
            matches!(&chip, WidgetChipSpec::AiBalance {provider_id,credit_ratio,..} if *provider_id == id && *credit_ratio == ratio)
        );
        assert_eq!(
            chip.details_lines(),
            [(name.to_owned(), "$75.00".to_owned())]
        );
        let meta = telemetry::ai_provider_meta(id).unwrap();
        let island = runtime.build_ai_island_detail(meta, &settings);
        assert_eq!(island.headline, "$75.00");
        assert_eq!(
            island.has_full_flyout,
            widget_has_flyout("aiusage_deepseek")
        );
    }
}

#[test]
fn cached_ai_full_detail_is_rendered_instead_of_default() {
    let runtime = WidgetRuntime::default();
    let full = telemetry::AiFullDetail {
        provider_id: "aiusage_claude".to_owned(),
        plan: Some("Pro".to_owned()),
        used: 0.5,
        ..Default::default()
    };
    runtime
        .ai_full
        .lock()
        .unwrap()
        .insert("aiusage_claude".to_owned(), (Instant::now(), full));
    let snap = telemetry::AiUsageSnapshot::default();
    let detail = runtime.ai_flyout_detail("aiusage_claude", &snap);
    assert_eq!(detail.plan.as_deref(), Some("Pro"));
    assert!(runtime.ai_full_detail("aiusage_claude").is_some());
    assert!(runtime.ai_full_detail("aiusage_codex").is_none());
}

#[test]
fn stopped_stopwatch_centiseconds_do_not_drift() {
    let mut runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    runtime.stopwatch_running = false;
    runtime.stopwatch_secs = 12;
    runtime.stopwatch_cs = 34;
    for _ in 0..40 {
        runtime.advance_timers(&settings, 0.05);
    }
    assert_eq!(runtime.stopwatch_secs, 12);
    assert_eq!(runtime.stopwatch_cs, 34);
}

#[test]
fn direct_clicks_open_flyout_for_all_flyout_widgets() {
    let mut runtime = WidgetRuntime::default();
    let mut settings = DockSettings::default();
    for id in [
        "clock",
        "weather",
        "dayprogress",
        "stats",
        "netspeed",
        "storage",
        "audio",
        "keyboard",
        "aiusage_claude",
        "aiusage_cursor",
    ] {
        assert_eq!(
            runtime.handle_direct_click(id, 20.0, 140.0, &mut settings),
            DirectClickOutcome::OpenFlyout,
            "{id} should open its flyout on direct click"
        );
    }
    // The flyout opener refuses widgets the registry marks flyout-free.
    assert!(widget_has_flyout("netspeed"));
    assert!(!widget_has_flyout("bluetoothbattery"));
    assert_eq!(
        runtime.handle_direct_click_with_launcher(
            "bluetoothbattery",
            20.0,
            244.0,
            &mut settings,
            |uri| assert_eq!(uri, "ms-settings:bluetooth"),
        ),
        DirectClickOutcome::Handled
    );
    // Media is flyout-free: a body click is handled in place.
    assert!(!widget_has_flyout("media"));
    assert_eq!(
        runtime.handle_direct_click("media", 20.0, 244.0, &mut settings),
        DirectClickOutcome::Handled,
        "media body click must not open a flyout"
    );
    assert_eq!(
        runtime.handle_direct_click("quicksettings", 120.0, 138.0, &mut settings),
        DirectClickOutcome::OpenFlyout
    );
}

#[test]
fn media_flyout_open_paths_are_all_gated_off() {
    // Pure regression: both public open paths bail out at `widget_has_flyout`, so
    // no Media flyout can be created regardless of id casing or edge anchor.
    let mut runtime = WidgetRuntime::default();
    let mut settings = DockSettings::default();
    for id in ["media", "Media", "MEDIA"] {
        assert!(!widget_has_flyout(id), "{id} must not expose a flyout");
        assert!(
            !runtime.open_widget_flyout(id, 0, false, 0, 0, &mut settings),
            "open_widget_flyout must reject {id}"
        );
        assert!(
            !runtime.open_widget_flyout_on_edge(
                id,
                0,
                false,
                0,
                0,
                crate::ui::flyout::FlyoutEdge::Bottom,
                &mut settings,
            ),
            "open_widget_flyout_on_edge must reject {id}"
        );
    }
}

#[test]
fn middle_click_records_lap_when_running_and_resets_when_stopped() {
    let mut runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    runtime.stopwatch_running = true;
    runtime.stopwatch_secs = 7;
    runtime.stopwatch_cs = 42;
    assert!(runtime.handle_middle_click("stopwatch", &settings));
    assert_eq!(runtime.stopwatch_laps, vec![(7, 42)]);
    runtime.stopwatch_running = false;
    assert!(runtime.handle_middle_click("stopwatch", &settings));
    assert_eq!(runtime.stopwatch_secs, 0);
    assert_eq!(runtime.stopwatch_cs, 0);
    assert_eq!(runtime.stopwatch_laps, [] as [(u64, u32); 0]);
    assert!(!runtime.handle_middle_click("unknown_widget", &settings));
}

#[test]
fn clock_weekday_redundancy_and_percent_helpers() {
    assert!(clock_weekday_is_redundant("Fri, Nov 27", "Fri"));
    assert!(clock_weekday_is_redundant("Cum, 27 Kas", "cum"));
    assert!(clock_weekday_is_redundant("27.11.2026", ""));
    assert!(!clock_weekday_is_redundant("27.11.2026", "Cum"));
    let pct = format_percent(42);
    assert!(pct.contains("42"));
    assert!(pct.contains('%'));
    let dp = day_progress_percent_text(0.5);
    assert!(dp.contains("50"));
}

#[test]
fn wheel_step_uses_five_percent_per_detent() {
    let mut rem = 0;
    assert_eq!(media_ext::volume_from_wheel_step(50, 120, &mut rem, 5), 55);
    assert_eq!(rem, 0);
    assert_eq!(media_ext::volume_from_wheel_step(55, -120, &mut rem, 5), 50);
    assert_eq!(rem, 0);
    // Fractional high-res scroll carries across calls.
    assert_eq!(media_ext::volume_from_wheel_step(50, 60, &mut rem, 5), 50);
    assert_eq!(rem, 60);
    assert_eq!(media_ext::volume_from_wheel_step(50, 60, &mut rem, 5), 55);
    assert_eq!(rem, 0);
}

#[test]
fn audio_wheel_settings_default_on_and_clamp_the_step() {
    let mut settings = DockSettings::default();
    // The legacy field is saved `false` for most users; it must not switch the wheel off.
    assert!(!settings.wheel_volume_enabled);
    assert!(audio_wheel_volume_enabled(&settings));
    assert_eq!(volume_wheel_step(&settings), 5);
    set_setting(
        &mut settings,
        AUDIO_WHEEL_VOLUME_SETTING,
        serde_json::Value::Bool(false),
    );
    assert!(!audio_wheel_volume_enabled(&settings));
    for (stored, expected) in [(1, 1), (0, 1), (7, 7), (99, VOLUME_WHEEL_STEP_MAX)] {
        set_setting(
            &mut settings,
            VOLUME_WHEEL_STEP_SETTING,
            serde_json::json!(stored),
        );
        assert_eq!(volume_wheel_step(&settings), expected);
    }
}

#[test]
fn ai_usage_ring_changes_ai_chip_spec_and_honors_per_provider_override() {
    let runtime = WidgetRuntime::default();
    {
        let mut guard = runtime.ai_usage.lock().unwrap();
        guard.providers.insert(
            "aiusage_claude".to_owned(),
            telemetry::AiUsageSnapshot {
                windows: vec![
                    telemetry::AiWindowData {
                        label: "5h".to_owned(),
                        used: 0.20,
                        reset_text: "2h 0m".to_owned(),
                        reset_unix_ms: None,
                    },
                    telemetry::AiWindowData {
                        label: "7d".to_owned(),
                        used: 0.80,
                        reset_text: "3d 0h".to_owned(),
                        reset_unix_ms: None,
                    },
                ],
                has_cred: true,
                ..Default::default()
            },
        );
        guard.providers.insert(
            "aiusage_opencode".to_owned(),
            telemetry::AiUsageSnapshot {
                windows: vec![
                    telemetry::AiWindowData {
                        label: "1h".to_owned(),
                        used: 0.15,
                        reset_text: "30m".to_owned(),
                        reset_unix_ms: None,
                    },
                    telemetry::AiWindowData {
                        label: "7d".to_owned(),
                        used: 0.45,
                        reset_text: "4d".to_owned(),
                        reset_unix_ms: None,
                    },
                    telemetry::AiWindowData {
                        label: "30d".to_owned(),
                        used: 0.90,
                        reset_text: "12d".to_owned(),
                        reset_unix_ms: None,
                    },
                ],
                has_cred: true,
                ..Default::default()
            },
        );
    }

    let mut settings = DockSettings {
        ai_usage_ring: AiUsageRing::Session,
        ..Default::default()
    };
    let WidgetChipSpec::AiDual {
        rows: session_rows, ..
    } = runtime.chip_spec("aiusage_claude", &settings, true)
    else {
        panic!("expected AiDual");
    };
    assert_eq!(session_rows[0].0, "5h");

    settings.ai_usage_ring = AiUsageRing::Weekly;
    let WidgetChipSpec::AiDual {
        rows: weekly_rows, ..
    } = runtime.chip_spec("aiusage_claude", &settings, true)
    else {
        panic!("expected AiDual");
    };
    assert_eq!(weekly_rows[0].0, "7d");

    settings.ai_usage_ring = AiUsageRing::Highest;
    let WidgetChipSpec::AiOpenCode {
        columns: highest_cols,
    } = runtime.chip_spec("aiusage_opencode", &settings, true)
    else {
        panic!("expected AiOpenCode");
    };
    assert_eq!(highest_cols[0].0, "30d");

    // Per-provider override in settings.extra["AiUsageRingOverrides"] wins over global.
    settings.extra.insert(
        "AiUsageRingOverrides".to_owned(),
        serde_json::json!({ "aiusage_claude": "Session" }),
    );
    assert_eq!(
        resolved_ai_usage_ring(&settings, "aiusage_claude"),
        AiUsageRing::Session
    );
    let WidgetChipSpec::AiDual {
        rows: overridden_rows,
        ..
    } = runtime.chip_spec("aiusage_claude", &settings, true)
    else {
        panic!("expected AiDual");
    };
    assert_eq!(overridden_rows[0].0, "5h");
}

#[test]
fn widget_chip_uses_active_theme_data_colors() {
    if !std::env::args().any(|arg| arg == "--exact") {
        let executable = std::env::current_exe().expect("test executable path");
        let output = std::process::Command::new(executable)
            .args([
                "--exact",
                "widgets::tests::widget_chip_uses_active_theme_data_colors",
            ])
            .output()
            .expect("run isolated theme test");
        assert!(
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
            "isolated theme test failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    use crate::design::tokens::{Rgba, TokenMap, TokenValue};

    let mut overrides = TokenMap::new();
    // Dock-helper chips such as `stacks` paint their icon with `pal.accent`,
    // which is overridden by the authored `AccentBrush` token.
    overrides.insert(
        "AccentBrush".to_owned(),
        TokenValue::Solid(Rgba::from_rgb(17, 85, 119)),
    );
    crate::design::theme::apply_token_overrides(overrides);
    let runtime = WidgetRuntime::default();
    let WidgetChipSpec::Simple { icon_color, .. } =
        runtime.chip_spec("stacks", &DockSettings::default(), true)
    else {
        panic!("expected a simple chip");
    };
    assert_eq!(icon_color, (17, 85, 119));
}

#[test]
fn ai_quota_missing_window_is_distinct_from_zero_usage() {
    let runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    let WidgetChipSpec::AiDual { rows, .. } = runtime.chip_spec("aiusage_claude", &settings, true)
    else {
        panic!("expected AiDual");
    };
    assert!(rows.iter().all(|row| row.1.is_none()));
    let WidgetChipSpec::AiOpenCode { columns } =
        runtime.chip_spec("aiusage_opencode", &settings, true)
    else {
        panic!("expected AiOpenCode");
    };
    assert!(columns.iter().all(|column| column.2.is_none()));
    assert!(matches!(
        runtime.chip_spec("aiusage_copilot", &settings, true),
        WidgetChipSpec::AiCopilot { used: None, .. }
    ));

    {
        let mut cache = runtime.ai_usage.lock().expect("AI cache lock");
        cache.providers.insert(
            "aiusage_claude".to_owned(),
            telemetry::AiUsageSnapshot {
                windows: vec![telemetry::AiWindowData {
                    label: "5h".to_owned(),
                    used: 0.0,
                    reset_text: "2h".to_owned(),
                    reset_unix_ms: None,
                }],
                ..Default::default()
            },
        );
    }
    let WidgetChipSpec::AiDual { rows, .. } = runtime.chip_spec("aiusage_claude", &settings, true)
    else {
        panic!("expected AiDual");
    };
    assert_eq!(
        rows.iter().find(|row| row.0 == "5h").map(|row| row.1),
        Some(Some(0.0))
    );
    assert_eq!(
        rows.iter().find(|row| row.0 == "7d").map(|row| row.1),
        Some(None)
    );
}

#[test]
fn network_chip_uses_shared_scale_and_preserves_zero() {
    let mut runtime = WidgetRuntime::default();
    runtime.net.rx_bps = Some(0);
    runtime.net.tx_bps = Some(32_768);
    runtime.net_down_history = VecDeque::from([0, 65_536]);
    runtime.net_up_history = VecDeque::from([32_768, 0]);
    let spec = runtime.chip_spec("netspeed", &DockSettings::default(), true);
    let WidgetChipSpec::NetSpeed {
        down_history,
        up_history,
        ..
    } = spec
    else {
        panic!("expected network speed chip");
    };
    assert_eq!(down_history, vec![0.0, 1.0]);
    assert_eq!(up_history, vec![0.5, 0.0]);
    assert_eq!(network_speed_text(None), loc::t("SystemDataUnavailable"));
    assert_eq!(network_speed_text(Some(0)), telemetry::format_speed(0));
}

#[test]
fn battery_wave_obeys_focus_and_animation_settings() {
    let runtime = WidgetRuntime {
        battery_charging: true,
        ..Default::default()
    };
    let mut settings = DockSettings::default();
    settings.set_widget_enabled("battery", true);
    let elapsed = Duration::from_millis(670);
    assert!(runtime.needs_animation_tick_with_os(&settings, true));
    assert!(battery_wave_phase_with_os(&settings, true, true, elapsed, true) > 0.0);
    assert_eq!(
        battery_wave_phase_with_os(&settings, false, true, elapsed, true),
        0.0
    );
    assert_eq!(
        battery_wave_phase_with_os(&settings, true, false, elapsed, true),
        0.0
    );

    // OS reduced motion suppresses the charging wave deterministically.
    assert!(!runtime.needs_animation_tick_with_os(&settings, false));
    assert_eq!(
        battery_wave_phase_with_os(&settings, true, true, elapsed, false),
        0.0
    );

    settings.focus_mode = true;
    assert!(!runtime.needs_animation_tick_with_os(&settings, true));
    assert_eq!(
        battery_wave_phase_with_os(&settings, true, true, elapsed, true),
        0.0
    );

    settings.focus_mode = false;
    settings.animations_enabled = false;
    assert!(!runtime.needs_animation_tick_with_os(&settings, true));
    assert_eq!(
        battery_wave_phase_with_os(&settings, true, true, elapsed, true),
        0.0
    );
}

#[test]
fn per_widget_density_drives_weather_and_storage_compact_widths() {
    let mut runtime = WidgetRuntime {
        poll_snapshot: WidgetPollSnapshot::with_samples(
            vec![
                telemetry::DriveSpace {
                    letter: 'C',
                    free_gb: 100.0,
                    total_gb: 500.0,
                },
                telemetry::DriveSpace {
                    letter: 'D',
                    free_gb: 200.0,
                    total_gb: 1000.0,
                },
            ],
            "EN".to_owned(),
            Instant::now(),
        ),
        ..Default::default()
    };
    // The fixture models two fixed drives even on hosts without a D: drive.
    runtime.poll_snapshot.fixed_ready_drives = runtime.poll_snapshot.drives.clone();
    let mut settings = DockSettings::default();
    assert_eq!(
        runtime.widget_width_dips_with_settings("weather", &settings),
        196.0
    );
    let full_storage = runtime.widget_width_dips_with_settings("storage", &settings);
    settings
        .widget_density_overrides
        .insert("weather".to_owned(), WidgetDensityMode::Compact);
    settings
        .widget_density_overrides
        .insert("storage".to_owned(), WidgetDensityMode::Compact);
    assert_eq!(
        runtime.widget_width_dips_with_settings("weather", &settings),
        152.0
    );
    assert!(runtime.widget_width_dips_with_settings("storage", &settings) < full_storage);
    let WidgetChipSpec::Storage { drives } = runtime.chip_spec("storage", &settings, true) else {
        panic!("expected Storage chip");
    };
    assert_eq!(
        drives,
        [
            ("C:".to_owned(), String::new()),
            ("D:".to_owned(), String::new())
        ]
    );

    settings
        .extra
        .insert("StorageCompactMode".to_owned(), serde_json::json!(true));
    let WidgetChipSpec::Storage { drives } = runtime.chip_spec("storage", &settings, true) else {
        panic!("expected Storage chip");
    };
    assert_eq!(drives.len(), 1);
    assert_eq!(drives[0].0, "C:");
}

#[test]
fn screenshot_widget_uses_four_corner_capture_icon_instead_of_scr_text() {
    let runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    let spec = runtime.chip_spec("screenshot", &settings, true);
    match spec {
        WidgetChipSpec::Icon {
            icon: crate::dock::dcomp::WidgetIcon::PathData(path),
            ..
        } => {
            assert_eq!(path, crate::design::brand_paths::SCREENSHOT_CAPTURE_PATH);
            let (_, ops, consumed) = crate::design::brand_paths::parse_stream_geometry(&path);
            assert_eq!(consumed, path.len());
            assert!(!ops.is_empty());
        }
        other => panic!("expected Screenshot Icon chip with capture PathData, got {other:?}"),
    }
}

#[test]
fn widget_width_applies_density_without_preview_floor() {
    let runtime = WidgetRuntime::default();
    let mut settings = DockSettings::default();
    let full = runtime.widget_width_dips_for_density(
        "keyboard",
        &settings,
        opentaskbar_core::settings::widget_density_for(&settings, "keyboard"),
    );
    assert_eq!(full, 60.0);
    settings
        .widget_density_overrides
        .insert("keyboard".to_owned(), WidgetDensityMode::Compact);
    let compact = runtime.widget_width_dips_for_density(
        "keyboard",
        &settings,
        opentaskbar_core::settings::widget_density_for(&settings, "keyboard"),
    );
    assert!((compact - 49.2).abs() < 0.001);
}

#[test]
fn island_detail_spec_covers_builtin_catalog_widgets_with_localized_titles() {
    let mut runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    let builtins: Vec<&str> = registry::BUILTINS
        .iter()
        .filter(|widget| widget.catalog)
        .map(|widget| widget.id)
        .collect();
    for id in builtins {
        let spec = runtime.island_detail_spec(id, &settings);
        assert_eq!(spec.widget_id, id);
        assert!(!spec.title.trim().is_empty(), "empty title for {id}");
        assert!(
            !spec.title.starts_with("aiusage_"),
            "title for {id} must be localized, got {}",
            spec.title
        );
        if id == "media" {
            assert_eq!(
                spec.actions.len(),
                3,
                "media must expose 3 transport actions"
            );
        } else if id == "prayer" {
            assert_eq!(
                spec.actions.len(),
                1,
                "prayer must expose 1 primary action (Choose a city / Refresh)"
            );
        } else {
            assert!(!spec.rows.is_empty(), "rows must not be empty for {id}");
        }
        let max_rows = if id == "prayer" { 6 } else { 4 };
        assert!(spec.rows.len() <= max_rows, "too many rows for {id}");
        assert!(spec.actions.len() <= 3, "too many actions for {id}");
        assert_eq!(spec.has_full_flyout, widget_has_flyout(id));
    }

    // Verify quick actions mutate timer state cleanly.
    assert!(runtime.handle_island_detail_action("stopwatch", "toggle", &settings));
    assert!(runtime.stopwatch_running);
    assert!(runtime.handle_island_detail_action("stopwatch", "lap", &settings));
    assert_eq!(runtime.stopwatch_laps.len(), 1);
    assert!(runtime.handle_island_detail_action("stopwatch", "reset", &settings));
    assert!(!runtime.stopwatch_running);
    assert_eq!(runtime.stopwatch_laps, [] as [(u64, u32); 0]);

    let prev_cd = runtime.countdown_remaining_secs;
    assert!(runtime.handle_island_detail_action("countdown", "add_1m", &settings));
    assert_eq!(runtime.countdown_remaining_secs, prev_cd + 60);
}

#[test]
fn lazy_subsystems_stay_unallocated_until_enabled_and_drop_when_disabled() {
    let mut runtime = WidgetRuntime::default();
    let mut settings = DockSettings::default();
    assert_eq!(runtime.lazy_subsystems_allocated(), 0);
    runtime.tick(&settings);
    assert_eq!(runtime.lazy_subsystems_allocated(), 0);

    settings.set_media_lyrics_enabled(true);
    runtime.tick(&settings);
    assert_eq!(runtime.lazy_subsystems_allocated(), 1);
    settings.set_media_lyrics_enabled(false);
    runtime.tick(&settings);
    assert_eq!(runtime.lazy_subsystems_allocated(), 0);
}

#[test]
fn app_groups_flyout_renders_group_headers_member_rows_and_icons() {
    let groups = vec![
        DockAppGroup {
            id: "g1".to_owned(),
            name: "tarayıcı".to_owned(),
            executable_paths: vec![
                r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_owned(),
                r"C:\Program Files\LibreWolf\LibreWolf.exe".to_owned(),
            ],
        },
        DockAppGroup {
            id: "g2".to_owned(),
            name: "Dev".to_owned(),
            executable_paths: vec![r"C:\Tools\Code.exe".to_owned()],
        },
    ];
    let running = vec![opentaskbar_shell::tracker::RunningWindow {
        hwnd: 42,
        pid: 100,
        title: "Chrome".to_owned(),
        exe_path: r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_owned(),
        aumid: String::new(),
        is_foreground: false,
    }];
    let sample_icon = |path: &str| {
        Some(FlyoutIcon {
            width: 32,
            height: 32,
            bgra: vec![u8::try_from(path.len()).unwrap_or(1); 32 * 32 * 4],
        })
    };

    let (spec, actions) = build_app_groups_flyout_spec(&groups, &running, true, sample_icon);
    assert_eq!(spec.width_dips, 316.0);
    assert_eq!(
        actions,
        vec![
            GroupFlyoutAction::LaunchGroup(0),
            GroupFlyoutAction::LaunchMember(groups[0].executable_paths[0].clone()),
            GroupFlyoutAction::LaunchMember(groups[0].executable_paths[1].clone()),
            GroupFlyoutAction::LaunchGroup(1),
            GroupFlyoutAction::LaunchMember(groups[1].executable_paths[0].clone()),
        ]
    );
    assert!(matches!(
        &spec.blocks[0],
        FlyoutBlock::StatusHeader {
            title,
            action_id: Some(100),
            action_label: Some(_),
            ..
        } if title == "tarayıcı"
    ));
    assert!(matches!(
        &spec.blocks[1],
        FlyoutBlock::ActionRow {
            id: 101,
            title,
            badge: Some(_),
            icon: Some(_),
            ..
        } if title == "Chrome"
    ));
    assert!(matches!(
        &spec.blocks[2],
        FlyoutBlock::ActionRow {
            id: 102,
            title,
            badge: None,
            icon: Some(_),
            ..
        } if title == "LibreWolf"
    ));
    assert!(matches!(&spec.blocks[3], FlyoutBlock::Separator));
    assert!(matches!(
        &spec.blocks[4],
        FlyoutBlock::StatusHeader {
            title,
            action_id: Some(103),
            action_label: Some(_),
            ..
        } if title == "Dev"
    ));
    assert!(matches!(
        &spec.blocks[5],
        FlyoutBlock::ActionRow {
            id: 104,
            title,
            badge: None,
            icon: Some(_),
            ..
        } if title == "Code"
    ));
}

#[test]
fn app_groups_flyout_handles_empty_groups_cleanly() {
    let (spec, actions) = build_app_groups_flyout_spec(&[], &[], false, |_| None);
    assert_eq!(spec.width_dips, 316.0);
    assert_eq!(actions, [] as [GroupFlyoutAction; 0]);
    assert_eq!(spec.blocks.len(), 1);
    assert!(matches!(&spec.blocks[0], FlyoutBlock::Note(_)));
}

#[test]
fn clock_and_weather_atmospheres_reach_chips_and_flyout_specs() {
    use crate::dock::dynamic_island::SurfaceAtmosphere;
    let runtime = WidgetRuntime::default();
    let settings = DockSettings::default();
    assert!(matches!(
        runtime.chip_spec("clock", &settings, true).atmosphere(),
        Some(SurfaceAtmosphere::Clock(_))
    ));
    assert!(matches!(
        WidgetRuntime::build_calendar_spec(
            2026,
            12,
            None,
            &reminders::ReminderBook::default(),
            None
        )
        .atmosphere,
        Some(SurfaceAtmosphere::Clock(_))
    ));
    assert_eq!(
        runtime.prayer_flyout(&settings).atmosphere,
        runtime
            .prayer_period(&settings)
            .map(SurfaceAtmosphere::Prayer)
    );
    let mut cache = runtime.weather.lock().expect("weather fixture");
    *cache = telemetry::WeatherCache::default();
    assert!(
        WidgetRuntime::weather_spec(&cache, &settings, false)
            .atmosphere
            .is_none()
    );
    drop(cache);
    assert!(
        runtime
            .chip_spec("weather", &settings, false)
            .atmosphere()
            .is_none()
    );
    let mut cache = runtime.weather.lock().expect("weather fixture");
    cache.temp_c = "15".to_owned();
    cache.kind = WeatherKind::Rain;
    assert!(matches!(
        WidgetRuntime::weather_spec(&cache, &settings, false).atmosphere,
        Some(SurfaceAtmosphere::Weather(WeatherKind::Rain, _))
    ));
    drop(cache);
    assert!(matches!(
        runtime.chip_spec("weather", &settings, false).atmosphere(),
        Some(SurfaceAtmosphere::Weather(WeatherKind::Rain, _))
    ));
}

#[test]
fn sky_motif_requires_space_after_measured_localized_content() {
    use crate::dock::dcomp::{ChipChrome, chip_motif_fits};
    use opentaskbar_core::settings::{ClockDateLayout, ClockDateStyle};
    let mut settings = DockSettings::default();
    // Widths come from the same layout settings as the live chip. The measured
    // content end includes the clock glyph, time and any date or weekday column.
    for seconds in [false, true] {
        settings.clock_show_seconds = seconds;
        for style in [ClockDateStyle::Hidden, ClockDateStyle::DayAndShortDate] {
            settings.date_style = style;
            for layout in [ClockDateLayout::Beside, ClockDateLayout::Below] {
                settings.clock_date_layout = layout;
                let width = clock_width_dips(&settings);
                assert!(!chip_motif_fits(width, width - 35.0, ChipChrome::Card));
                assert_eq!(
                    chip_motif_fits(width, width - 36.0, ChipChrome::Card),
                    width >= 120.0
                );
                assert!(!chip_motif_fits(width, 0.0, ChipChrome::Bare));
            }
        }
    }
    for compact in [false, true] {
        let width = weather_width_dips(compact);
        assert!(chip_motif_fits(width, width - 36.0, ChipChrome::Card));
        assert!(!chip_motif_fits(width, width - 35.0, ChipChrome::Card));
        assert!(!chip_motif_fits(width, 0.0, ChipChrome::Bare));
    }
}

#[test]
fn configured_prayer_flyout_and_chip_share_the_active_period() {
    let runtime = WidgetRuntime::default();
    let mut settings = DockSettings::default();
    settings.set_widget_enabled("prayer", true);
    settings.prayer_country = "TR".to_owned();
    settings.prayer_city = "Ankara".to_owned();
    let key = runtime.prayer_key(&settings).expect("configured city");
    // Put tomorrow's Fajr first: the documented cold-start sky is Isha
    // independently of the local time, timezone or clock format on the runner.
    let day_min = (telemetry::now_unix_sec().expect("system time") / 86400 + 1) * 1440;
    let day = |start: i64| {
        let (y, m, d) = telemetry::civil_date_from_utc_offset(start * 60, 0);
        telemetry::PrayerDay {
            d: telemetry::civil_date_string(y, m, d).expect("valid date"),
            u: [300, 360, 720, 900, 1080, 1200].map(|v| start + v),
            o: [0; 6],
        }
    };
    runtime.prayer.lock().expect("prayer fixture").cache = Some(telemetry::PrayerCache {
        v: telemetry::PRAYER_CACHE_VERSION,
        cc: key.country,
        city: key.city,
        m: key.method,
        tz: "UTC".to_owned(),
        days: [day(day_min), day(day_min + 1440)],
    });
    let expected = Some(crate::dock::dynamic_island::SurfaceAtmosphere::Prayer(
        telemetry::PrayerPeriod::Isha,
    ));
    assert_eq!(runtime.prayer_flyout(&settings).atmosphere, expected);
    assert_eq!(
        runtime.chip_spec("prayer", &settings, true).atmosphere(),
        expected
    );
}

#[test]
fn weather_flyout_uses_dark_icon_colors_for_true_black_in_light_theme() {
    let mut settings = DockSettings::default();
    settings.widget_background = opentaskbar_core::settings::SurfaceBackground::TrueBlack;
    let cache = telemetry::WeatherCache {
        city: "Ankara".to_owned(),
        temp_c: "14".to_owned(),
        condition: "Cloudy".to_owned(),
        kind: WeatherKind::Cloudy,
        forecast_days: vec![("Tue".to_owned(), "Rain".to_owned(), "12° / 5°".to_owned())],
        forecast_kinds: vec![WeatherKind::Rain],
        ..telemetry::WeatherCache::default()
    };
    let spec = WidgetRuntime::weather_spec(&cache, &settings, false);
    assert!(spec.atmosphere.is_some());
    assert!(spec.blocks.iter().any(|block| matches!(
        block,
        FlyoutBlock::HeroHeader { glyph_color, .. }
            if *glyph_color == weather_icon_color(WeatherKind::Cloudy, true)
    )));
    assert!(spec.blocks.iter().any(|block| matches!(
        block,
        FlyoutBlock::GlyphStatRow { glyph_color, .. }
            if *glyph_color == weather_icon_color(WeatherKind::Rain, true)
    )));
    // Unavailable weather stays neutral, so Light theme keeps its light-mode icon color.
    let unavailable = telemetry::WeatherCache::default();
    let neutral = WidgetRuntime::weather_spec(&unavailable, &settings, false);
    assert!(neutral.atmosphere.is_none());
    assert!(neutral.blocks.iter().any(|block| matches!(
        block,
        FlyoutBlock::HeroHeader { glyph_color, .. }
            if *glyph_color == weather_icon_color(WeatherKind::Clear, false)
    )));
}

#[test]
fn disconnected_wireless_devices_are_not_shown() {
    let (rows, none_found) = connected_wireless_rows(vec![
        wireless_sample("hid:1038:12E0:A", 0.75, false),
        wireless_sample("hid:1038:12E0:B", 0.5, true),
    ]);
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["hid:1038:12E0:A"]);
    assert!(!none_found);

    // Only last-known devices: nothing is shown, but the pass did find devices, so the
    // PnP fallback is not needed.
    let (rows, none_found) =
        connected_wireless_rows(vec![wireless_sample("hid:1038:12E0:B", 0.5, true)]);
    assert_eq!(rows.len(), 0);
    assert!(!none_found);
    assert!(connected_wireless_rows(Vec::new()).1);
}
