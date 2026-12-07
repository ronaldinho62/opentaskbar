use super::*;

fn hit_ids<'a>(entries: &[&'a SettingsSearchEntry]) -> Vec<&'a str> {
    entries.iter().map(|entry| entry.row_id.as_str()).collect()
}

fn fixture() -> Vec<SettingsSearchEntry> {
    vec![
        SettingsSearchEntry::new(
            SettingsPage::Dock,
            "DockAlignment",
            "Layout",
            "position edge bottom left right",
        ),
        SettingsSearchEntry::new(
            SettingsPage::Themes,
            "Animations",
            "Effects",
            "motion transitions",
        ),
    ]
}

#[test]
fn empty_query_returns_nothing() {
    assert!(search(&fixture(), "  ").is_empty());
}

#[test]
fn all_terms_must_match() {
    let entries = fixture();
    let hits = search(&entries, "dock bottom");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, loc::t("DockAlignment"));
    assert!(search(&entries, "bottom effects").is_empty());
}

#[test]
fn every_entry_has_a_stable_row_id() {
    let catalog = catalog();
    assert!(catalog.iter().all(|entry| !entry.row_id.is_empty()));
    // The two opacity controls live in different sections, so they need distinct ids.
    let opacity: Vec<&str> = catalog
        .iter()
        .filter(|entry| entry.row_id.starts_with("SurfaceOpacityLabel"))
        .map(|entry| entry.row_id.as_str())
        .collect();
    assert!(opacity.contains(&"SurfaceOpacityLabel:Dock"));
    assert!(opacity.contains(&"SurfaceOpacityLabel:Surfaces"));
    // Widget results point at their card, not at a locale key.
    assert!(
        catalog
            .iter()
            .any(|entry| entry.widget_filter.is_some() && entry.row_id.starts_with("widget-"))
    );
}

#[test]
fn explicit_row_id_overrides_locale_key() {
    let entry = SettingsSearchEntry::with_row_id(
        SettingsPage::Themes,
        "SurfaceOpacityLabel",
        "SectionTheme",
        "opacity",
        "SurfaceOpacityLabel:Dock",
    );
    assert_eq!(entry.row_id, "SurfaceOpacityLabel:Dock");
    assert_eq!(
        SettingsSearchEntry::new(SettingsPage::Dock, "DockAlignment", "Layout", "alignment").row_id,
        "DockAlignment"
    );
}

#[test]
fn new_start_placement_and_brush_picker_rows_are_searchable() {
    let catalog = catalog();
    for row_id in ["StartPlacement", "StartWidgetIndex", "ThemeBrushPicker"] {
        assert!(
            catalog.iter().any(|entry| entry.row_id == row_id),
            "missing search entry {row_id}"
        );
    }
    let hits = search(&catalog, "start placement");
    assert!(hits.iter().any(|entry| entry.row_id == "StartPlacement"));
    let hits = search(&catalog, "gradient stops alpha");
    assert!(hits.iter().any(|entry| entry.row_id == "ThemeBrushPicker"));
}

#[test]
fn match_is_case_and_locale_insensitive() {
    let entries = vec![SettingsSearchEntry::new(
        SettingsPage::Preferences,
        "Ölçekleme",
        "Görünüm",
        "İstanbul saati",
    )];
    assert_eq!(search(&entries, "ÖLÇEKLEME").len(), 1);
    assert_eq!(search(&entries, "istanbul").len(), 1);
}

#[test]
fn new_runtime_rows_are_searchable() {
    let catalog = super::catalog();
    for row_id in [
        "ContentAlignment",
        "DockWidthMode",
        "DockHeightMode",
        "DockTopGap",
        "PreviewsEnabled",
        "WheelVolumeEnabled",
        "MagnificationExpandsDock",
        "FocusMinutes",
        "FocusBreakMinutes",
        "FocusSessions",
        "AwakeKeepDisplay",
        "AwakeDefaultMinutes",
        "AiUsageRingLabel",
        "WindowPickerTitle",
        "CommandPaletteCompat",
        "ShowSearchButton",
        "ShowTaskViewButton",
        "LauncherHotkey",
        "DockHotkey",
        "HotkeyIslandToggle",
    ] {
        assert!(
            catalog.iter().any(|entry| entry.row_id == row_id),
            "missing search entry {row_id}"
        );
    }
    let wheel = catalog
        .iter()
        .find(|entry| entry.row_id == "WheelVolumeEnabled")
        .expect("WheelVolumeEnabled entry");
    assert_eq!(wheel.title, loc::t("WheelVolume"));
    assert_ne!(wheel.title, "WheelVolumeEnabled");
    let app_icons = catalog
        .iter()
        .find(|entry| entry.row_id == "ThemeApplicationIcons")
        .expect("ThemeApplicationIcons entry");
    assert_eq!(app_icons.title, loc::t("SearchLabelApplicationIcons"));
    assert_ne!(app_icons.title, "ThemeApplicationIcons");
    let hits = search(&catalog, "ara");
    assert!(
        hits.iter().any(|entry| entry.row_id == "ShowSearchButton"),
        "'ara' must find the search-button hide setting: {:?}",
        hit_ids(&hits)
    );
    let hits = search(&catalog, "gizle");
    assert!(
        hits.iter().any(|entry| entry.row_id == "ShowSearchButton")
            && hits
                .iter()
                .any(|entry| entry.row_id == "ShowTaskViewButton"),
        "'gizle' must find both hide settings: {:?}",
        hit_ids(&hits)
    );
    let hits = search(&catalog, "task view");
    assert!(
        hits.iter()
            .any(|entry| entry.row_id == "ShowTaskViewButton"),
        "'task view' must find the task-view-button hide setting: {:?}",
        hit_ids(&hits)
    );
    let needle = concat!("antig", "ravity");
    assert!(
        search(&catalog, needle).is_empty(),
        "the {needle} alias must not surface in search results"
    );
    for row_id in [
        "TargetDisplay",
        "AllMonitors",
        "MirrorMainDock",
        "SecondaryApps",
        "SecondaryWidgets",
        "DynamicIslandHorizontalPosition",
        "DynamicIslandFollowMouse",
    ] {
        let entry = catalog
            .iter()
            .find(|entry| entry.row_id == row_id)
            .unwrap_or_else(|| panic!("missing display search entry {row_id}"));
        assert!(
            matches!(entry.page, SettingsPage::Displays),
            "display search entry {row_id} must route to SettingsPage::Displays"
        );
    }
    for query in ["ekran", "monitor", "2", "display"] {
        let hits = search(&catalog, query);
        assert!(
            hits.iter().any(|entry| entry.row_id == "TargetDisplay"),
            "query {query:?} must find TargetDisplay: {:?}",
            hit_ids(&hits)
        );
    }
    let pos_hits = search(&catalog, "konum");
    assert!(
        pos_hits
            .iter()
            .any(|entry| entry.row_id == "DynamicIslandHorizontalPosition"),
        "'konum' must find DynamicIslandHorizontalPosition: {:?}",
        hit_ids(&pos_hits)
    );
}
