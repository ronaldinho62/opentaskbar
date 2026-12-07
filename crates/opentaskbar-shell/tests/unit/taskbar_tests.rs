use super::*;

#[test]
fn native_taskbar_height_is_normalized_to_logical_dips() {
    assert_eq!(taskbar_height_dips(72, 144), Some(48.0));
    assert_eq!(taskbar_height_dips(48, 96), Some(48.0));
    assert_eq!(taskbar_height_dips(0, 96), None);
    assert_eq!(taskbar_height_dips(48, 0), None);
    // Auto-hidden taskbar edge strip (2 px) and implausibly large measurements are rejected.
    assert_eq!(taskbar_height_dips(2, 96), None);
    assert_eq!(taskbar_height_dips(2, 144), None);
    assert_eq!(taskbar_height_dips(300, 96), None);
}

#[test]
fn replacement_does_not_start_if_recovery_journal_write_fails() {
    let started = std::cell::Cell::new(false);
    let result =
        run_after_recovery_journal(false, || Err("journal unavailable"), || started.set(true));
    assert!(result.is_err());
    assert!(!started.get());
}

#[test]
fn valid_recovery_journal_is_preserved_before_replacement() {
    let started = std::cell::Cell::new(false);
    let result = run_after_recovery_journal(
        true,
        || Err("unexpected journal overwrite"),
        || started.set(true),
    );
    assert!(result.is_ok());
    assert!(started.get());
}

#[test]
fn search_shortcut_waits_for_modifiers_and_skips_chord_when_still_held() {
    let polls = std::cell::Cell::new(0);
    let verified = try_search_chord(
        || {
            poll_search_condition(Duration::from_millis(250), || {
                polls.set(polls.get() + 1);
                polls.get() == 2
            })
        },
        || true,
        || true,
    );
    assert!(verified);
    assert_eq!(polls.get(), 2);
    assert!(!try_search_chord(
        || poll_search_condition(Duration::ZERO, || false),
        || unreachable!("do not inject while modifiers are held"),
        || unreachable!("nothing was injected"),
    ));
}

#[test]
fn search_shortcut_requires_visible_window_to_skip_fallback() {
    assert!(!try_search_chord(
        || true,
        || false,
        || unreachable!("injection failed"),
    ));
    assert!(!try_search_chord(|| true, || true, || false));
    assert!(try_search_chord(|| true, || true, || true));
}

#[test]
fn empty_chord_is_rejected_without_injecting_keys() {
    assert!(!send_chord(&[]));
}

#[test]
fn win_key_is_marked_extended() {
    assert!(is_extended_key(VK_LWIN));
    assert!(is_extended_key(VK_RWIN));
    assert!(!is_extended_key(u16::from(b'S')));
    assert!(!is_extended_key(VK_TAB));
}

#[test]
fn key_input_sets_scan_codes_and_extended_and_keyup_flags() {
    let down = key_input(VK_LWIN, false, true);
    let up = key_input(VK_LWIN, true, true);
    let plain = key_input(u16::from(b'S'), false, false);
    // SAFETY: these INPUT unions were just built by `key_input` with the
    // keyboard variant active, so reading `ki` is well defined.
    unsafe {
        assert_eq!(down.Anonymous.ki.dwFlags, KEYEVENTF_EXTENDEDKEY);
        assert_eq!(
            up.Anonymous.ki.dwFlags,
            KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
        );
        assert_eq!(down.Anonymous.ki.wVk, VK_LWIN);
        assert_ne!(down.Anonymous.ki.wScan, 0);
        assert_eq!(up.Anonymous.ki.wScan, down.Anonymous.ki.wScan);
        assert_ne!(plain.Anonymous.ki.wScan, 0);
        assert_eq!(plain.Anonymous.ki.dwFlags, 0);
    }
}

#[test]
fn restore_broadcast_is_tagged_and_own_broadcast_is_not() {
    assert_eq!(broadcast_wparam("restore"), 2);
    assert_eq!(broadcast_wparam("RESTORE"), 2);
    assert_eq!(broadcast_wparam("self"), 1);
    assert_eq!(broadcast_wparam(""), 1);
    assert_eq!(SELF_BROADCAST_WPARAM, 1);
    assert_eq!(RESTORE_BROADCAST_WPARAM, 2);
}

