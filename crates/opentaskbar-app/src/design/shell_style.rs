//! Curated shell-style presets for the Settings theme gallery.
//!
//! A [`ShellPreset`] is a complete, self-contained dock look: the shell/corner/
//! indicator/rim shape vocabulary, the glass optics (blur, vibrancy, tint, edge
//! glow, noise) and the optional color overrides. The same struct doubles as the
//! data source for the gallery's mini previews (`dock_bg_override`, `accent_override`,
//! `radius_dips`, `shell`, `corner`, `icon_container`, `indicator`, `rim`).
//!
//! [`apply_shell_preset`] only rewrites look-related `DockSettings` fields: pins,
//! widgets, hotkeys, profiles and all other user content stay untouched.

use opentaskbar_core::settings::{
    ActiveIndicatorStyle, AppTheme, DockCornerStyle, DockSettings, DockShellStyle, GlassRimStyle,
    IconContainerStyle, SurfaceBackground,
};
use serde_json::{Map, Value};

/// One curated gallery entry. All optics values are validated against the same
/// ranges `DockSettings::validate()` enforces, so applying any preset yields a
/// settings file that always passes the load-time `IsValid()` rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellPreset {
    /// Stable preset ID (also persisted as `DockSettings::active_shell_preset`).
    pub id: &'static str,
    /// Locale key of the user-visible preset name (themes category).
    pub label_key: &'static str,
    /// Locale key of the one-line preset description (themes category).
    pub desc_key: &'static str,
    /// Dock surface fill mode (`Glass`/`Solid`/`None`).
    pub surface: SurfaceBackground,
    /// Light/dark preference, or `None` to keep respecting the system theme.
    pub app_theme: Option<AppTheme>,
    pub shell: DockShellStyle,
    pub corner: DockCornerStyle,
    pub icon_container: IconContainerStyle,
    /// Fill opacity of the icon bubble (`0.0..=1.0`; ignored when `icon_container` is `None`).
    pub icon_container_opacity: f64,
    pub indicator: ActiveIndicatorStyle,
    pub rim: GlassRimStyle,
    /// Glass blur sigma in DIPs (`0.0..=36.0`).
    pub blur_sigma: f64,
    /// Color vibrancy multiplier (`0.8..=2.0`).
    pub saturation: f64,
    /// Dock surface tint (`dock_opacity`, `0.0..=1.0`).
    pub tint_opacity: f64,
    /// 1 px optical edge highlight intensity (`0.0..=1.0`).
    pub edge_glow: f64,
    /// Film-grain intensity mixed into the glass fill (`0.0..=1.0`).
    pub noise: f64,
    /// Explicit corner radius override (`None` = derive from `corner` at render time).
    pub radius_dips: Option<i32>,
    /// Gap between split islands in DIPs (`0..=200`).
    pub gap_dips: i32,
    /// Border thickness override (`None` = default 1.0 DIP hairline).
    pub border_thickness: Option<f64>,
    /// `#RRGGBB` border override (`None` = themed stroke).
    pub border_color: Option<&'static str>,
    /// `#RRGGBB` dock background override written into `extra["ThemeTokens"]`
    /// as the `DockMaterial` brush (`None` = no override).
    pub dock_bg_override: Option<&'static str>,
    /// `#RRGGBB` accent override written into `extra["ThemeTokens"]` as the
    /// `AccentBrush` brush (`None` = no override).
    pub accent_override: Option<&'static str>,
    /// Featured in the Quick Settings one-click switcher (top six favorites).
    pub quick_settings_featured: bool,
}

