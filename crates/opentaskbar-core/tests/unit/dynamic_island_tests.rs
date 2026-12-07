use super::*;

#[test]
fn placement_single_and_all_displays() {
    let displays = ["DISPLAY1", "DISPLAY2"];
    let mut placements = HashMap::new();
    placements.insert("Media".to_owned(), "DISPLAY1".to_owned());
    placements.insert("Clock".to_owned(), DYNAMIC_ISLAND_ALL_DISPLAYS.to_owned());

    assert!(is_assigned_to_display(&placements, "media", "display1"));
    assert!(!is_assigned_to_display(&placements, "Media", "DISPLAY2"));
    assert!(is_assigned_to_display(&placements, "Clock", "DISPLAY1"));
    assert!(is_assigned_to_display(&placements, "Clock", "DISPLAY2"));

    assert!(is_assigned_to_any_display(&placements, "Clock", &displays));
    assert!(!is_assigned_to_any_display::<&str>(
        &placements,
        "Clock",
        &[]
    ));

    let d2 = widgets_for_display(&["Media", "Clock"], &placements, "DISPLAY2");
    assert_eq!(d2, vec!["Clock"]);
}

#[test]
fn visibility_and_fullscreen_suppression() {
    assert!(should_show(
        DynamicIslandVisibilityMode::Always,
        false,
        true,
        false
    ));
    assert!(!should_show(
        DynamicIslandVisibilityMode::DesktopOnly,
        false,
        true,
        false
    ));
    assert!(should_show(
        DynamicIslandVisibilityMode::DesktopOnly,
        true,
        true,
        false
    ));
    assert!(!should_show(
        DynamicIslandVisibilityMode::Always,
        true,
        true,
        true
    ));
    assert!(should_show(
        DynamicIslandVisibilityMode::Always,
        true,
        false,
        true
    ));
}

#[test]
fn ordering_and_moving_widgets() {
    let available = vec!["Media".to_owned(), "Clock".to_owned(), "Weather".to_owned()];
    let ordered = order_widgets(
        &available,
        Some(&["Media".to_owned()]),
        Some(&["Clock".to_owned()]),
        &["Weather", "Stopwatch"],
    );
    assert_eq!(ordered, vec!["Media", "Clock", "Weather"]);

    let moved_left = move_widget(&available, "Clock", -1);
    assert_eq!(moved_left, vec!["Clock", "Media", "Weather"]);

    let moved_right = move_widget(&available, "Clock", 1);
    assert_eq!(moved_right, vec!["Media", "Weather", "Clock"]);

    let single = vec!["Media".to_owned()];
    assert_eq!(move_widget(&single, "Media", -1), vec!["Media"]);
}

#[test]
fn clamp_width_respects_monitor_and_bounds() {
    assert_eq!(clamp_window_width(800.0, 420.0, 430.0, 960.0, 16.0), 388.0);
    assert_eq!(
        clamp_window_width(1200.0, 1920.0, 360.0, 960.0, 16.0),
        960.0
    );
    // Narrow / high-DPI monitors must never be forced wider than monitor_width - 2*inset.
    let w_640_at_300pct = clamp_window_width(360.0, 640.0 / 3.0, 240.0, 960.0, 16.0);
    assert!(w_640_at_300pct <= 640.0 / 3.0 - 32.0 + 0.01);
    let w_800_at_300pct = clamp_window_width(360.0, 800.0 / 3.0, 240.0, 960.0, 16.0);
    assert!(w_800_at_300pct <= 800.0 / 3.0 - 32.0 + 0.01);
    let w_180 = clamp_window_width(360.0, 180.0, 240.0, 960.0, 16.0);
    assert_eq!(w_180, 148.0);
}