#[test]
fn hide_observation_distinguishes_missing_hidden_and_visible_trays() {
    use session::HideObservation;
    assert_eq!(
        classify_hide_observation(false, false, false),
        HideObservation::MissingTaskbar
    );
    assert_eq!(
        classify_hide_observation(true, false, false),
        HideObservation::AlreadyHidden
    );
    assert_eq!(
        classify_hide_observation(true, true, true),
        HideObservation::HidVisible
    );
    assert_eq!(
        classify_hide_observation(true, true, false),
        HideObservation::StillVisible
    );
}

#[test]
fn appbar_height_update_heals_stale_reservations() {
    let src = include_str!("../../src/taskbar.rs");
    let start = src
        .find("pub fn update_appbar_height(")
        .expect("update_appbar_height function");
    let end = src
        .find("pub fn new_desktop()")
        .expect("next function boundary");
    let body = &src[start..end];
    assert!(
        body.contains("clear_appbar_registration()"),
        "auto-hide must zero a stale bottom reservation"
    );
    assert!(
        body.contains("commit_bottom_appbar("),
        "the rectangle must be reasserted even when Explorer's state already matches"
    );
    assert!(
        !body.contains("if get_taskbar_state() !="),
        "state match must not skip reservation healing"
    );

    let commit_start = src
        .find("fn commit_bottom_appbar(")
        .expect("commit_bottom_appbar helper");
    let commit_end = src
        .find("pub fn register_bottom_appbar(")
        .expect("public registration wrapper");
    let commit = &src[commit_start..commit_end];
    assert!(
        !commit
            .contains("REGISTERED_APPBAR.load(Ordering::SeqCst) == dock_hwnd {\n        return;"),
        "an already-registered HWND must still get a fresh SETPOS"
    );
}

#[test]
fn end_replacement_order_tears_down_session_before_restore() {
    let src = include_str!("../../src/taskbar.rs");
    let finish_start = src
        .find("fn finish_replacement(wait_for_workers: bool)")
        .expect("shared replacement finalizer");
    let finish_end = src[finish_start..]
        .find("pub fn end_replacement()")
        .map_or(src.len(), |offset| finish_start + offset);
    let body = &src[finish_start..finish_end];
    let teardown = body
        .find("session::end_replacement_session()")
        .expect("blocking session teardown call");
    let abort = body
        .find("session::abort_replacement_session()")
        .expect("non-blocking session abort call");
    let guard = body
        .find("END_REPLACEMENT_DONE.swap(true")
        .expect("idempotent guard");
    let restore = body
        .find("restore_from_journal()")
        .expect("restore_from_journal call");
    let clean = body
        .find("watchdog::notify_clean_exit()")
        .expect("notify_clean_exit call");
    assert!(teardown < guard);
    assert!(abort < guard);
    assert!(guard < restore);
    assert!(restore < clean);
    assert!(src.contains("pub fn end_replacement() {\n    finish_replacement(true);"));
    assert!(src.contains("pub(crate) fn abort_replacement() {\n    finish_replacement(false);"));
}

#[test]
fn a_session_baseline_beats_the_dock_own_auto_hide() {
    // The dock's ABS_AUTOHIDE (1) seen on a visible tray must not replace the
    // normal taskbar (0) this session recorded when it started.
    assert_eq!(restore_target(Some(0), 1), 0);
    assert_eq!(restore_target(Some(3), 0), 3);
    assert_eq!(restore_target(None, 1), 1);
}

#[test]
fn bottom_reservation_is_lost_only_when_the_work_area_reaches_the_screen_edge() {
    // 2160 px screen, 72 px strip committed: 2088 means the strip is still reserved.
    assert!(!bottom_reservation_lost(72, 2088, 2160));
    // Another AppBar stacked above ours still counts as reserved.
    assert!(!bottom_reservation_lost(72, 2040, 2160));
    // The work area reaches the screen bottom again: Windows dropped the strip.
    assert!(bottom_reservation_lost(72, 2160, 2160));
    // Nothing committed (auto-hide or dock elsewhere) never asks for a heal.
    assert!(!bottom_reservation_lost(0, 2160, 2160));
    assert!(!bottom_reservation_lost(72, 2160, 0));
}

#[test]
fn reservation_heal_backs_off_while_explorer_keeps_refusing() {
    assert_eq!(reservation_heal_backoff(0), Duration::from_secs(3));
    assert_eq!(reservation_heal_backoff(1), Duration::from_secs(6));
    assert_eq!(reservation_heal_backoff(3), Duration::from_secs(24));
    assert_eq!(reservation_heal_backoff(7), Duration::from_secs(300));
    assert_eq!(reservation_heal_backoff(u32::MAX), Duration::from_secs(300));
}