/// All fifteen curated presets, led by `liquid_glass_2`. Order is the gallery order.
pub const SHELL_PRESETS: &[ShellPreset] = &[
    // 1. Liquid Glass 2 — the flagship look.
    ShellPreset {
        id: "liquid_glass_2",
        label_key: "ThemePresetLiquidGlass2",
        desc_key: "ThemePresetLiquidGlass2Desc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::SplitIslands,
        corner: DockCornerStyle::Capsule,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Dot,
        rim: GlassRimStyle::GradientRim,
        blur_sigma: 6.0,
        saturation: 1.25,
        tint_opacity: 0.14,
        edge_glow: 0.95,
        noise: 0.0,
        radius_dips: None,
        gap_dips: 22,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: true,
    },
    // 2. OS26 Liquid Glass.
    ShellPreset {
        id: "os26_liquid_glass",
        label_key: "ThemePresetOs26LiquidGlass",
        desc_key: "ThemePresetOs26LiquidGlassDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::FloatingPill,
        corner: DockCornerStyle::Capsule,
        icon_container: IconContainerStyle::FrostedBubble,
        icon_container_opacity: 0.42,
        indicator: ActiveIndicatorStyle::Dot,
        rim: GlassRimStyle::SoftHalo,
        blur_sigma: 8.0,
        saturation: 1.35,
        tint_opacity: 0.22,
        edge_glow: 0.92,
        noise: 0.0,
        radius_dips: None,
        gap_dips: 14,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: true,
    },
    // 3. One UI 8.5.
    ShellPreset {
        id: "one_ui_85",
        label_key: "ThemePresetOneUi85",
        desc_key: "ThemePresetOneUi85Desc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::FloatingPill,
        corner: DockCornerStyle::Squircle,
        icon_container: IconContainerStyle::FrostedBubble,
        icon_container_opacity: 0.38,
        indicator: ActiveIndicatorStyle::Dot,
        rim: GlassRimStyle::Sheen,
        blur_sigma: 5.0,
        saturation: 1.30,
        tint_opacity: 0.24,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: Some(24),
        gap_dips: 14,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: true,
    },
    // 4. DockLike.
    ShellPreset {
        id: "dock_like",
        label_key: "ThemePresetDockLike",
        desc_key: "ThemePresetDockLikeDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::SplitIslands,
        corner: DockCornerStyle::Subtle,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Dot,
        rim: GlassRimStyle::Sheen,
        blur_sigma: 18.0,
        saturation: 1.40,
        tint_opacity: 0.65,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: Some(10),
        gap_dips: 12,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: true,
    },
    // 5. Surface.
    ShellPreset {
        id: "surface",
        label_key: "ThemePresetSurface",
        desc_key: "ThemePresetSurfaceDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::SplitIslands,
        corner: DockCornerStyle::Squircle,
        icon_container: IconContainerStyle::FrostedBubble,
        icon_container_opacity: 0.28,
        indicator: ActiveIndicatorStyle::Bar,
        rim: GlassRimStyle::GradientRim,
        blur_sigma: 10.0,
        saturation: 1.20,
        tint_opacity: 0.30,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: Some(20),
        gap_dips: 16,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: false,
    },
    // 6. Matter.
    ShellPreset {
        id: "matter",
        label_key: "ThemePresetMatter",
        desc_key: "ThemePresetMatterDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::FloatingPill,
        corner: DockCornerStyle::Subtle,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Bar,
        rim: GlassRimStyle::Sheen,
        blur_sigma: 18.0,
        saturation: 1.20,
        tint_opacity: 0.76,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: Some(10),
        gap_dips: 14,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: true,
    },
    // 7. Frosty Glass.
    ShellPreset {
        id: "frosty_glass",
        label_key: "ThemePresetFrostyGlass",
        desc_key: "ThemePresetFrostyGlassDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::SplitIslands,
        corner: DockCornerStyle::Subtle,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Dot,
        rim: GlassRimStyle::Sheen,
        blur_sigma: 22.0,
        saturation: 1.30,
        tint_opacity: 0.20,
        edge_glow: 1.0,
        noise: 0.0,
        radius_dips: Some(12),
        gap_dips: 14,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: true,
    },
    // 8. Fluent Glass.
    ShellPreset {
        id: "fluent_glass",
        label_key: "ThemePresetFluentGlass",
        desc_key: "ThemePresetFluentGlassDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::FloatingPill,
        corner: DockCornerStyle::Subtle,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Bar,
        rim: GlassRimStyle::Sheen,
        blur_sigma: 24.0,
        saturation: 1.25,
        tint_opacity: 0.22,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: Some(10),
        gap_dips: 14,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: false,
    },
    // 9. LayerMica UI — needs the widened 2.0 vibrancy headroom.
    ShellPreset {
        id: "layer_mica_ui",
        label_key: "ThemePresetLayerMicaUi",
        desc_key: "ThemePresetLayerMicaUiDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::FullWidthBar,
        corner: DockCornerStyle::Subtle,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Dot,
        rim: GlassRimStyle::Sheen,
        blur_sigma: 14.0,
        saturation: 1.55,
        tint_opacity: 0.45,
        edge_glow: 0.88,
        noise: 0.12,
        radius_dips: Some(0),
        gap_dips: 14,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: false,
    },
    // 10. Bubbles.
    ShellPreset {
        id: "bubbles",
        label_key: "ThemePresetBubbles",
        desc_key: "ThemePresetBubblesDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::Bare,
        corner: DockCornerStyle::Capsule,
        icon_container: IconContainerStyle::FrostedBubble,
        icon_container_opacity: 0.48,
        indicator: ActiveIndicatorStyle::Dot,
        rim: GlassRimStyle::GradientRim,
        blur_sigma: 8.0,
        saturation: 1.25,
        tint_opacity: 0.20,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: None,
        gap_dips: 14,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: false,
    },
    // 11. Rosé Pine — solid matte palette with explicit color overrides.
    ShellPreset {
        id: "rose_pine",
        label_key: "ThemePresetRosePine",
        desc_key: "ThemePresetRosePineDesc",
        surface: SurfaceBackground::Solid,
        app_theme: None,
        shell: DockShellStyle::FloatingPill,
        corner: DockCornerStyle::Subtle,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Dot,
        rim: GlassRimStyle::None,
        blur_sigma: 0.0,
        saturation: 1.32,
        tint_opacity: 0.94,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: Some(10),
        gap_dips: 14,
        border_thickness: Some(1.25),
        border_color: Some("#c4a7e7"),
        dock_bg_override: Some("#232136"),
        accent_override: Some("#ebbcba"),
        quick_settings_featured: false,
    },
    // 12. Taskbar XII.
    ShellPreset {
        id: "taskbar_xii",
        label_key: "ThemePresetTaskbarXii",
        desc_key: "ThemePresetTaskbarXiiDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::SplitIslands,
        corner: DockCornerStyle::Subtle,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Bar,
        rim: GlassRimStyle::Sheen,
        blur_sigma: 6.0,
        saturation: 1.15,
        tint_opacity: 0.18,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: Some(6),
        gap_dips: 10,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: false,
    },
    // 13. Simply Transparent.
    ShellPreset {
        id: "simply_transparent",
        label_key: "ThemePresetSimplyTransparent",
        desc_key: "ThemePresetSimplyTransparentDesc",
        surface: SurfaceBackground::None,
        app_theme: None,
        shell: DockShellStyle::Bare,
        corner: DockCornerStyle::Theme,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Bar,
        rim: GlassRimStyle::None,
        blur_sigma: 0.0,
        saturation: 1.32,
        tint_opacity: 0.0,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: None,
        gap_dips: 14,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: false,
    },
    // 14. Borderless.
    ShellPreset {
        id: "borderless",
        label_key: "ThemePresetBorderless",
        desc_key: "ThemePresetBorderlessDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::SplitIslands,
        corner: DockCornerStyle::Subtle,
        icon_container: IconContainerStyle::None,
        icon_container_opacity: 0.35,
        indicator: ActiveIndicatorStyle::Dot,
        rim: GlassRimStyle::None,
        blur_sigma: 14.0,
        saturation: 1.25,
        tint_opacity: 0.50,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: Some(8),
        gap_dips: 10,
        border_thickness: Some(0.0),
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: false,
    },
    // 15. Pills.
    ShellPreset {
        id: "pills",
        label_key: "ThemePresetPills",
        desc_key: "ThemePresetPillsDesc",
        surface: SurfaceBackground::Glass,
        app_theme: None,
        shell: DockShellStyle::Bare,
        corner: DockCornerStyle::Subtle,
        icon_container: IconContainerStyle::FrostedBubble,
        icon_container_opacity: 0.36,
        indicator: ActiveIndicatorStyle::Bar,
        rim: GlassRimStyle::Sheen,
        blur_sigma: 8.0,
        saturation: 1.20,
        tint_opacity: 0.24,
        edge_glow: 0.88,
        noise: 0.0,
        radius_dips: Some(8),
        gap_dips: 14,
        border_thickness: None,
        border_color: None,
        dock_bg_override: None,
        accent_override: None,
        quick_settings_featured: false,
    },
];

