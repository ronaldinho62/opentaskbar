//! Settings → Theme Gallery: the 15 curated `SHELL_PRESETS` as one-click cards.
//!
//! Every card draws an authentic mini dock preview straight from the preset data, so the
//! gallery shows the real silhouette (split capsules / floating pill / full-width bar / bare
//! icons), the real icon bubbles, the real indicator shape and the real rim treatment instead
//! of a generic swatch strip.
#![allow(dead_code)]
use crate::ui::settings::*;

use opentaskbar_core::settings::{
    ActiveIndicatorStyle, DockCornerStyle, DockShellStyle, GlassRimStyle, IconContainerStyle,
    SurfaceBackground,
};

use crate::design::shell_style::{
    SHELL_PRESETS, ShellPreset, find_shell_preset, toggle_shell_preset,
};

/// Mini app-icon palette: six vivid colors keep every preview recognizably "apps".
const MINI_ICON_COLORS: [u32; 6] = [
    0xFF5F_57FF,
    0xFEBC_2EFF,
    0x28C8_40FF,
    0x4C9A_FEFF,
    0xA855_F7FF,
    0xF472_B6FF,
];

/// `0xRRGGBBAA` → RGB channels only.
const fn rgb(color: u32) -> u32 {
    (color >> 8) & 0x00ff_ffff
}

/// Replaces the alpha byte of an `0xRRGGBBAA` color.
fn with_alpha(color: u32, alpha: u8) -> u32 {
    (rgb(color) << 8) | u32::from(alpha)
}

/// Linear blend of two `0xRRGGBBAA` colors (alpha follows `from`).
fn mix(from: u32, to: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0.0, 1.0);
    let mut out = 0u32;
    for shift in [24u32, 16, 8, 0] {
        let a = ((from >> shift) & 0xff) as f32;
        let b = ((to >> shift) & 0xff) as f32;
        let value = (a + (b - a) * amount).round() as u32;
        out |= (value & 0xff) << shift;
    }
    out
}

/// Parses a preset's `#RRGGBB` override into `0xRRGGBBAA`.
fn preset_color(hex: Option<&str>) -> Option<u32> {
    hex.and_then(crate::design::brush::parse_hex)
        .map(crate::design::tokens::Rgba::to_gpui)
}

/// Curated atmospheric mini-wallpaper gradient `(top, bottom)` per preset family.
///
/// Vivid, instantly recognizable backdrops make the glass translucency, the blur feel
/// and the split-island gaps pop in the tiny previews: bright emerald/sky daylight for
/// the flagship clear capsules, deep arctic sapphire-violet, warm sunset rose-plum,
/// crisp ocean-cyan, and dark midnight aurora. Unknown presets keep the accent-tinted
/// derivation.
fn preset_wallpaper(preset: &ShellPreset, accent: u32, canvas: u32) -> (u32, u32) {
    match preset.id {
        // Liquid Glass 2 — bright emerald/sky daylight so the clear capsules glow.
        "liquid_glass_2" => (0x35AF_EFFF, 0x2FB8_82FF),
        // OS26 Liquid Glass / Frosty Glass — deep arctic sapphire fading to violet.
        "os26_liquid_glass" | "frosty_glass" => (0x2050_C8FF, 0x6A3C_BFFF),
        // Rosé Pine / Matter — warm sunset rose fading to plum.
        "rose_pine" | "matter" => (0xE57F_8AFF, 0x7A3A_63FF),
        // One UI 8.5 / Surface / Fluent Glass — crisp ocean-cyan.
        "one_ui_85" | "surface" | "fluent_glass" => (0x22C4_E8FF, 0x0B67_8CFF),
        // Bubbles / Pills / Simply Transparent — dark midnight aurora.
        "bubbles" | "pills" | "simply_transparent" => (0x0B11_2BFF, 0x0E55_3DFF),
        // DockLike — golden-hour amber fading into dusk violet.
        "dock_like" => (0xE7A3_4CFF, 0x6E3A_6EFF),
        // LayerMica UI — layered slate morning haze.
        "layer_mica_ui" => (0x4C63_87FF, 0x1C26_3DFF),
        // Taskbar XII — deep indigo night.
        "taskbar_xii" => (0x2B37_9EFF, 0x171C_40FF),
        // Borderless — soft misty dawn grey-blue.
        "borderless" => (0x93AC_BEFF, 0x5470_7FFF),
        _ => (
            with_alpha(mix(accent, canvas, 0.55), 0xff),
            with_alpha(mix(accent, canvas, 0.88), 0xff),
        ),
    }
}