/// Direct vectors from `DynamicIslandWindow.xaml.cs` (lines 22-25) and
/// `Design/Tokens/Radii.xaml`. Keeping them here catches port drift.
#[test]
fn reference_geometry_vectors() {
    assert_eq!(island_height_dips(false), 50.0);
    assert_eq!(island_height_dips(true), 246.0);
    assert_eq!(geometry::COMPACT_MIN_WIDTH_DIPS, 360.0);
    assert_eq!(geometry::EXPANDED_MIN_WIDTH_DIPS, 430.0);
    assert_eq!(geometry::MAX_WIDTH_DIPS, 960.0);
    assert_eq!(geometry::EDGE_INSET_DIPS, 16.0);
    assert_eq!(geometry::BOTTOM_RADIUS_DIPS, 20.0);
    assert_eq!(geometry::INNER_RADIUS_DIPS, 19.0);
    assert_eq!(geometry::CHIP_RADIUS_DIPS, 12.0);
    assert_eq!(geometry::BUTTON_RADIUS_DIPS, 5.0);
    assert_eq!(geometry::FIELD_RADIUS_DIPS, 7.0);
}

#[test]
fn reference_width_for_current_page_vectors() {
    // 280 (default FullWidthEstimate) + 176 chrome = 456 compact.
    assert_eq!(preferred_window_width(None, 0.0, false), 456.0);
    // Expanded prefers >= 540 even for a 280 DIP widget.
    assert_eq!(preferred_window_width(None, 0.0, true), 540.0);
    // A wide details panel can drive the width (reference: detailWidth + 32).
    assert_eq!(preferred_window_width(Some(280.0), 620.0, true), 652.0);
    // Clamped to the reference expanded minimum on a narrow monitor.
    assert_eq!(window_width_for_page(None, 0.0, 420.0, true), 388.0);
    assert_eq!(window_width_for_page(None, 0.0, 1920.0, false), 456.0);
}

#[test]
fn canonical_widget_matching_covers_aliases_and_all_ai_usage_providers() {
    let pairs = [
        ("stats", "SystemStats"),
        ("keyboard", "KeyboardLayout"),
        ("aiusage_claude", "AiUsageClaude"),
        ("aiusage_codex", "AiUsageCodex"),
        ("aiusage_opencode", "AiUsageOpenCode"),
        ("aiusage_copilot", "AiUsageCopilot"),
        ("aiusage_deepseek", "AiUsageDeepSeek"),
        ("aiusage_ollama", "AiUsageOllama"),
        ("aiusage_kimi", "AiUsageKimi"),
        ("aiusage_openrouter", "AiUsageOpenRouter"),
        ("aiusage_cursor", "AiUsageCursor"),
        ("dev_plausible", "DevPlausible"),
        ("dev_datafast", "DevDataFast"),
        ("dev_dub", "DevDub"),
    ];

    let mut placements = HashMap::new();
    for (alias, canonical) in pairs {
        assert!(
            same_widget_id(alias, canonical),
            "{alias} must match {canonical}"
        );
        assert!(
            same_widget_id(canonical, alias),
            "{canonical} must match {alias}"
        );
        placements.insert(canonical.to_owned(), DYNAMIC_ISLAND_ALL_DISPLAYS.to_owned());
    }
    assert!(!same_widget_id("stats", "keyboard"));
    assert!(!same_widget_id("aiusage_claude", "aiusage_cursor"));

    for (alias, canonical) in pairs {
        assert!(
            is_assigned_to_display(&placements, alias, "DISPLAY1"),
            "{alias} must match placement for {canonical}"
        );
        assert!(
            is_assigned_to_any_display(&placements, alias, &["DISPLAY1"]),
            "{alias} must match connected display placement for {canonical}"
        );
    }

    let aliases: Vec<&str> = pairs.iter().map(|(alias, _)| *alias).collect();
    let matched = widgets_for_display(&aliases, &placements, "DISPLAY1");
    assert_eq!(matched.len(), pairs.len());

    // Ordering matches canonical display_order/widget_order against snake_case available IDs.
    let available = vec![
        "stats".to_owned(),
        "keyboard".to_owned(),
        "aiusage_claude".to_owned(),
        "aiusage_cursor".to_owned(),
    ];
    let ordered = order_widgets(
        &available,
        Some(&["AiUsageCursor".to_owned(), "SystemStats".to_owned()]),
        Some(&["KeyboardLayout".to_owned(), "AiUsageClaude".to_owned()]),
        &[],
    );
    assert_eq!(
        ordered,
        vec!["aiusage_cursor", "stats", "keyboard", "aiusage_claude"]
    );

    // Moving matches across aliases and emits canonical setting IDs.
    let moved = move_widget(&available, "SystemStats", 1);
    assert_eq!(
        moved,
        vec![
            "KeyboardLayout",
            "SystemStats",
            "AiUsageClaude",
            "AiUsageCursor"
        ]
    );
    let moved_ai = move_widget(&moved, "aiusage_cursor", -1);
    assert_eq!(
        moved_ai,
        vec![
            "KeyboardLayout",
            "SystemStats",
            "AiUsageCursor",
            "AiUsageClaude"
        ]
    );
}

