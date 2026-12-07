use super::*;

#[test]
fn hex_formatting_and_parsing_round_trip() {
    for rgb in [
        (0x38, 0xBD, 0xF8),
        (0, 0, 0),
        (255, 255, 255),
        (0xDC, 0x26, 0x26),
        (0x06, 0x36, 0x2C),
    ] {
        let hex = format_color_hex(rgb);
        assert_eq!(parse_color_hex(&hex), Some(rgb));
        assert_eq!(parse_color_hex(hex.trim_start_matches('#')), Some(rgb));
    }
    assert_eq!(format_color_hex((0x38, 0xBD, 0xF8)), "#38BDF8");
    assert_eq!(parse_color_hex("12345"), None);
    assert_eq!(parse_color_hex("#12345Z"), None);
    assert_eq!(parse_color_hex(""), None);
}

#[test]
fn rgb_and_hsl_css_notation() {
    let rgb = (0x38, 0xBD, 0xF8);
    assert_eq!(format_color_rgb(rgb), "rgb(56, 189, 248)");
    let (h, s, l) = rgb_to_hsl(rgb);
    assert_eq!(format_color_hsl(rgb), format!("hsl({h}, {s}%, {l}%)"));
}

#[test]
fn hsl_conversions_match_reference_values() {
    // Pure hues.
    assert_eq!(rgb_to_hsl((255, 0, 0)), (0, 100, 50));
    assert_eq!(rgb_to_hsl((0, 255, 0)), (120, 100, 50));
    assert_eq!(rgb_to_hsl((0, 0, 255)), (240, 100, 50));
    // Grayscale carries no saturation or hue.
    assert_eq!(rgb_to_hsl((0, 0, 0)), (0, 0, 0));
    assert_eq!(rgb_to_hsl((255, 255, 255)), (0, 0, 100));
    assert_eq!(rgb_to_hsl((128, 128, 128)), (0, 0, 50));

    // hsl -> rgb inverts rgb -> hsl for representative colors.
    for rgb in [
        (0x38, 0xBD, 0xF8),
        (0xDC, 0x26, 0x26),
        (0x0D, 0x94, 0x88),
        (0xFB, 0xBF, 0x24),
        (0x7C, 0x3A, 0xED),
    ] {
        let (h, s, l) = rgb_to_hsl(rgb);
        let back = hsl_to_rgb(h, s, l);
        for (a, b) in [rgb.0, rgb.1, rgb.2].iter().zip([back.0, back.1, back.2]) {
            assert!(
                (i32::from(*a) - i32::from(b)).abs() <= 3,
                "hsl round trip drifted for {rgb:?}: {back:?}"
            );
        }
    }
    assert_eq!(hsl_to_rgb(0, 100, 50), (255, 0, 0));
    assert_eq!(hsl_to_rgb(0, 0, 100), (255, 255, 255));
    assert_eq!(hsl_to_rgb(300, 0, 0), (0, 0, 0));
}

#[test]
fn colorref_byte_order_is_blue_green_red() {
    // COLORREF layout is 0x00BBGGRR.
    assert_eq!(colorref_to_rgb(0x00F8_BD38), (0x38, 0xBD, 0xF8));
    assert_eq!(colorref_to_rgb(0x0000_FF00), (0x00, 0xFF, 0x00));
    assert_eq!(colorref_to_rgb(0x00FF_FFFF), (255, 255, 255));
    assert_eq!(colorref_to_rgb(0), (0, 0, 0));
}

#[test]
fn swatch_palette_keeps_the_picked_hue_in_both_themes() {
    for rgb in [
        (0x38, 0xBD, 0xF8),
        (0xDC, 0x26, 0x26),
        (0x0D, 0x94, 0x88),
        (0xF5, 0x9E, 0x0B),
    ] {
        let (picked_h, _, _) = rgb_to_hsl(rgb);
        for dark in [true, false] {
            let pal = swatch_ambient_palette(rgb, dark);
            // Mid-toned picks keep the exact swatch hue in the middle stop;
            // the companion and highlight stops reuse the same hue family.
            for stop in pal.colors {
                let (h, _, _) = rgb_to_hsl(stop);
                assert!(
                    hue_close(h, picked_h),
                    "stop {stop:?} lost the picked hue {picked_h} of {rgb:?} (dark={dark})"
                );
            }
            // Luminance bounds preserve AA ink contrast in both themes.
            for stop in pal.colors {
                let luma = crate::media_ambient::relative_luminance(stop);
                if dark {
                    assert!(luma <= 0.75, "dark wash stop too bright: {stop:?}");
                } else {
                    assert!(luma >= 0.18, "light wash stop too dark: {stop:?}");
                }
            }
        }
    }
}

#[test]
fn swatch_palette_uses_the_exact_mid_tone_pick_as_its_middle_stop() {
    // A mid-toned sky blue is never rescaled in the dark wash: the flyout
    // literally lights up in the picked color.
    let pal = swatch_ambient_palette((0x38, 0xBD, 0xF8), true);
    assert_eq!(pal.colors[1], (0x38, 0xBD, 0xF8));
}

fn hue_close(a: u16, b: u16) -> bool {
    let d = (i32::from(a) - i32::from(b))
        .abs()
        .min(360 - (i32::from(a) - i32::from(b)).abs());
    d <= 2
}

#[test]
fn swatch_palette_is_monochrome_only_for_gray_picks() {
    assert!(swatch_ambient_palette((128, 128, 128), true).is_monochrome);
    assert!(!swatch_ambient_palette((0x38, 0xBD, 0xF8), false).is_monochrome);
    // Pure black keeps a readable mid-dark swatch stop instead of a void.
    let pal = swatch_ambient_palette((0, 0, 0), true);
    assert!(crate::media_ambient::relative_luminance(pal.colors[1]) > 0.0);
}

#[test]
fn recent_picks_dedupe_cap_and_order() {
    let picks = vec![(1, 2, 3), (1, 2, 3), (4, 5, 6)];
    let normalized = normalize_picked_colors(&picks);
    assert_eq!(normalized.len(), 2);
    assert_eq!(normalized.front(), Some(&(1, 2, 3)));

    let many: Vec<Rgb> = (0..20u8).map(|i| (i, i, i)).collect();
    assert_eq!(normalize_picked_colors(&many).len(), PICKED_COLORS_MAX);
    // The newest entries (front of the input) are the ones kept.
    let normalized = normalize_picked_colors(&many);
    assert_eq!(normalized.front(), Some(&(0, 0, 0)));
}

#[test]
fn picked_colors_journal_round_trips_through_disk() {
    let dir = std::env::temp_dir().join(format!("otb-color-tests-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("picked_colors.json");

    // Missing file: empty list, no panic.
    let _ = std::fs::remove_file(&path);
    assert!(load_picked_colors_from(&path).is_empty());

    let colors = normalize_picked_colors(&[(0x38, 0xBD, 0xF8), (0xDC, 0x26, 0x26)]);
    save_picked_colors_to(&path, &colors);
    let loaded = load_picked_colors_from(&path);
    assert_eq!(loaded, colors);

    // Corrupt file: silently empty, never a panic.
    let _ = std::fs::write(&path, "{not json");
    assert!(load_picked_colors_from(&path).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