/// Looks a preset up by its persisted ID (gallery highlight, Quick Settings).
pub fn find_shell_preset(id: &str) -> Option<&'static ShellPreset> {
    SHELL_PRESETS.iter().find(|preset| preset.id == id)
}

/// `extra` key holding the user's own look from before the first preset, so undoing a
/// preset brings it back instead of the stock defaults.
const USER_LOOK_KEY: &str = "ShellPresetRestore";

/// Copies the look fields between `DockSettings` and a JSON map in both directions.
/// Every field listed here is one [`apply_shell_preset`] writes; the bottom gap is not
/// among them, as presets never move the dock away from the screen edge.
macro_rules! look_fields {
    ($mode:ident, $settings:expr, $map:expr) => {
        look_fields!(@each $mode, $settings, $map,
            "DockShellStyle" => dock_shell_style,
            "DockCornerStyle" => dock_corner_style,
            "IslandGapDips" => island_gap_dips,
            "IconContainerStyle" => icon_container_style,
            "IconContainerOpacity" => icon_container_opacity,
            "ActiveIndicatorStyle" => active_indicator_style,
            "GlassRimStyle" => glass_rim_style,
            "GlassNoise" => glass_noise,
            "DockBackground" => dock_background,
            "GlassBlurSigma" => glass_blur_sigma,
            "GlassSaturation" => glass_saturation,
            "GlassEdgeGlow" => glass_edge_glow,
            "DockOpacity" => dock_opacity,
            "DockCornerRadius" => dock_corner_radius,
            "DockBorderThickness" => dock_border_thickness,
            "DockBorderColor" => dock_border_color,
            "Theme" => theme
        )
    };
    (@each save, $settings:expr, $map:expr, $($key:literal => $field:ident),*) => {
        $(
            if let Ok(value) = serde_json::to_value(&$settings.$field) {
                $map.insert($key.to_owned(), value);
            }
        )*
    };
    (@each restore, $settings:expr, $map:expr, $($key:literal => $field:ident),*) => {
        $(
            if let Some(value) = $map.get($key)
                && let Ok(parsed) = serde_json::from_value(value.clone())
            {
                $settings.$field = parsed;
            }
        )*
    };
}

