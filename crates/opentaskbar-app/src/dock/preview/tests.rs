use super::*;

#[test]
fn invalid_windows_produce_unavailable_thumbnail() {
    let bounds = RECT {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };
    let item = PreviewItem {
        hwnd: 0,
        pid: std::process::id(),
        title: String::new(),
    };
    assert_eq!(
        register_dwm_thumbnail(std::ptr::null_mut(), &item, bounds),
        0
    );
}

#[test]
fn overlay_window_stays_inside_screen() {
    assert_eq!(
        position_overlay_window(400, 200, 500, 300, (1920, 1080), 8),
        (300, 100)
    );
    assert_eq!(
        position_overlay_window(400, 200, -100, -50, (1920, 1080), 8),
        (8, 8)
    );
    assert_eq!(
        position_overlay_window(400, 200, 5000, 5000, (1920, 1080), 8),
        (1512, 872)
    );
}

#[test]
fn six_cards_fit_a_1080p_work_area_at_150_percent() {
    let dpi = 1.5_f32;
    let px = |v: f32| (v * dpi).round() as i32;
    let (pad, gap, margin) = (px(OUTER_PAD_DIPS), px(CARD_GAP_DIPS), px(8.0));
    let desired = (px(CARD_W_DIPS), px(CARD_H_DIPS));
    let work_w = 1920;
    let (w, h) = fit_card_size(desired, 6, (work_w, 1080), pad, gap, margin, px(78.0));
    let total_w = pad * 2 + w * 6 + gap * 5;
    assert!(total_w <= work_w - 2 * margin, "{total_w}");
    assert!(w < desired.0 && h < desired.1, "{w}x{h}");
    // Aspect is preserved (within integer rounding).
    let aspect = |(a, b): (i32, i32)| a as f32 / b as f32;
    assert!((aspect((w, h)) - aspect(desired)).abs() < 0.02);
    // The close button (top-right, 22 DIP + 6 DIP inset) still fits on each card.
    assert!(w > px(CLOSE_BTN_DIPS) + px(6.0) * 2);

    // When they already fit, the preferred size is kept unchanged.
    assert_eq!(
        fit_card_size(desired, 2, (work_w, 1080), pad, gap, margin, px(78.0)),
        desired
    );

    let (_, short_h) = fit_card_size((300, 900), 1, (800, 600), 8, 8, 8, 78);
    assert_eq!(short_h + 2 * (8 + 8), 600);
}

#[test]
fn visible_card_count_caps_and_reports_overflow_on_narrow_and_large_sets() {
    assert_eq!(visible_card_count(0, 1920, 8, 8, 8, 96), (0, 0));
    assert_eq!(visible_card_count(6, 1920, 8, 8, 8, 96), (6, 0));
    assert_eq!(visible_card_count(7, 1920, 8, 8, 8, 96), (6, 1));
    assert_eq!(visible_card_count(20, 1920, 8, 8, 8, 96), (6, 14));
    // On a 300px wide work area, 6 cards would shrink below 96px each; reduce count and report overflow.
    let (vis, ov) = visible_card_count(6, 300, 8, 8, 8, 96);
    assert!((1..6).contains(&vis));
    assert_eq!(vis + ov, 6);
}

#[test]
fn peek_timing_matches_reference() {
    assert_eq!(super::super::layout::PREVIEW_GRACE_MS, 100);
    assert_eq!(super::super::layout::PREVIEW_DELAY_MS, 500);
    assert_eq!(super::super::layout::PREVIEW_FADE_MS, 140);
}

#[test]
fn live_preview_is_found_by_ordinal_in_dwmapi() {
    // Regression: looking the export up by name always failed, and cloaking other
    // processes' windows is refused by DWM, so peek never showed anything.
    assert!(super::live_preview_fn().is_some());
}

/// Regression: the first-hover preview grace must stay a small debounce, far
/// below the old 250 ms that made thumbnails feel late, but never zero so
/// fast pointer sweeps across the dock do not flicker a preview per icon.
#[test]
fn preview_grace_is_short_but_nonzero() {
    const OLD_GRACE_MS: u64 = 250;
    let grace = super::super::layout::PREVIEW_GRACE_MS;
    assert!(grace > 0, "grace must debounce fast sweeps");
    assert!(
        grace <= 120,
        "grace must stay in the responsive 80-120 ms range, got {grace}"
    );
    assert!(
        grace <= OLD_GRACE_MS / 2,
        "grace must be meaningfully below the old {OLD_GRACE_MS} ms, got {grace}"
    );
}

/// Peek waits for the pointer to rest on a thumbnail card, but not so long
/// that it feels unresponsive (the Windows taskbar waits a fraction of a second).
#[test]
fn peek_waits_briefly_on_a_card_before_showing() {
    assert!((200..=800).contains(&super::PEEK_HOVER_DELAY_MS));
}
