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
fn preview_card_items_match_detects_opened_and_closed_windows() {
    let item = |hwnd: usize, pid: u32| PreviewItem {
        hwnd,
        pid,
        title: String::new(),
    };
    let items = [item(10, 100), item(20, 200), item(30, 300)];
    // Same leading sequence (overflow beyond the shown cards is ignored).
    assert!(preview_card_items_match(&[(10, 100), (20, 200)], &items));
    assert!(preview_card_items_match(&[], &items));
    // A window closed behind the icon, a recycled HWND (same handle, new
    // PID), and more shown cards than current items all count as stale.
    assert!(!preview_card_items_match(&[(10, 100), (99, 900)], &items));
    assert!(!preview_card_items_match(&[(10, 999)], &items));
    assert!(!preview_card_items_match(
        &[(10, 100), (20, 200), (30, 300), (40, 400)],
        &items
    ));
}

#[test]
fn side_preview_sits_beside_the_icon_on_the_main_axis() {
    // Left dock: popup starts at the pill's right edge, vertically centered
    // on the icon (400x200 on a 1920x1080 work area).
    assert_eq!(
        side_preview_origin(400, 200, 500, 80, (1920, 1080), 8, true),
        (80, 400)
    );
    // Right dock: popup ends at the pill's left edge instead.
    assert_eq!(
        side_preview_origin(400, 200, 500, 1840, (1920, 1080), 8, false),
        (1440, 400)
    );
    // Clamped inside the work area at both ends of the main axis.
    assert_eq!(
        side_preview_origin(400, 200, 0, 80, (1920, 1080), 8, true),
        (80, 8)
    );
    assert_eq!(
        side_preview_origin(400, 200, 5000, 5000, (1920, 1080), 8, true),
        (1512, 872)
    );
    assert_eq!(
        side_preview_origin(400, 200, 5000, -50, (1920, 1080), 8, false),
        (8, 872)
    );
}

#[test]
fn preview_anchor_follows_the_dock_axis() {
    let flyouts = include_str!("../flyouts.rs");
    let show = flyouts
        .split("fn preview_anchor_for_slot")
        .nth(1)
        .expect("preview anchor")
        .split("pub(crate) fn update_preview_anchor")
        .next()
        .unwrap_or_default();
    assert!(
        show.contains("layout::is_vertical(edge)"),
        "vertical docks need the side anchor"
    );
    assert!(
        show.contains("preview::PreviewAnchor::BesideIcon {"),
        "vertical preview must anchor beside the icon"
    );
    assert!(
        show.contains("center_y_px: win_y + center_px"),
        "the live center is the Y coordinate on a vertical dock"
    );
    assert!(
        show.contains("preview::PreviewAnchor::AboveCenter {"),
        "horizontal preview keeps the above-icon anchor"
    );
}

fn three_items() -> Vec<PreviewItem> {
    (1..=3)
        .map(|hwnd| PreviewItem {
            hwnd,
            pid: 1,
            title: String::new(),
        })
        .collect()
}

#[test]
fn reflow_keeps_the_anchor_the_preview_was_opened_with() {
    let items = three_items();
    for anchor in [
        // Left and right docks open beside the icon.
        PreviewAnchor::BesideIcon {
            center_y_px: 500,
            near_x_px: 80,
            to_right: true,
        },
        PreviewAnchor::BesideIcon {
            center_y_px: 500,
            near_x_px: 1840,
            to_right: false,
        },
        // Top and bottom docks open centered above the anchor point.
        PreviewAnchor::AboveCenter {
            center_x_px: 960,
            bottom_y_px: 980,
        },
    ] {
        let (remaining, reflowed) =
            reflow_plan(items.iter(), 1, Some(anchor)).expect("two cards remain");
        assert_eq!(reflowed, anchor);
        assert_eq!(remaining.iter().map(|i| i.hwnd).collect::<Vec<_>>(), [1, 3]);
    }
    let anchor = PreviewAnchor::AboveCenter {
        center_x_px: 960,
        bottom_y_px: 980,
    };
    assert!(reflow_plan(items[..1].iter(), 0, Some(anchor)).is_none());
}

