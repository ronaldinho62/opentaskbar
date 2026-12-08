use std::time::{Duration, Instant};

use super::{
    ATTENTION_FLASH_PHASE_MAX, record_attention_flash, redraw_ends_flash_phase,
    should_reassert_dock_topmost,
};

const GAME: usize = 0x0020_0d06;
const OTHER: usize = 0x1234;

#[test]
fn redraw_right_after_a_flash_is_its_unlit_phase() {
    let flashed = Instant::now();
    let mut flashes = Vec::new();
    record_attention_flash(&mut flashes, GAME, flashed);
    let redraw = flashed + Duration::from_millis(500);
    assert!(redraw_ends_flash_phase(&mut flashes, GAME, redraw));
}

#[test]
fn redraw_without_a_flash_is_a_title_change() {
    let mut flashes = Vec::new();
    assert!(!redraw_ends_flash_phase(&mut flashes, GAME, Instant::now()));
}

#[test]
fn redraw_of_another_window_does_not_dim_the_flashing_one() {
    let flashed = Instant::now();
    let mut flashes = Vec::new();
    record_attention_flash(&mut flashes, GAME, flashed);
    assert!(!redraw_ends_flash_phase(
        &mut flashes,
        OTHER,
        flashed + Duration::from_millis(500)
    ));
    // The original flash is still recorded for its own redraw.
    assert!(redraw_ends_flash_phase(
        &mut flashes,
        GAME,
        flashed + Duration::from_millis(500)
    ));
}

#[test]
fn two_apps_flashing_at_once_are_tracked_independently() {
    let first = Instant::now();
    let second = first + Duration::from_millis(100);
    let mut flashes = Vec::new();
    record_attention_flash(&mut flashes, GAME, first);
    record_attention_flash(&mut flashes, OTHER, second);
    assert!(redraw_ends_flash_phase(
        &mut flashes,
        GAME,
        first + Duration::from_millis(500)
    ));
    assert!(redraw_ends_flash_phase(
        &mut flashes,
        OTHER,
        second + Duration::from_millis(500)
    ));
}

#[test]
fn redraw_long_after_the_last_flash_keeps_the_highlight() {
    let flashed = Instant::now();
    let mut flashes = Vec::new();
    record_attention_flash(&mut flashes, GAME, flashed);
    let edge = flashed + ATTENTION_FLASH_PHASE_MAX;
    assert!(redraw_ends_flash_phase(&mut flashes, GAME, edge));
    record_attention_flash(&mut flashes, GAME, flashed);
    assert!(!redraw_ends_flash_phase(
        &mut flashes,
        GAME,
        edge + Duration::from_millis(1)
    ));
}

#[test]
fn foreground_activation_reasserts_topmost_without_breaking_visibility_policies() {
    assert!(should_reassert_dock_topmost(false, false, true));
    assert!(should_reassert_dock_topmost(false, true, true));
    assert!(!should_reassert_dock_topmost(true, false, true));
    assert!(!should_reassert_dock_topmost(false, false, false));
}