/// Records the user's current look under [`USER_LOOK_KEY`] (fields and preset-owned brushes).
fn save_user_look(settings: &mut DockSettings) {
    let mut look = Map::new();
    look_fields!(save, settings, look);
    let tokens = settings.extra.get("ThemeTokens").and_then(Value::as_object);
    for key in ["DockMaterial", "AccentBrush"] {
        let value = tokens.and_then(|map| map.get(key)).cloned();
        look.insert(key.to_owned(), value.unwrap_or(Value::Null));
    }
    settings
        .extra
        .insert(USER_LOOK_KEY.to_owned(), Value::Object(look));
}

/// Drops the recorded pre-preset look (the user moved on to a hand-tuned or legacy look).
pub fn forget_user_look(settings: &mut DockSettings) {
    settings.extra.remove(USER_LOOK_KEY);
}

/// Writes every look-related `DockSettings` field from `preset` and records the
/// preset ID in `active_shell_preset`. Pins, widgets, hotkeys, profiles and all
/// other user content are never touched. The user's own look is recorded first (once,
/// while no preset is active) so [`clear_shell_preset`] can bring it back.
pub fn apply_shell_preset(settings: &mut DockSettings, preset: &ShellPreset) {
    if settings.active_shell_preset.is_none() || !settings.extra.contains_key(USER_LOOK_KEY) {
        save_user_look(settings);
    }
    settings.dock_shell_style = preset.shell;
    settings.dock_corner_style = preset.corner;
    settings.island_gap_dips = preset.gap_dips;
    settings.icon_container_style = preset.icon_container;
    settings.icon_container_opacity = preset.icon_container_opacity;
    settings.active_indicator_style = preset.indicator;
    settings.glass_rim_style = preset.rim;
    settings.glass_noise = preset.noise;
    settings.dock_background = preset.surface;
    settings.glass_blur_sigma = preset.blur_sigma;
    settings.glass_saturation = preset.saturation;
    settings.glass_edge_glow = preset.edge_glow;
    settings.dock_opacity = preset.tint_opacity;
    // `None` clears an explicit user override: Capsule/Theme derive the radius.
    settings.dock_corner_radius = preset.radius_dips;
    // Presets fully own the border; `None` restores the stock hairline.
    settings.dock_border_thickness = preset.border_thickness.unwrap_or(1.0);
    settings.dock_border_color = preset.border_color.map(str::to_owned);
    // `dock_bottom_gap_pixels` is deliberately left alone: the distance to the screen
    // edge is the user's layout choice, not part of a look.
    if let Some(theme) = preset.app_theme {
        settings.theme = theme;
    }
    sync_preset_tokens(
        &mut settings.extra,
        preset.dock_bg_override,
        preset.accent_override,
    );
    settings.active_shell_preset = Some(preset.id.to_string());
}

/// Applies `preset`, or returns to the user's prior look when it is already active.
pub fn toggle_shell_preset(settings: &mut DockSettings, preset: &ShellPreset) {
    if settings.active_shell_preset.as_deref() == Some(preset.id) {
        clear_shell_preset(settings);
    } else {
        apply_shell_preset(settings, preset);
    }
}