#[test]
fn narrower_reflowed_preview_stays_against_its_anchor() {
    // Secondary monitor to the right of the primary; popup shrinks 600 -> 400.
    let (origin, work) = ((1920, 0), (1920, 1080));
    let at = |anchor, width| anchored_origin(anchor, (width, 200), origin, work, 8);

    let left_dock = PreviewAnchor::BesideIcon {
        center_y_px: 500,
        near_x_px: 2000,
        to_right: true,
    };
    assert_eq!(at(left_dock, 600), (2000, 400));
    assert_eq!(at(left_dock, 400), (2000, 400));

    let right_dock = PreviewAnchor::BesideIcon {
        center_y_px: 500,
        near_x_px: 3760,
        to_right: false,
    };
    assert_eq!(at(right_dock, 600), (3160, 400));
    assert_eq!(
        at(right_dock, 400),
        (3360, 400),
        "right edge stays at the pill"
    );

    let bottom_dock = PreviewAnchor::AboveCenter {
        center_x_px: 2880,
        bottom_y_px: 980,
    };
    assert_eq!(at(bottom_dock, 600), (2580, 780));
    assert_eq!(at(bottom_dock, 400), (2680, 780));
}

#[test]
fn closing_a_card_reflows_through_the_stored_anchor() {
    let src = include_str!("../preview.rs");
    let close = src
        .split("fn close_card_and_reflow(")
        .nth(1)
        .expect("close_card_and_reflow")
        .split("fn handle_lbutton_up(")
        .next()
        .unwrap_or_default();
    assert!(close.contains("reflow_plan("));
    assert!(close.contains("self.show_anchored(&key, &remaining, anchor, self.is_dark)"));
    assert!(src.contains("self.anchor = Some(anchor);"));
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

#[test]
fn preview_hover_never_activates_window_while_click_still_activates() {
    let src = include_str!("../preview.rs");

    let deactivate_fn = src
        .split("pub fn deactivate_live_preview()")
        .nth(1)
        .expect("deactivate_live_preview")
        .split("pub fn aero_peek_enabled()")
        .next()
        .unwrap_or_default();
    assert!(
        !deactivate_fn.contains("tracker::activate_window"),
        "deactivating live preview must never steal foreground focus"
    );

    let mouse_move_fn = src
        .split("fn handle_mouse_move(")
        .nth(1)
        .expect("handle_mouse_move")
        .split("fn handle_mouse_leave(")
        .next()
        .unwrap_or_default();
    assert!(
        !mouse_move_fn.contains("tracker::activate_window"),
        "hovering a preview card must never call tracker::activate_window or SW_RESTORE"
    );
    assert!(
        mouse_move_fn.contains("PEEK_HOVER_DELAY_MS"),
        "the first peek must wait until the pointer rests on a card"
    );

    let click_fn = src
        .split("fn handle_lbutton_up(")
        .nth(1)
        .expect("handle_lbutton_up")
        .split("fn handle_mbutton_up(")
        .next()
        .unwrap_or_default();
    assert!(
        click_fn.contains("self.hide()"),
        "click must hide the popup, which ends the peek"
    );
    assert!(
        click_fn.contains("GenieWindowAction::Activate")
            && click_fn.contains("tracker::activate_window(target.hwnd)"),
        "explicit card click must still activate/restore the clicked window"
    );
}

#[test]
fn pointer_aim_follows_the_ray_toward_the_popup() {
    let p = |x, y| POINT { x, y };
    // Popup to the upper right of the hovered icon (screen px).
    let popup = RECT {
        left: 360,
        top: 50,
        right: 700,
        bottom: 290,
    };
    // Diagonal move up and to the right, still over the dock: heading in.
    assert!(pointer_aims_at_rect(p(180, 340), p(230, 320), popup, 0));
    // Flat sideways move along the dock row: not heading in.
    assert!(!pointer_aims_at_rect(p(180, 340), p(260, 340), popup, 0));
    // Moving away (down/left) never counts, even though the line crosses it.
    assert!(!pointer_aims_at_rect(p(230, 320), p(180, 340), popup, 0));
    // Jitter below the minimum distance is ignored.
    assert!(!pointer_aims_at_rect(p(180, 340), p(181, 339), popup, 0));
    // Slack widens the target for a near miss.
    assert!(!pointer_aims_at_rect(p(300, 340), p(300, 330), popup, 0));
    assert!(pointer_aims_at_rect(p(300, 340), p(300, 330), popup, 64));
}

#[test]
fn peek_waits_briefly_on_a_card_before_showing() {
    assert!((200..=800).contains(&super::PEEK_HOVER_DELAY_MS));
}