#[test]
fn canonical_widget_matching_covers_new_catalog_aliases() {
    let pairs = [
        ("stats", "SystemStats"),
        ("keyboard", "KeyboardLayout"),
        ("social_youtube", "SocialYouTube"),
    ];

    let mut placements = HashMap::new();
    for (alias, canonical) in pairs {
        assert!(
            same_widget_id(alias, canonical),
            "{alias} must match {canonical}"
        );
        assert!(
            same_widget_id(canonical, alias),
            "{canonical} must match {alias}"
        );
        placements.insert(canonical.to_owned(), DYNAMIC_ISLAND_ALL_DISPLAYS.to_owned());
    }

    for (alias, canonical) in pairs {
        assert!(
            is_assigned_to_display(&placements, alias, "DISPLAY1"),
            "{alias} must match placement for {canonical}"
        );
        assert!(
            is_assigned_to_any_display(&placements, alias, &["DISPLAY1"]),
            "{alias} must match connected display placement for {canonical}"
        );
    }

    let available = vec![
        "stats".to_owned(),
        "keyboard".to_owned(),
        "social_youtube".to_owned(),
    ];
    let matched = widgets_for_display(&available, &placements, "DISPLAY1");
    assert_eq!(matched.len(), 3);

    let ordered = order_widgets(
        &available,
        Some(&["KeyboardLayout".to_owned()]),
        Some(&["SocialYouTube".to_owned(), "SystemStats".to_owned()]),
        &[],
    );
    assert_eq!(ordered, vec!["keyboard", "social_youtube", "stats"]);

    let moved = move_widget(&available, "KeyboardLayout", -1);
    assert_eq!(
        moved,
        vec!["KeyboardLayout", "SystemStats", "SocialYouTube"]
    );
}

#[test]
fn dragged_island_position_round_trips_per_manager_key() {
    let mut settings = crate::settings::DockSettings::default();
    assert!(
        settings
            .dynamic_island_custom_position("display1")
            .is_none()
    );

    settings.set_dynamic_island_custom_position("\\\\.\\DISPLAY1", "\\\\.\\DISPLAY2", 120.5, -40.0);
    settings.set_dynamic_island_custom_position("*follow-mouse", "\\\\.\\DISPLAY3", 10.0, 20.0);

    // Keys are matched case-insensitively, like every other reference map.
    assert_eq!(
        settings.dynamic_island_custom_position("display1"),
        Some((r"\\.\DISPLAY2".to_owned(), 120.5, -40.0))
    );
    assert_eq!(
        settings.dynamic_island_custom_position("FOLLOW-MOUSE"),
        Some((r"\\.\DISPLAY3".to_owned(), 10.0, 20.0))
    );
    assert!(settings.validate().is_empty(), "{:?}", settings.validate());

    // Serialization round trip through the `extra` map (no typed field).
    let json = serde_json::to_string(&settings).unwrap();
    let loaded: crate::settings::DockSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(
        loaded.dynamic_island_custom_position("display1"),
        Some((r"\\.\DISPLAY2".to_owned(), 120.5, -40.0))
    );

    let mut loaded = loaded;
    loaded.clear_dynamic_island_custom_position("Display1");
    assert!(loaded.dynamic_island_custom_position("display1").is_none());
    assert!(
        loaded
            .dynamic_island_custom_position("*follow-mouse")
            .is_some()
    );
}

