use super::*;

/// Every preset must produce a `DockSettings` that passes the load-time
/// `IsValid()` rules, so applying a theme can never invalidate the settings file.
#[test]
fn every_preset_applies_to_a_valid_settings_file() {
    let mut settings = DockSettings::default();
    for preset in SHELL_PRESETS {
        apply_shell_preset(&mut settings, preset);
        assert!(
            settings.validate().is_empty(),
            "{} produced invalid settings: {:?}",
            preset.id,
            settings.validate()
        );
        assert_eq!(settings.active_shell_preset.as_deref(), Some(preset.id));
    }
}

#[test]
fn presets_have_unique_ids_and_are_fifteen() {
    assert_eq!(SHELL_PRESETS.len(), 15);
    let mut ids: Vec<&str> = SHELL_PRESETS.iter().map(|preset| preset.id).collect();
    ids.sort_unstable();
    let count = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), count, "duplicate preset ids");
    assert_eq!(
        SHELL_PRESETS[0].id, "liquid_glass_2",
        "gallery is led by Liquid Glass 2"
    );
}

#[test]
fn featured_presets_are_exactly_the_six_favorites() {
    let featured: Vec<&str> = featured_shell_presets().map(|preset| preset.id).collect();
    assert_eq!(
        featured,
        [
            "liquid_glass_2",
            "os26_liquid_glass",
            "one_ui_85",
            "dock_like",
            "matter",
            "frosty_glass"
        ]
    );
}

#[test]
fn find_resolves_by_id() {
    assert_eq!(
        find_shell_preset("liquid_glass_2").map(|preset| preset.id),
        Some("liquid_glass_2")
    );
    assert!(find_shell_preset("nope").is_none());
}

#[test]
fn applying_a_preset_writes_its_look_and_keeps_user_content() {
    let mut settings = DockSettings {
        user_pinned_apps: vec!["C:/a.exe".to_owned()],
        enabled_widgets: vec!["Clock".to_owned()],
        installed_widgets: vec!["Clock".to_owned()],
        custom_dock_hotkey: Some("Ctrl+Alt+Q".to_owned()),
        weather_city: "Istanbul".to_owned(),
        dock_bottom_gap_pixels: 0,
        ..DockSettings::default()
    };

    let preset = find_shell_preset("liquid_glass_2").expect("preset");
    apply_shell_preset(&mut settings, preset);

    assert_eq!(settings.dock_shell_style, DockShellStyle::SplitIslands);
    assert_eq!(settings.dock_corner_style, DockCornerStyle::Capsule);
    assert_eq!(settings.island_gap_dips, 22);
    assert_eq!(settings.active_indicator_style, ActiveIndicatorStyle::Dot);
    assert_eq!(settings.glass_rim_style, GlassRimStyle::GradientRim);
    assert_eq!(settings.dock_background, SurfaceBackground::Glass);
    assert_eq!(settings.glass_blur_sigma, 6.0);
    assert_eq!(settings.glass_saturation, 1.25);
    assert_eq!(settings.dock_opacity, 0.14);
    assert_eq!(settings.glass_edge_glow, 0.95);
    assert_eq!(settings.dock_corner_radius, None);
    assert_eq!(
        settings.dock_bottom_gap_pixels, 0,
        "the distance to the screen edge is the user's, not the preset's"
    );
    assert_eq!(settings.dock_border_thickness, 1.0);
    assert_eq!(settings.dock_border_color, None);
    assert_eq!(
        settings.theme,
        AppTheme::System,
        "preset without a theme keeps the system theme"
    );
    assert!(
        !settings.extra.contains_key("ThemeTokens"),
        "glass presets own no token overrides"
    );

    // User content survives the preset switch untouched.
    assert_eq!(settings.user_pinned_apps, vec!["C:/a.exe".to_owned()]);
    assert_eq!(settings.enabled_widgets, vec!["Clock".to_owned()]);
    assert_eq!(settings.custom_dock_hotkey.as_deref(), Some("Ctrl+Alt+Q"));
    assert_eq!(settings.weather_city, "Istanbul");
}