impl SettingsView {
    /// The whole gallery section: heading + hint and the responsive card grid.
    pub(crate) fn render_theme_gallery(
        &self,
        t: &UiTheme,
        is_dark: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header = self
            .mark_target(
                "ThemeGallery",
                t,
                div().w_full().px(px(16.0)).pt(px(12.0)).pb(px(2.0)).child(
                    div()
                        .w_full()
                        .text_size(px(fonts::scaled_size(12.0)))
                        .text_color(rgba(t.text_secondary))
                        .child(loc::t("ThemeGalleryHint")),
                ),
            )
            .into_any_element();

        let mut grid = div()
            .w_full()
            .px(px(16.0))
            .pt(px(10.0))
            .pb(px(14.0))
            .flex()
            .flex_wrap()
            .gap(px(12.0));
        for preset in SHELL_PRESETS {
            grid = grid.child(self.render_shell_preset_card(t, is_dark, preset, cx));
        }

        section_card(
            t,
            loc::t("ThemeGallery"),
            vec![header, grid.into_any_element()],
        )
        .into_any_element()
    }

    /// One clickable preset card: live mini dock, localized name, one-line description and an
    /// accent ring while the preset is the active dock look.
    fn render_shell_preset_card(
        &self,
        t: &UiTheme,
        is_dark: bool,
        preset: &'static ShellPreset,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.settings.active_shell_preset.as_deref() == Some(preset.id);
        let border_color = if active { t.accent } else { t.border };
        let border_width = if active { 2.0 } else { 1.0 };
        let hover_bg = t.surface_hover;
        let preset_id = preset.id;

        div()
            .id(SharedString::from(format!("theme-shell-{preset_id}")))
            .w(px(212.0))
            .flex_shrink_0()
            .p(px(9.0))
            .rounded(px(12.0))
            .bg(rgba(t.surface))
            .border(px(border_width))
            .border_color(rgba(border_color))
            .flex()
            .flex_col()
            .gap(px(7.0))
            .cursor_pointer()
            .hover(move |s| s.bg(rgba(hover_bg)))
            .active(|s| s.opacity(0.88))
            .on_click(cx.listener(move |this, _, win, cx| {
                if let Some(preset) = find_shell_preset(preset_id) {
                    toggle_shell_preset(&mut this.settings, preset);
                    this.apply_theme_change(Some(win), false, cx);
                }
            }))
            .child(Self::shell_preset_preview(t, is_dark, preset))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(fonts::scaled_size(12.5)))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(t.text_primary))
                            .child(loc::t(preset.label_key)),
                    )
                    .when(active, |row| {
                        row.child(badge(t, loc::t("ThemeActive"), true))
                    }),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(fonts::scaled_size(10.5)))
                    .text_color(rgba(t.text_secondary))
                    .child(loc::t(preset.desc_key)),
            )
            .into_any_element()
    }

    /// ~190×52 live preview: a curated five-band atmospheric wallpaper gradient behind
    /// the preset's real dock shape.
    fn shell_preset_preview(t: &UiTheme, is_dark: bool, preset: &ShellPreset) -> AnyElement {
        let accent = preset_color(preset.accent_override).unwrap_or(t.accent);
        let canvas = if is_dark {
            t.canvas_bg
        } else {
            t.surface_muted
        };
        let (wallpaper_top, wallpaper_bottom) = preset_wallpaper(preset, accent, canvas);
        let band = |index: usize| {
            div().w_full().bg(rgba(mix(
                wallpaper_top,
                wallpaper_bottom,
                index as f32 / 4.0,
            )))
        };

        div()
            .w_full()
            .h(px(52.0))
            .rounded(px(9.0))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0x0000_0026_u32))
            .flex()
            .flex_col()
            .child(band(0).h(px(8.0)))
            .child(band(1).h(px(6.0)))
            .child(
                band(2)
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .child(Self::preview_dock_row(is_dark, preset, accent)),
            )
            .child(band(3).h(px(6.0)))
            .child(band(4).h(px(8.0)))
            .into_any_element()
    }

    /// The dock silhouette itself: two capsules, one pill, an edge-to-edge bar, or bare icons.
    fn preview_dock_row(is_dark: bool, preset: &ShellPreset, accent: u32) -> AnyElement {
        let dock_base = preset_color(preset.dock_bg_override).unwrap_or(if is_dark {
            0x1414_1AFF
        } else {
            0xFFFF_FFF2
        });
        let fill_alpha = match preset.surface {
            SurfaceBackground::None => 0u32,
            SurfaceBackground::Solid => 0xff,
            SurfaceBackground::Glass | SurfaceBackground::TrueBlack => {
                (preset.tint_opacity.clamp(0.0, 1.0) * 235.0).round() as u32
            }
        };
        let fill = with_alpha(dock_base, fill_alpha.min(0xff) as u8);
        // The preset's explicit border wins, then the rim treatment decides the hairline.
        let (rim_width, rim_color) = if let Some(hex) = preset.border_color {
            (1.0f32, preset_color(Some(hex)).unwrap_or(accent))
        } else if preset.border_thickness == Some(0.0) {
            (0.0, 0x0000_0000_u32)
        } else {
            match preset.rim {
                GlassRimStyle::GradientRim => (1.0, with_alpha(accent, 0xb4)),
                GlassRimStyle::SoftHalo => (1.0, 0xFFFF_FF46_u32),
                GlassRimStyle::Sheen => (1.0, 0xFFFF_FF38_u32),
                GlassRimStyle::None => (0.0, 0x0000_0000_u32),
            }
        };
        let radius = match preset.corner {
            // A capsule matches the 22 px preview height.
            DockCornerStyle::Capsule => 11.0,
            DockCornerStyle::Squircle => 8.0,
            DockCornerStyle::Subtle => 4.0,
            DockCornerStyle::Theme => 7.0,
        };
        let gap = (preset.gap_dips as f32 * 0.5).clamp(3.0, 12.0);
        let capsule = |range: std::ops::Range<usize>, stretch: bool| {
            div()
                .h(px(22.0))
                .px(px(5.0))
                .rounded(px(radius))
                .bg(rgba(fill))
                .border(px(rim_width))
                .border_color(rgba(rim_color))
                .flex()
                .items_center()
                .gap(px(3.0))
                .when(stretch, gpui::Styled::w_full)
                .children((range).map(|index| {
                    Self::preview_icon_column(
                        preset,
                        accent,
                        MINI_ICON_COLORS[index % MINI_ICON_COLORS.len()],
                        index == 0,
                    )
                }))
        };

        let row = div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center();
        match preset.shell {
            DockShellStyle::SplitIslands => {
                row.gap(px(gap))
                    .child(capsule(0..3, false))
                    .child(Self::preview_widget_island(
                        fill, rim_width, rim_color, radius,
                    ))
            }
            DockShellStyle::FloatingPill => row.child(capsule(0..6, false)),
            DockShellStyle::FullWidthBar => row.px(px(2.0)).child(capsule(0..6, true)),
            DockShellStyle::Bare => row.gap(px(5.0)).children((0..6).map(|index| {
                Self::preview_icon_column(
                    preset,
                    accent,
                    MINI_ICON_COLORS[index % MINI_ICON_COLORS.len()],
                    index == 0,
                )
            })),
        }
        .into_any_element()
    }

    /// The right split island reads as "widgets & clock": two subtle system-tray status
    /// dots plus a crisp miniature white clock pill (`12:30`-style), so users instantly
    /// see "left = apps, right = widgets & clock" instead of a second app capsule.
    fn preview_widget_island(fill: u32, rim_width: f32, rim_color: u32, radius: f32) -> AnyElement {
        div()
            .h(px(22.0))
            .px(px(5.0))
            .rounded(px(radius))
            .bg(rgba(fill))
            .border(px(rim_width))
            .border_color(rgba(rim_color))
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .size(px(3.0))
                    .rounded(px(1.5))
                    .bg(rgba(0xFFFF_FF8C_u32)),
            )
            .child(
                div()
                    .size(px(3.0))
                    .rounded(px(1.5))
                    .bg(rgba(0xFFFF_FF59_u32)),
            )
            .child(
                div()
                    .w(px(16.0))
                    .h(px(7.0))
                    .rounded(px(3.5))
                    .bg(rgba(0xFFFF_FFD9_u32))
                    .border_1()
                    .border_color(rgba(0x0000_0014_u32)),
            )
            .into_any_element()
    }

    /// One mini icon plus the active indicator: dot, accent bar, or a highlight tile.
    fn preview_icon_column(
        preset: &ShellPreset,
        accent: u32,
        color: u32,
        active: bool,
    ) -> AnyElement {
        let glyph = div().size(px(11.0)).rounded(px(3.5)).bg(rgba(color));
        let tile_highlight = active && preset.indicator == ActiveIndicatorStyle::Tile;
        let glyph: AnyElement = match preset.icon_container {
            IconContainerStyle::None => glyph.into_any_element(),
            IconContainerStyle::FrostedBubble => {
                let alpha = (preset.icon_container_opacity.clamp(0.0, 1.0) * 255.0) as u8;
                div()
                    .p(px(3.0))
                    .rounded(px(8.0))
                    .bg(rgba(with_alpha(0x00ff_ffff, alpha / 2)))
                    .border_1()
                    .border_color(rgba(with_alpha(0x00ff_ffff, alpha)))
                    .child(glyph)
                    .into_any_element()
            }
            IconContainerStyle::SolidBubble => {
                let alpha = (preset.icon_container_opacity.clamp(0.0, 1.0) * 255.0) as u8;
                div()
                    .p(px(3.0))
                    .rounded(px(6.0))
                    .bg(rgba(with_alpha(accent, alpha)))
                    .child(glyph)
                    .into_any_element()
            }
        };
        let glyph = if tile_highlight {
            div()
                .p(px(1.5))
                .rounded(px(4.5))
                .bg(rgba(with_alpha(accent, 0x59)))
                .border_1()
                .border_color(rgba(with_alpha(accent, 0x99)))
                .child(glyph)
                .into_any_element()
        } else {
            glyph
        };

        let mut column = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(1.0))
            .child(glyph);
        if active {
            column = match preset.indicator {
                // Crisp glowing dot: a translucent accent halo rings the solid core.
                ActiveIndicatorStyle::Dot => column.child(
                    div()
                        .relative()
                        .size(px(7.0))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(3.5))
                                .bg(rgba(with_alpha(accent, 0x55))),
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(div().size(px(3.0)).rounded(px(1.5)).bg(rgba(accent))),
                        ),
                ),
                // Wide bright accent bar underneath the active icon.
                ActiveIndicatorStyle::Bar => {
                    column.child(div().w(px(11.0)).h(px(2.5)).rounded(px(1.25)).bg(rgba(mix(
                        accent,
                        0xFFFF_FFFF,
                        0.35,
                    ))))
                }
                ActiveIndicatorStyle::Tile => column,
            };
        }
        column.into_any_element()
    }
}
