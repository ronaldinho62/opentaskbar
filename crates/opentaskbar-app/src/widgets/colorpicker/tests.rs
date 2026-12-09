use super::*;

fn colors(list: &[(u8, u8, u8)]) -> std::collections::VecDeque<Rgb> {
    list.iter().copied().collect()
}

#[test]
fn active_color_is_the_newest_pick() {
    let picks = colors(&[(0x38, 0xBD, 0xF8), (0xDC, 0x26, 0x26)]);
    assert_eq!(active_color(&picks), Some((0x38, 0xBD, 0xF8)));
    assert_eq!(active_color(&std::collections::VecDeque::new()), None);
}

#[test]
fn recording_moves_the_pick_to_the_front_and_caps_the_list() {
    let shared = picked_colors_shared_from(std::collections::VecDeque::new());
    let blue = (0x38, 0xBD, 0xF8);
    let red = (0xDC, 0x26, 0x26);
    record_picked_color(&shared, red);
    record_picked_color(&shared, blue);
    // Recording the older pick again promotes it back to the front.
    record_picked_color(&shared, red);
    let guard = shared.lock().unwrap();
    assert_eq!(guard.front(), Some(&red));
    assert_eq!(guard.len(), 2);
    drop(guard);
    // The list never exceeds the eight-pick journal cap.
    for i in 0..16u8 {
        record_picked_color(&shared, (i, i, i));
    }
    let (len, front) = {
        let guard = shared.lock().unwrap();
        (guard.len(), guard.front().copied())
    };
    assert_eq!(len, PICKED_COLORS_MAX);
    assert_eq!(front, Some((15, 15, 15)));
}

#[test]
fn chip_lines_show_hex_and_rgb_notation() {
    let picks = colors(&[(0x38, 0xBD, 0xF8)]);
    let (top, bottom) = colorpicker_chip_lines(&picks);
    assert_eq!(top, "#38BDF8");
    assert_eq!(bottom, "rgb(56, 189, 248)");
    // No picks yet: dashes and the empty-state line.
    let (top, bottom) = colorpicker_chip_lines(&std::collections::VecDeque::new());
    assert_eq!(top, "—");
    assert_eq!(bottom, loc::t("EyedropperNoColors"));
}

#[test]
fn swatch_chip_color_adapts_per_theme() {
    let rgb = (0x38, 0xBD, 0xF8);
    // Dark chrome shows the exact picked color.
    assert_eq!(swatch_chip_color(rgb, true), rgb);
    // Light chrome darkens it for AA contrast while keeping the hue.
    let light = swatch_chip_color(rgb, false);
    assert_ne!(light, rgb);
    let (dark_h, _, _) = color_math::rgb_to_hsl(light);
    let (picked_h, _, _) = color_math::rgb_to_hsl(rgb);
    let delta = (i32::from(dark_h) - i32::from(picked_h)).abs() % 360;
    assert!(delta <= 2, "light-chrome tone lost the picked hue");
}

