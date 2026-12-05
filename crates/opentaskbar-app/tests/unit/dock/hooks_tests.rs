use std::time::{Duration, Instant};

use super::{ATTENTION_FLASH_PHASE_MAX, redraw_ends_flash_phase};

const GAME: usize = 0x0020_0d06;
const OTHER: usize = 0x1234;

#[test]
fn redraw_right_after_a_flash_is_its_unlit_phase() {
    let flashed = Instant::now();
    let redraw = flashed + Duration::from_millis(500);
    assert!(redraw_ends_flash_phase(Some((GAME, flashed)), GAME, redraw));
}

#[test]
fn redraw_without_a_flash_is_a_title_change() {
    assert!(!redraw_ends_flash_phase(None, GAME, Instant::now()));
}

#[test]
fn redraw_of_another_window_does_not_dim_the_flashing_one() {
    let flashed = Instant::now();
    assert!(!redraw_ends_flash_phase(
        Some((GAME, flashed)),
        OTHER,
        flashed + Duration::from_millis(500)
    ));
}

#[test]
fn redraw_long_after_the_last_flash_keeps_the_highlight() {
    let flashed = Instant::now();
    let edge = flashed + ATTENTION_FLASH_PHASE_MAX;
    assert!(redraw_ends_flash_phase(Some((GAME, flashed)), GAME, edge));
    assert!(!redraw_ends_flash_phase(
        Some((GAME, flashed)),
        GAME,
        edge + Duration::from_millis(1)
    ));
}
