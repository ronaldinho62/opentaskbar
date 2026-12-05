use super::*;

#[test]
fn hover_intent_fires_after_350ms() {
    let mut c = WidgetHoverCoordinator::new();
    let t0 = Instant::now();
    assert!(!c.on_enter("stats", t0));
    assert_eq!(c.tick(t0 + Duration::from_millis(349)), HoverChange::None);
    assert_eq!(c.tick(t0 + Duration::from_millis(350)), HoverChange::Expand);
    assert_eq!(c.expanded_id(), Some("stats"));
}

#[test]
fn leave_before_intent_cancels() {
    let mut c = WidgetHoverCoordinator::new();
    let t0 = Instant::now();
    c.on_enter("media", t0);
    assert_eq!(
        c.on_leave("media", t0 + Duration::from_millis(100)),
        HoverChange::None
    );
    assert_eq!(c.tick(t0 + Duration::from_millis(500)), HoverChange::None);
    assert_eq!(c.expanded_id(), None);
}

#[test]
fn slider_capture_blocks_collapse() {
    let mut c = WidgetHoverCoordinator::new();
    let t0 = Instant::now();
    c.on_enter("media", t0);
    c.tick(t0 + Duration::from_millis(400));
    c.begin_slider_capture("media", 2);
    assert!(c.is_captured());
    assert_eq!(
        c.on_leave("media", t0 + Duration::from_millis(500)),
        HoverChange::None
    );
    assert_eq!(c.expanded_id(), Some("media"));
    assert_eq!(
        c.end_slider_capture(t0 + Duration::from_millis(600)),
        HoverChange::Collapse
    );
}

#[test]
fn cursor_verification_collapses_on_exit() {
    let mut c = WidgetHoverCoordinator::new();
    let t0 = Instant::now();
    c.on_enter("audio", t0);
    c.tick(t0 + Duration::from_millis(400));
    let rect = RECT {
        left: 10,
        top: 10,
        right: 100,
        bottom: 50,
    };
    assert!(c.verify_cursor(rect, POINT { x: 50, y: 30 }));
    assert!(!c.verify_cursor(rect, POINT { x: 200, y: 30 }));
    assert_eq!(c.expanded_id(), None);
}

#[test]
fn suppression_blocks_hover_for_300ms() {
    let mut c = WidgetHoverCoordinator::new();
    let t0 = Instant::now();
    c.suppress("clock", t0);
    assert!(c.is_suppressed("clock", t0 + Duration::from_millis(299)));
    c.on_enter("clock", t0 + Duration::from_millis(100));
    assert_eq!(c.tick(t0 + Duration::from_millis(500)), HoverChange::None);
    assert!(!c.is_suppressed("clock", t0 + Duration::from_millis(301)));
    c.on_enter("clock", t0 + Duration::from_millis(400));
    assert_eq!(c.tick(t0 + Duration::from_millis(800)), HoverChange::Expand);
}

#[test]
fn repeated_enter_does_not_restart_intent_timer() {
    let mut c = WidgetHoverCoordinator::new();
    let t0 = Instant::now();
    assert!(!c.on_enter("stats", t0));
    // High-polling-rate mouse moves over the same chip must not re-arm the timer.
    for ms in [10, 50, 120, 250, 340] {
        assert!(!c.on_enter("stats", t0 + Duration::from_millis(ms)));
    }
    assert_eq!(c.tick(t0 + Duration::from_millis(349)), HoverChange::None);
    assert_eq!(c.tick(t0 + Duration::from_millis(350)), HoverChange::Expand);
    assert_eq!(c.expanded_id(), Some("stats"));
}

#[test]
fn reenter_after_leave_restarts_intent_timer() {
    let mut c = WidgetHoverCoordinator::new();
    let t0 = Instant::now();
    c.on_enter("media", t0);
    c.on_enter("media", t0 + Duration::from_millis(200));
    assert_eq!(
        c.on_leave("media", t0 + Duration::from_millis(250)),
        HoverChange::None
    );
    // New entry after a leave is a fresh 350 ms intent window.
    assert!(!c.on_enter("media", t0 + Duration::from_millis(300)));
    assert_eq!(c.tick(t0 + Duration::from_millis(500)), HoverChange::None);
    assert_eq!(c.tick(t0 + Duration::from_millis(650)), HoverChange::Expand);
}
