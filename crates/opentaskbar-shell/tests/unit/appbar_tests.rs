use super::*;

#[test]
fn notification_gate_nests_balanced() {
    assert!(!notifications_suspended());
    {
        let _outer = NotificationScope::suspend();
        let _inner = NotificationScope::suspend();
        assert!(notifications_suspended());
    }
    assert!(!notifications_suspended());
}

#[test]
fn side_edges_are_real_abe_values_not_position_flags() {
    assert_eq!(abe_edge(ABE_LEFT), 0);
    assert_eq!(abe_edge(ABE_TOP), 1);
    assert_eq!(abe_edge(ABE_RIGHT), 2);
    assert_eq!(abe_edge(ABE_BOTTOM), 3);
    assert_eq!(abe_edge(0x40), ABE_LEFT);
    assert_eq!(abe_edge(0x42), ABE_RIGHT);
}

#[test]
fn pin_rect_preserves_shell_thickness_and_moves_only_the_edge() {
    let query = RECT {
        left: 60,
        top: 100,
        right: 132,
        bottom: 150,
    };
    let requested = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let left = pin_rect_to_edge(query, 0x40, requested);
    assert_eq!((left.left, left.right), (0, 72));
    let right = pin_rect_to_edge(query, 0x42, requested);
    assert_eq!((right.left, right.right), (1848, 1920));

    let requested_bottom = RECT {
        bottom: 1040,
        ..requested
    };
    let bottom = pin_rect_to_edge(
        RECT {
            top: 1050,
            bottom: 1100,
            ..query
        },
        ABE_BOTTOM,
        requested_bottom,
    );
    assert_eq!((bottom.top, bottom.bottom), (990, 1040));
    // A shell-trimmed rect is never expanded past the requested edge.
    let trimmed = pin_rect_to_edge(
        RECT {
            top: 850,
            bottom: 900,
            ..query
        },
        ABE_BOTTOM,
        requested_bottom,
    );
    assert_eq!((trimmed.top, trimmed.bottom), (850, 900));
}

#[test]
fn state_verification_compares_supported_bits_and_probe_is_250ms() {
    assert!(state_matches(0, 0));
    assert!(state_matches(3, 0x83));
    assert!(!state_matches(0, 2));
    assert_eq!(EXPLORER_PROBE_TIMEOUT_MS, 250);
}

#[test]
fn shell_tray_spy_hwnd_registers_and_clears() {
    set_shell_tray_spy_hwnd(0x1234);
    assert_eq!(SHELL_TRAY_SPY_HWND.load(Ordering::Acquire), 0x1234);
    set_shell_tray_spy_hwnd(0);
    assert_eq!(SHELL_TRAY_SPY_HWND.load(Ordering::Acquire), 0);
}

#[test]
fn spy_yield_guard_refcounts_nested_calls_without_hwnd() {
    set_shell_tray_spy_hwnd(0);
    assert!(!is_spy_yielded());
    {
        let _outer = SpyYieldGuard::enter();
        assert!(is_spy_yielded());
        {
            let _inner = SpyYieldGuard::enter();
            assert!(is_spy_yielded());
        }
        // Inner guard dropped while outer still holds the yield active.
        assert!(is_spy_yielded());
    }
    assert!(!is_spy_yielded());
}