#[test]
fn rose_pine_writes_its_token_overrides_and_a_switch_releases_them() {
    let mut settings = DockSettings::default();
    let rose = find_shell_preset("rose_pine").expect("preset");
    apply_shell_preset(&mut settings, rose);
    assert_eq!(settings.dock_background, SurfaceBackground::Solid);
    assert_eq!(settings.glass_blur_sigma, 0.0);
    assert_eq!(settings.dock_opacity, 0.94);
    assert_eq!(settings.glass_rim_style, GlassRimStyle::None);
    assert_eq!(settings.dock_border_color.as_deref(), Some("#c4a7e7"));
    let tokens = settings
        .extra
        .get("ThemeTokens")
        .and_then(Value::as_object)
        .expect("tokens");
    assert_eq!(
        tokens.get("DockMaterial").and_then(Value::as_str),
        Some("#232136")
    );
    assert_eq!(
        tokens.get("AccentBrush").and_then(Value::as_str),
        Some("#ebbcba")
    );

    // A user token edit unrelated to the preset survives, and switching to a
    // plain preset releases only the preset-owned brushes.
    if let Some(Value::Object(tokens)) = settings.extra.get_mut("ThemeTokens") {
        tokens.insert(
            "TextPrimary".to_owned(),
            Value::String("#e0def4".to_owned()),
        );
    }
    apply_shell_preset(&mut settings, find_shell_preset("matter").expect("preset"));
    let tokens = settings
        .extra
        .get("ThemeTokens")
        .and_then(Value::as_object)
        .expect("tokens");
    assert!(!tokens.contains_key("DockMaterial"));
    assert!(!tokens.contains_key("AccentBrush"));
    assert_eq!(
        tokens.get("TextPrimary").and_then(Value::as_str),
        Some("#e0def4")
    );

    // The last preset without any override keeps only the user's own edit.
    apply_shell_preset(
        &mut settings,
        find_shell_preset("simply_transparent").expect("preset"),
    );
    assert_eq!(settings.dock_background, SurfaceBackground::None);
    assert_eq!(settings.dock_opacity, 0.0);
    let tokens = settings
        .extra
        .get("ThemeTokens")
        .and_then(Value::as_object)
        .expect("user edit survives");
    assert!(!tokens.contains_key("DockMaterial"));
    assert!(!tokens.contains_key("AccentBrush"));
    assert_eq!(
        tokens.get("TextPrimary").and_then(Value::as_str),
        Some("#e0def4")
    );

    // A preset with overrides followed by one without leaves no token map at all.
    let mut clean = DockSettings::default();
    apply_shell_preset(&mut clean, rose);
    assert!(clean.extra.contains_key("ThemeTokens"));
    apply_shell_preset(
        &mut clean,
        find_shell_preset("simply_transparent").expect("preset"),
    );
    assert!(clean.extra.get("ThemeTokens").is_none());
}

#[test]
fn layer_mica_ui_uses_the_widened_vibrancy_headroom() {
    let mut settings = DockSettings::default();
    apply_shell_preset(
        &mut settings,
        find_shell_preset("layer_mica_ui").expect("preset"),
    );
    assert_eq!(settings.dock_shell_style, DockShellStyle::FullWidthBar);
    assert_eq!(settings.glass_saturation, 1.55);
    assert_eq!(settings.glass_noise, 0.12);
    assert_eq!(settings.validate(), [] as [&str; 0]);
}

#[test]
fn corner_radius_resolution_follows_the_corner_style() {
    let mut settings = DockSettings {
        dock_corner_radius: Some(30),
        ..DockSettings::default()
    };
    // Theme: the explicit override wins (pre-gallery behavior).
    assert_eq!(resolve_dock_corner_radius(&settings, 58.0), 30.0);
    settings.dock_corner_radius = None;
    // Theme without override: the size-profile token.
    assert_eq!(
        resolve_dock_corner_radius(&settings, 58.0),
        settings.corner_radius_dips()
    );
    settings.dock_corner_style = DockCornerStyle::Capsule;
    assert_eq!(resolve_dock_corner_radius(&settings, 58.0), 29.0);
    settings.dock_corner_style = DockCornerStyle::Squircle;
    let squircle = resolve_dock_corner_radius(&settings, 58.0);
    assert!((squircle - 58.0 * 0.36).abs() < 0.01, "{squircle}");
    assert_eq!(resolve_dock_corner_radius(&settings, 100.0), 24.0);
    assert_eq!(resolve_dock_corner_radius(&settings, 20.0), 12.0);
    settings.dock_corner_style = DockCornerStyle::Subtle;
    assert_eq!(resolve_dock_corner_radius(&settings, 58.0), 8.0);
}

