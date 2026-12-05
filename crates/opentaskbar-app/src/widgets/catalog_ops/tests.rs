use super::*;

#[test]
fn compact_id_and_cached_value_reader_share_one_rule() {
    assert_eq!(compact_id("AiUsage_Claude"), compact_id("aiusage-claude"));
    let root = serde_json::json!({"WeatherCity": "Izmir", "ExtraNum": 7});
    assert_eq!(
        setting_value_from(&root, "weather_city").and_then(|v| v.as_str().map(str::to_owned)),
        Some("Izmir".to_owned())
    );
    assert_eq!(
        setting_value_from(&root, "extra-num").and_then(|v| v.as_i64()),
        Some(7)
    );
    assert!(setting_value_from(&root, "missing").is_none());
}

#[test]
fn settings_helper_reads_typed_and_extra_keys() {
    let mut s = DockSettings::default();
    s.extra.insert("ProbeBool".into(), serde_json::json!(true));
    s.extra.insert("ProbeNum".into(), serde_json::json!(42));
    assert!(setting_bool(&s, "ProbeBool", false));
    assert_eq!(setting_i64(&s, "ProbeNum", 0), 42);
    // Typed key is read through the same catalog helper as the extra JSON keys.
    s.weather_city = "Istanbul".to_owned();
    assert_eq!(setting_str(&s, "weather_city").as_deref(), Some("Istanbul"));
}

#[test]
fn installing_a_widget_updates_both_catalog_and_installed_views() {
    let mut s = DockSettings::default();
    s.set_widget_enabled("aiusage_claude", true);
    assert!(is_widget_installed("aiusage_claude", &s));
    assert!(is_widget_installed("AiUsageClaude", &s));
    assert_eq!(installed_catalog_widget_ids(&s), ["aiusage_claude"]);
    assert!(
        crate::widgets::active_widgets(&s)
            .iter()
            .any(|w| w.id == "aiusage_claude"),
        "an installed+enabled widget must be active in the dock"
    );

    // Disabling keeps it installed, exactly like the reference widget option switch.
    s.set_widget_enabled("aiusage_claude", false);
    assert!(is_widget_installed("aiusage_claude", &s));
    assert!(
        !crate::widgets::active_widgets(&s)
            .iter()
            .any(|w| w.id == "aiusage_claude")
    );
}
