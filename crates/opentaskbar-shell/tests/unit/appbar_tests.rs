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
fn unobserved_state_never_verifies_even_when_zero_was_requested() {
    // Regression: `get_state()` collapsed probe failure to 0, so requesting
    // state 0 (the common restore target) "verified" against Explorer being
    // absent/hung and the journal was deleted without any restore.
    assert!(!state_verified(0, None));
    assert!(!state_verified(1, None));
    assert!(state_verified(0, Some(0)));
    assert!(state_verified(3, Some(0x83)));
    assert!(!state_verified(0, Some(2)));
    assert!(!state_verified(2, Some(0)));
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

#[test]
fn bottom_delta_rect_avoids_double_stacking_and_compensates_autohide_slop() {
    let requested_57 = RECT {
        left: 0,
        top: 1023,
        right: 1920,
        bottom: 1080,
    };
    // Explorer's hidden 48 px taskbar already claims [1032..1080]: reserve only the 9 px delta.
    let over_native = bottom_delta_rect(
        RECT {
            left: 0,
            top: 975,
            right: 1920,
            bottom: 1032,
        },
        requested_57,
    )
    .expect("9 px delta above 48 px native strip");
    assert_eq!(
        (
            over_native.left,
            over_native.top,
            over_native.right,
            over_native.bottom
        ),
        (0, 1023, 1920, 1032)
    );

    // Exact match with Explorer's 48 px strip: no extra AppBar needed.
    let requested_48 = RECT {
        left: 0,
        top: 1032,
        right: 1920,
        bottom: 1080,
    };
    assert!(
        bottom_delta_rect(
            RECT {
                left: 0,
                top: 984,
                right: 1920,
                bottom: 1032,
            },
            requested_48
        )
        .is_none()
    );

    // Auto-hidden taskbar with 2 px edge slop ([1078..1080]) and 36 px small dock:
    // reserve [1044..1078] (34 px) so combined work-area bottom lands at exact 1044.
    let requested_36 = RECT {
        left: 0,
        top: 1044,
        right: 1920,
        bottom: 1080,
    };
    let with_slop = bottom_delta_rect(
        RECT {
            left: 0,
            top: 1042,
            right: 1920,
            bottom: 1078,
        },
        requested_36,
    )
    .expect("slop-compensated bottom rect");
    assert_eq!((with_slop.top, with_slop.bottom), (1044, 1078));

    // Secondary monitor with no native secondary tray: full 57 px reserved.
    let sec_req = RECT {
        left: 1920,
        top: 1023,
        right: 3840,
        bottom: 1080,
    };
    let sec_full = bottom_delta_rect(sec_req, sec_req).expect("full secondary strip");
    assert_eq!(
        (sec_full.left, sec_full.top, sec_full.right, sec_full.bottom),
        (1920, 1023, 3840, 1080)
    );
}
