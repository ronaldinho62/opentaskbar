//! Dock layout contract checks against the real core APIs.
//!
//! Behavioural coverage for the production layout math lives with the code
//! that owns it: the app crate's dock layout tests drive the real spring,
//! raised-cosine falloff, no-overlap guard and `apply_pinned_groups`, and
//! `settings_compat.rs` drives the production `effective_height_for` /
//! `effective_top_gap_for` gap and height resolution. This file keeps only
//! the checks that exercise core APIs directly:
//! `FisheyeIntensity::peak`, the default dock metrics and settings
//! round-trip, and the per-display dock scale storage.
// Integration tests exercise failure paths by design: `unwrap`/`expect`/`panic!`
// keep assertions terse, and `let _ = ...` is best-effort cleanup of temp files.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::let_underscore_must_use,
        clippy::let_underscore_untyped
    )
)]

use opentaskbar_core::settings::dock_metrics;
use opentaskbar_core::settings::{
    DockGapUnit, DockHeightMode, DockSettings, DockSize, DockWidthMode, FisheyeIntensity,
};

/// Production bridge: the magnification peaks and dock metrics are real
/// core APIs, checked directly (not through a local copy of the math).
#[test]
fn production_metrics_match_the_reference_vectors() {
    assert!((FisheyeIntensity::Low.peak() - 0.20).abs() < f32::EPSILON);
    assert!((FisheyeIntensity::Normal.peak() - 0.42).abs() < f32::EPSILON);
    assert!((FisheyeIntensity::Strong.peak() - 0.70).abs() < f32::EPSILON);

    let mut settings = DockSettings::default();
    // Default size is Compact at native scale; its live profile icon size is
    // 28 DIPs and corner radius 16 DIPs.
    assert_eq!(settings.size, DockSize::Compact);
    assert_eq!(dock_metrics::for_size(settings.size, 1.0, 0).icon, 28.0);
    assert_eq!(settings.corner_radius_dips(), 16.0);
    settings.dock_width_mode = DockWidthMode::Percent;
    settings.dock_width_percent = 60;
    settings.dock_height_mode = DockHeightMode::Fill;
    settings.dock_top_gap_unit = DockGapUnit::Percent;
    settings.dock_top_gap_percent = 5;
    let json = serde_json::to_value(&settings).expect("settings must serialize");
    assert_eq!(json["DockWidthMode"], "Percent");
    assert_eq!(json["DockHeightMode"], "Fill");
    assert_eq!(json["DockTopGapUnit"], "Percent");
    let restored: DockSettings = serde_json::from_value(json).expect("settings must round-trip");
    assert_eq!(restored.dock_width_mode, DockWidthMode::Percent);
}

#[test]
fn display_dock_scale_is_stored_per_display_and_normalized() {
    let mut settings = DockSettings::default();
    assert!((settings.display_dock_scale(r"\\.\DISPLAY2") - 1.0).abs() < f64::EPSILON);

    // Device names are matched case-insensitively without the `\.\` prefix.
    settings.set_display_dock_scale(r"\\.\DISPLAY2", 1.25);
    assert!((settings.display_dock_scale("display2") - 1.25).abs() < f64::EPSILON);
    assert!((settings.display_dock_scale(r"\\.\DISPLAY1") - 1.0).abs() < f64::EPSILON);

    // Out-of-range and non-finite input clamps or falls back to the native size.
    settings.set_display_dock_scale(r"\\.\DISPLAY3", 9.0);
    assert!((settings.display_dock_scale(r"\\.\DISPLAY3") - 1.5).abs() < f64::EPSILON);
    settings.set_display_dock_scale(r"\\.\DISPLAY3", f64::NAN);
    assert!((settings.display_dock_scale(r"\\.\DISPLAY3") - 1.0).abs() < f64::EPSILON);
    settings.extra.insert(
        "DisplayDockScale".to_owned(),
        serde_json::json!({ "display4": 0.1, "display5": "big" }),
    );
    assert!((settings.display_dock_scale(r"\\.\DISPLAY4") - 0.5).abs() < f64::EPSILON);
    assert!((settings.display_dock_scale(r"\\.\DISPLAY5") - 1.0).abs() < f64::EPSILON);

    // Returning every display to the native size removes the map entirely.
    settings.set_display_dock_scale(r"\\.\DISPLAY4", 1.0);
    settings.set_display_dock_scale(r"\\.\DISPLAY5", 1.0);
    assert!(!settings.extra.contains_key("DisplayDockScale"));
}
