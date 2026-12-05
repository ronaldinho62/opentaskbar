use super::super::wndproc::{nchit_for_dock, screen_point_from_dock};
use super::app_slot_from_point;
use windows_sys::Win32::UI::WindowsAndMessaging::{HTCLIENT, HTTRANSPARENT};

#[test]
fn click_slot_comes_from_the_point_not_the_hover_snapshot() {
    // A stale `hovered_idx` must never win: both the hit gate and the x hit
    // test are evaluated at the click coordinates.
    assert_eq!(app_slot_from_point(true, Some(3)), Some(3));
    assert_eq!(app_slot_from_point(true, None), None);
    assert_eq!(app_slot_from_point(false, Some(3)), None);
    assert_eq!(app_slot_from_point(false, None), None);
}

#[test]
fn screen_point_uses_the_dock_origin_and_monitor_dpi() {
    let point = screen_point_from_dock(-1920, 100, 1.0, 240.0, 28.0);
    assert_eq!((point.x, point.y), (-1680, 128));
    // 150% DIPs round to physical pixels and may be negative for a monitor
    // left of the primary one.
    let point = screen_point_from_dock(-2560, 0, 1.5, 100.0, 30.0);
    assert_eq!((point.x, point.y), (-2410, 45));
    // Invalid DPI must not invert or collapse the mapping.
    let point = screen_point_from_dock(0, 0, 0.0, 10.0, 10.0);
    assert_eq!((point.x, point.y), (5, 5));
}

#[test]
fn right_capture_claims_hit_testing_to_avoid_taskbar_passthrough() {
    assert_eq!(nchit_for_dock(true, false), HTCLIENT);
    assert_eq!(nchit_for_dock(false, false), HTTRANSPARENT as u32);
    // While the right press is captured, even an off-pill point stays client.
    assert_eq!(nchit_for_dock(false, true), HTCLIENT);
    assert_eq!(nchit_for_dock(true, true), HTCLIENT);
}

#[test]
fn start_flyout_uses_the_clicked_button_anchor() {
    let input = include_str!("../input.rs");
    let up = input
        .split("pub(crate) fn handle_lbutton_up")
        .nth(1)
        .expect("lbutton up handler")
        .split("pub(crate) fn handle_mbutton_down")
        .next()
        .unwrap_or_default();
    // Press captures the resting button screen rect (the painted cell) with the
    // owning dock, and the open path republishes the same resting rect so the
    // flyout cannot drift to a magnified cell or the whole-window rect.
    assert!(input.contains("shell_button_screen_anchor(ShellButton::Start)"));
    assert!(!input.contains("live_shell_button_screen_anchor"));
    assert!(input.contains("note_press_with_owner(now, self.hwnd, anchor)"));
    assert!(input.contains("publish_shell_button_anchor(self.hwnd, FlyoutKind::Start, clicked)"));
    assert!(up.contains("ShellButton::Start => self.toggle_start_menu()"));

    let wndproc = include_str!("../wndproc.rs");
    // Shell-button right-clicks resolve a button-cell anchor, and the shared
    // right-click wrapper supplies the click point via with_explicit_menu_origin.
    assert!(wndproc.contains("if let Some(shell) = self.hit_shell_button(mx, my)"));
    assert!(wndproc.contains("with_explicit_menu_origin(point, anchor, move || {"));
}

#[test]
fn click_handlers_hit_test_the_click_point_in_both_down_and_up() {
    let src = include_str!("../input.rs");
    let down = src
        .split("pub(crate) fn handle_lbutton_down")
        .nth(1)
        .expect("lbutton down handler")
        .split("pub(crate) fn toggle_start_menu")
        .next()
        .unwrap_or_default();
    let up = src
        .split("pub(crate) fn handle_lbutton_up")
        .nth(1)
        .expect("lbutton up handler")
        .split("pub(crate) fn handle_mbutton_down")
        .next()
        .unwrap_or_default();
    assert!(
        down.contains("self.app_slot_at(mx, my)"),
        "left press must derive its app slot from the click coordinates"
    );
    assert!(
        up.contains("self.app_slot_at(mx, my)"),
        "left release must re-hit-test app slots from the click coordinates"
    );
    assert!(
        !down.contains("if let Some(idx) = self.hovered_idx"),
        "left press must not rely on the WM_MOUSEMOVE hover snapshot"
    );
}