#[test]
fn flyout_lights_up_in_the_exact_picked_color() {
    let picks = colors(&[(0x38, 0xBD, 0xF8), (0xDC, 0x26, 0x26)]);
    let spec = build_colorpicker_flyout(&picks, true);
    assert_eq!(
        spec.atmosphere,
        Some(SurfaceAtmosphere::ColorSwatch {
            rgb: (0x38, 0xBD, 0xF8)
        })
    );
    let FlyoutBlock::HeroHeader {
        glyph,
        title,
        subtitle,
        ..
    } = &spec.blocks[0]
    else {
        panic!("first block must be the hero header");
    };
    assert_eq!(*glyph, EYEDROPPER_GLYPH);
    assert_eq!(title, "#38BDF8");
    assert_eq!(
        subtitle.as_deref(),
        Some("rgb(56, 189, 248) · hsl(198, 93%, 60%)")
    );
    // Copy HEX / Copy RGB buttons ride under the hero.
    let FlyoutBlock::ButtonBar(buttons) = &spec.blocks[1] else {
        panic!("second block must be the action button bar");
    };
    assert_eq!(buttons[0].label, loc::t("EyedropperPick"));
    assert_eq!(buttons[1].label, loc::t("EyedropperCopyHex"));
    assert_eq!(buttons[2].label, loc::t("EyedropperCopyRgb"));
    // The second-newest pick renders as a clickable recent swatch row.
    let recent: Vec<_> = spec
        .blocks
        .iter()
        .filter_map(|block| match block {
            FlyoutBlock::GlyphActionRow { id, title, .. } => Some((*id, title.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(recent, vec![(100, "#DC2626".to_owned())]);
}

#[test]
fn empty_flyout_keeps_a_neutral_atmosphere_and_hint() {
    let spec = build_colorpicker_flyout(&std::collections::VecDeque::new(), false);
    assert_eq!(spec.atmosphere, None);
    let FlyoutBlock::HeroHeader { title, .. } = &spec.blocks[0] else {
        panic!("hero header");
    };
    assert_eq!(title, &loc::t("WidgetColorPicker"));
    assert!(spec.blocks.iter().any(
        |block| matches!(block, FlyoutBlock::Note(note) if note == &loc::t("EyedropperPickHint"))
    ));
}

#[test]
#[ignore = "writes to the real clipboard, so every test run lands in the user's clipboard history"]
fn clipboard_write_is_synchronous_and_reported() {
    // On a CI machine the clipboard may be contended; the contract to verify is
    // that the call neither panics nor blocks, and reports a bool.
    let _ = copy_text_to_clipboard("#38BDF8");
    // A second write (already open by us) must also be safe.
    let _ = copy_text_to_clipboard("rgb(56, 189, 248)");
}

#[test]
fn bgra_buffer_lookup_decodes_exact_rgb_and_rejects_oob() {
    // 2×2 top-down BGRA image:
    // (0,0)=red (255,0,0), (1,0)=green (0,255,0)
    // (0,1)=blue (0,0,255), (1,1)=sky (56,189,248)
    let bgra = [
        0x00, 0x00, 0xFF, 0xFF, // (0,0)
        0x00, 0xFF, 0x00, 0xFF, // (1,0)
        0xFF, 0x00, 0x00, 0xFF, // (0,1)
        0xF8, 0xBD, 0x38, 0xFF, // (1,1)
    ];
    assert_eq!(
        overlay::pixel_from_bgra_slice(&bgra, 2, 2, 0, 0),
        Some((255, 0, 0))
    );
    assert_eq!(
        overlay::pixel_from_bgra_slice(&bgra, 2, 2, 1, 0),
        Some((0, 255, 0))
    );
    assert_eq!(
        overlay::pixel_from_bgra_slice(&bgra, 2, 2, 0, 1),
        Some((0, 0, 255))
    );
    assert_eq!(
        overlay::pixel_from_bgra_slice(&bgra, 2, 2, 1, 1),
        Some((56, 189, 248))
    );
    assert_eq!(overlay::pixel_from_bgra_slice(&bgra, 2, 2, -1, 0), None);
    assert_eq!(overlay::pixel_from_bgra_slice(&bgra, 2, 2, 2, 0), None);
    assert_eq!(overlay::pixel_from_bgra_slice(&bgra, 2, 2, 0, 2), None);
    assert_eq!(overlay::pixel_from_bgra_slice(&bgra[..8], 2, 2, 1, 1), None);
}

#[test]
fn loupe_hud_flips_and_clamps_within_primary_and_negative_monitors() {
    let hud = (overlay::HUD_W, overlay::HUD_H);
    let primary = (0, 0, 1920, 1080);

    // Center of primary monitor: sits bottom-right of cursor.
    let (x, y) = overlay::place_loupe_hud((500, 400), hud, primary);
    assert!(x > 500 && x + hud.0 <= 1920);
    assert!(y > 400 && y + hud.1 <= 1080);

    // Near bottom-right corner: flips both left and up while staying inside monitor.
    let (x, y) = overlay::place_loupe_hud((1910, 1070), hud, primary);
    assert!(x + hud.0 < 1910 && x >= 0);
    assert!(y + hud.1 < 1070 && y >= 0);

    // Secondary monitor on the left with negative X coordinates.
    let left_mon = (-1920, 0, 0, 1080);
    let (x, y) = overlay::place_loupe_hud((-10, 1070), hud, left_mon);
    assert!(x >= -1920 && x + hud.0 <= 0);
    assert!(y >= 0 && y + hud.1 <= 1080);
    assert!(
        x + hud.0 < -10,
        "must flip left on right edge of negative monitor"
    );
}

#[test]
fn loupe_renderer_draws_center_reticle_and_live_swatch() {
    let mut buf = vec![0u8; (overlay::HUD_W as usize) * (overlay::HUD_H as usize) * 4];
    let center = (0x38, 0xBD, 0xF8);
    overlay::render_loupe_pixels(&mut buf, center, |dx, dy| {
        if dx == 0 && dy == 0 {
            center
        } else {
            (0x20, 0x30, 0x40)
        }
    });
    // Interior of the center magnified cell holds the exact center pixel.
    let mid_x = 10 + overlay::LOUPE_RADIUS * overlay::LOUPE_CELL_PX + overlay::LOUPE_CELL_PX / 2;
    let mid_y = 10 + overlay::LOUPE_RADIUS * overlay::LOUPE_CELL_PX + overlay::LOUPE_CELL_PX / 2;
    assert_eq!(
        overlay::pixel_from_bgra_slice(&buf, overlay::HUD_W, overlay::HUD_H, mid_x, mid_y),
        Some(center)
    );
    // Double-ring target reticle: inner white, outer black around center cell.
    let cx0 = 10 + overlay::LOUPE_RADIUS * overlay::LOUPE_CELL_PX;
    let cy0 = 10 + overlay::LOUPE_RADIUS * overlay::LOUPE_CELL_PX;
    assert_eq!(
        overlay::pixel_from_bgra_slice(&buf, overlay::HUD_W, overlay::HUD_H, cx0, cy0),
        Some((255, 255, 255))
    );
    assert_eq!(
        overlay::pixel_from_bgra_slice(&buf, overlay::HUD_W, overlay::HUD_H, cx0 - 1, cy0 - 1),
        Some((0, 0, 0))
    );
    // Live color swatch interior matches the picked color.
    let sw_mid_x = 10 + 16;
    let sw_mid_y = 10 + overlay::LOUPE_GRID_PX + 10 + 16;
    assert_eq!(
        overlay::pixel_from_bgra_slice(&buf, overlay::HUD_W, overlay::HUD_H, sw_mid_x, sw_mid_y),
        Some(center)
    );
}

#[test]
fn pick_session_guard_enforces_single_instance_and_releases_on_drop() {
    let first = overlay::PickSessionGuard::try_acquire();
    assert!(first.is_some());
    assert!(overlay::PickSessionGuard::try_acquire().is_none());
    drop(first);
    assert!(overlay::PickSessionGuard::try_acquire().is_some());
}

#[test]
fn rect_intersection_and_colorref_packing_are_exact() {
    use windows_sys::Win32::Foundation::RECT;
    let a = RECT {
        left: 10,
        top: 10,
        right: 50,
        bottom: 50,
    };
    let b = RECT {
        left: 49,
        top: 49,
        right: 90,
        bottom: 90,
    };
    let c = RECT {
        left: 50,
        top: 10,
        right: 90,
        bottom: 50,
    };
    assert!(overlay::rects_intersect(a, b));
    assert!(!overlay::rects_intersect(a, c));
    assert_eq!(overlay::rgb_to_colorref((0x12, 0x34, 0x56)), 0x0056_3412);
}