#[test]
fn invalid_dragged_island_positions_are_rejected_by_validation() {
    let mut settings = crate::settings::DockSettings::default();
    settings.extra.insert(
        "DynamicIslandCustomPositions".to_owned(),
        serde_json::json!({
            "display1": { "device": "", "dx": 10.0, "dy": 10.0 }
        }),
    );
    assert!(settings.validate().contains(&"IslandCustomPositionInvalid"));

    let mut settings = crate::settings::DockSettings::default();
    settings.extra.insert(
        "DynamicIslandCustomPositions".to_owned(),
        serde_json::json!({
            "display1": { "device": "DISPLAY2", "dx": -10.0, "dy": f64::NAN }
        }),
    );
    assert!(settings.validate().contains(&"IslandCustomPositionInvalid"));

    let mut settings = crate::settings::DockSettings::default();
    settings.extra.insert(
        "DynamicIslandCustomPositions".to_owned(),
        serde_json::json!("not an object"),
    );
    assert!(settings.validate().contains(&"IslandCustomPositionInvalid"));
}

#[test]
fn horizontal_island_position_round_trips_and_drag_replaces_ratio() {
    let mut settings = crate::settings::DockSettings::default();
    settings.set_dynamic_island_horizontal_ratio("DISPLAY1", "DISPLAY1", 0.8);
    assert_eq!(
        settings.dynamic_island_horizontal_ratio("display1"),
        Some(0.8)
    );
    assert_eq!(
        settings.dynamic_island_custom_position("display1"),
        Some(("DISPLAY1".to_owned(), 0.0, 0.0))
    );
    settings.set_dynamic_island_custom_position("DISPLAY1", "DISPLAY1", 20.0, 40.0);
    assert_eq!(settings.dynamic_island_horizontal_ratio("display1"), None);
    settings.set_dynamic_island_horizontal_ratio("DISPLAY1", "DISPLAY1", 2.0);
    assert_eq!(
        settings.dynamic_island_horizontal_ratio("DISPLAY1"),
        Some(1.0)
    );
    settings.clear_dynamic_island_custom_position("DISPLAY1");
    assert_eq!(settings.dynamic_island_horizontal_ratio("DISPLAY1"), None);
}

#[test]
fn dock_display_placement_keeps_the_widget_on_one_taskbar() {
    let mut placements = HashMap::new();
    placements.insert("Clock".to_owned(), r"dock:\\.\DISPLAY2".to_owned());
    placements.insert("Weather".to_owned(), r"both:\\.\DISPLAY2".to_owned());

    assert!(dock_display_allows_widget(
        &placements,
        "clock",
        r"\\.\display2"
    ));
    assert!(!dock_display_allows_widget(
        &placements,
        "clock",
        r"\\.\DISPLAY1"
    ));
    // Island and shared placements never restrict the taskbar copy.
    assert!(dock_display_allows_widget(
        &placements,
        "weather",
        r"\\.\DISPLAY1"
    ));
    assert!(dock_display_allows_widget(
        &placements,
        "media",
        r"\\.\DISPLAY1"
    ));
    // A taskbar-only placement does not put the widget on any island.
    assert!(!is_assigned_to_display(
        &placements,
        "clock",
        r"\\.\DISPLAY2"
    ));
}

#[test]
fn awake_widget_places_and_orders_like_other_island_widgets() {
    let mut placements = HashMap::new();
    placements.insert("awake".to_owned(), "DISPLAY2".to_owned());
    assert!(is_assigned_to_display(&placements, "Awake", "display2"));
    assert!(!is_assigned_to_display(&placements, "Awake", "DISPLAY1"));

    let available = vec!["Clock".to_owned(), "Awake".to_owned(), "Media".to_owned()];
    let ordered = order_widgets(
        &available,
        None,
        Some(&["awake".to_owned()]),
        &["Media", "Clock", "Awake"],
    );
    assert_eq!(ordered, vec!["Awake", "Media", "Clock"]);
    assert_eq!(
        move_widget(&ordered, "Awake", 1),
        vec!["Media", "Awake", "Clock"]
    );
}