#[test]
fn presets_reference_locale_keys_that_all_catalogs_carry() {
    for preset in SHELL_PRESETS {
        for key in [preset.label_key, preset.desc_key] {
            for (tag, _) in opentaskbar_core::i18n::LANGUAGES {
                assert_ne!(
                    opentaskbar_core::i18n::tr(tag, key),
                    key,
                    "{tag} missing {key}"
                );
            }
        }
    }
}

#[test]
fn clicking_the_active_preset_again_returns_to_the_users_own_look() {
    let mut settings = DockSettings {
        user_pinned_apps: vec!["C:/a.exe".to_owned()],
        dock_bottom_gap_pixels: 0,
        dock_opacity: 0.9,
        dock_background: SurfaceBackground::Solid,
        dock_border_color: Some("#112233".to_owned()),
        ..DockSettings::default()
    };
    let before = settings.clone();
    let rose = find_shell_preset("rose_pine").expect("preset");
    let dock_like = find_shell_preset("dock_like").expect("preset");
    let fluent = find_shell_preset("fluent_glass").expect("preset");

    toggle_shell_preset(&mut settings, rose);
    assert_eq!(settings.active_shell_preset.as_deref(), Some("rose_pine"));
    // Another preset switches instead of resetting, and never moves the dock.
    toggle_shell_preset(&mut settings, dock_like);
    assert_eq!(settings.active_shell_preset.as_deref(), Some("dock_like"));
    toggle_shell_preset(&mut settings, fluent);
    assert_eq!(settings.dock_bottom_gap_pixels, 0);
    toggle_shell_preset(&mut settings, rose);
    toggle_shell_preset(&mut settings, rose);

    assert_eq!(settings.active_shell_preset, None);
    assert_eq!(settings.dock_shell_style, before.dock_shell_style);
    assert_eq!(settings.dock_corner_style, before.dock_corner_style);
    assert_eq!(settings.dock_background, SurfaceBackground::Solid);
    assert_eq!(settings.glass_rim_style, before.glass_rim_style);
    assert_eq!(settings.dock_opacity, 0.9);
    assert_eq!(settings.dock_border_color.as_deref(), Some("#112233"));
    assert_eq!(settings.dock_bottom_gap_pixels, 0);
    assert_eq!(
        settings.extra, before.extra,
        "preset token overrides and the saved look are released"
    );
    assert_eq!(settings.validate().len(), 0);
    assert_eq!(settings.user_pinned_apps, vec!["C:/a.exe".to_owned()]);
}

#[test]
fn clearing_without_a_saved_look_falls_back_to_the_stock_look() {
    let stock = DockSettings::default();
    let rose = find_shell_preset("rose_pine").expect("preset");
    // A preset applied by an older build left no saved look behind.
    let mut settings = DockSettings {
        dock_bottom_gap_pixels: 0,
        ..DockSettings::default()
    };
    apply_shell_preset(&mut settings, rose);
    settings.extra.remove("ShellPresetRestore");

    clear_shell_preset(&mut settings);

    assert_eq!(settings.active_shell_preset, None);
    assert_eq!(settings.dock_background, stock.dock_background);
    assert_eq!(settings.dock_opacity, stock.dock_opacity);
    assert_eq!(settings.dock_border_color, stock.dock_border_color);
    assert_eq!(settings.dock_bottom_gap_pixels, 0);
    assert!(!settings.extra.contains_key("ThemeTokens"));
}

#[test]
fn clearing_keeps_a_theme_the_preset_did_not_set() {
    let mut settings = DockSettings {
        theme: AppTheme::Dark,
        ..DockSettings::default()
    };
    let preset = featured_shell_presets()
        .find(|preset| preset.app_theme.is_none())
        .expect("a featured preset without a theme");
    toggle_shell_preset(&mut settings, preset);
    toggle_shell_preset(&mut settings, preset);
    assert_eq!(settings.theme, AppTheme::Dark);
}