/// Undoes [`apply_shell_preset`]: every look field it writes returns to the user's
/// look from before the first preset (or to the stock `DockSettings::default()` value
/// when none was recorded) and no preset is active. The app theme is reset only when
/// the active preset had set it.
pub fn clear_shell_preset(settings: &mut DockSettings) {
    let preset_set_theme = settings
        .active_shell_preset
        .as_deref()
        .and_then(find_shell_preset)
        .is_some_and(|preset| preset.app_theme.is_some());
    if let Some(Value::Object(look)) = settings.extra.remove(USER_LOOK_KEY) {
        let theme = settings.theme;
        look_fields!(restore, settings, look);
        if !preset_set_theme {
            // A theme the user picked while the preset was active stays.
            settings.theme = theme;
        }
        let brush = |key: &str| look.get(key).and_then(Value::as_str).map(str::to_owned);
        let (dock_bg, accent) = (brush("DockMaterial"), brush("AccentBrush"));
        sync_preset_tokens(&mut settings.extra, dock_bg.as_deref(), accent.as_deref());
        settings.active_shell_preset = None;
        return;
    }
    let stock = DockSettings::default();
    settings.dock_shell_style = stock.dock_shell_style;
    settings.dock_corner_style = stock.dock_corner_style;
    settings.island_gap_dips = stock.island_gap_dips;
    settings.icon_container_style = stock.icon_container_style;
    settings.icon_container_opacity = stock.icon_container_opacity;
    settings.active_indicator_style = stock.active_indicator_style;
    settings.glass_rim_style = stock.glass_rim_style;
    settings.glass_noise = stock.glass_noise;
    settings.dock_background = stock.dock_background;
    settings.glass_blur_sigma = stock.glass_blur_sigma;
    settings.glass_saturation = stock.glass_saturation;
    settings.glass_edge_glow = stock.glass_edge_glow;
    settings.dock_opacity = stock.dock_opacity;
    settings.dock_corner_radius = stock.dock_corner_radius;
    settings.dock_border_thickness = stock.dock_border_thickness;
    settings.dock_border_color = stock.dock_border_color;
    if preset_set_theme {
        settings.theme = stock.theme;
    }
    sync_preset_tokens(&mut settings.extra, None, None);
    settings.active_shell_preset = None;
}

/// Rewrites the preset-owned brushes in `extra["ThemeTokens"]`. `DockMaterial`
/// (dock fill) and `AccentBrush` (accent) are the only keys managed here, so a
/// user's unrelated token edits and theme-pack tokens survive a preset switch;
/// the map is dropped entirely once it holds no overrides.
fn sync_preset_tokens(extra: &mut Map<String, Value>, dock_bg: Option<&str>, accent: Option<&str>) {
    let owned: [(&str, Option<&str>); 2] = [("DockMaterial", dock_bg), ("AccentBrush", accent)];
    if !extra.contains_key("ThemeTokens") && owned.iter().all(|(_, value)| value.is_none()) {
        return;
    }
    let entry = extra
        .entry("ThemeTokens".to_owned())
        .and_modify(|value| {
            if !value.is_object() {
                *value = Value::Object(Map::new());
            }
        })
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(tokens) = entry else {
        return;
    };
    for (key, value) in owned {
        match value {
            Some(hex) => {
                tokens.insert(key.to_owned(), Value::String(hex.to_owned()));
            }
            None => {
                tokens.remove(key);
            }
        }
    }
    if tokens.is_empty() {
        extra.remove("ThemeTokens");
    }
}

/// Resolves the dock surface corner radius in DIPs for the active corner style.
///
/// - `Capsule`: perfectly round ends (`pill_height_dips * 0.5`).
/// - `Squircle`: soft superellipse feel (`pill_height_dips * 0.36`, clamped to `12..=24`).
/// - `Subtle`: the fixed 8 DIP micro-radius.
/// - `Theme`: the pre-gallery behavior — the explicit `dock_corner_radius` override
///   or the size-profile/theme token (`DockSettings::corner_radius_dips`).
pub fn resolve_dock_corner_radius(settings: &DockSettings, pill_height_dips: f32) -> f32 {
    match settings.dock_corner_style {
        DockCornerStyle::Capsule => pill_height_dips * 0.5,
        DockCornerStyle::Squircle => (pill_height_dips * 0.36).clamp(12.0, 24.0),
        DockCornerStyle::Subtle => 8.0,
        DockCornerStyle::Theme => settings.corner_radius_dips(),
    }
}

/// Featured presets for the Quick Settings one-click switcher, in gallery order.
pub fn featured_shell_presets() -> impl Iterator<Item = &'static ShellPreset> {
    SHELL_PRESETS
        .iter()
        .filter(|preset| preset.quick_settings_featured)
}

#[cfg(test)]
mod tests;
