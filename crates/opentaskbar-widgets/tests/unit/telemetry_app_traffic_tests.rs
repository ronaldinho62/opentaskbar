use std::time::{Duration, Instant};

use super::*;

fn named(pid: u32) -> AppIdentity {
    let name = match pid {
        1 | 2 => "Browser",
        3 => "browser",
        4 => "Torrent",
        _ => "Other",
    };
    AppIdentity {
        name: name.to_owned(),
        exe_path: Some(format!(r"C:\Apps\{name}.exe")),
    }
}

fn at(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

fn row(name: &str, received: f64, sent: f64) -> AppTrafficRow {
    AppTrafficRow {
        name: name.to_owned(),
        exe_path: Some(format!(r"C:\Apps\{name}.exe")),
        received,
        sent,
    }
}

#[test]
fn the_first_sample_is_only_a_baseline() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 1_000_000, 5_000)], named);
    assert_eq!(tracker.rows(TrafficWindow::Now, 5), []);
    assert_eq!(tracker.rows(TrafficWindow::LastHour, 5), []);
    assert_eq!(tracker.active_count(), 0);
}

#[test]
fn rates_are_the_counter_growth_per_second() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 1_000, 100)], named);
    tracker.update(at(start, 2), &[(4, 5_000, 300)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::Now, 5),
        [row("Torrent", 2_000.0, 100.0)]
    );
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 4_000.0, 200.0)]
    );
    assert_eq!(tracker.active_count(), 1);
}

#[test]
fn processes_of_one_executable_count_as_one_application() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(1, 0, 0), (2, 0, 0)], named);
    // Pid 3 starts after the baseline: all of its traffic is new.
    tracker.update(at(start, 1), &[(1, 100, 0), (2, 50, 10), (3, 25, 0)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::Now, 5),
        [row("Browser", 175.0, 10.0)]
    );
}

#[test]
fn a_counter_that_went_down_counts_in_full() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 10_000, 0)], named);
    tracker.update(at(start, 1), &[(4, 300, 0)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::Now, 5),
        [row("Torrent", 300.0, 0.0)]
    );
}

#[test]
fn an_idle_application_drops_out_of_now_but_stays_in_the_hour() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 0, 0)], named);
    tracker.update(at(start, 1), &[(4, 600, 0)], named);
    tracker.update(at(start, 2), &[(4, 600, 0)], named);
    assert_eq!(tracker.rows(TrafficWindow::Now, 5), []);
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 600.0, 0.0)]
    );
    // After the process exits its traffic stays until it leaves the hour.
    tracker.update(at(start, 30 * 60), &[], named);
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 600.0, 0.0)]
    );
    tracker.update(at(start, 61 * 60), &[], named);
    assert_eq!(tracker.rows(TrafficWindow::LastHour, 5), []);
}

#[test]
fn the_hour_keeps_only_the_latest_sixty_minutes() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 0, 0)], named);
    tracker.update(at(start, 10), &[(4, 100, 0)], named);
    tracker.update(at(start, 59 * 60), &[(4, 300, 0)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 300.0, 0.0)]
    );
    tracker.update(at(start, 60 * 60), &[(4, 300, 0)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 200.0, 0.0)]
    );
}

#[test]
fn rows_are_busiest_first_and_limited() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(1, 0, 0), (4, 0, 0), (9, 0, 0)], named);
    tracker.update(at(start, 1), &[(1, 10, 0), (4, 500, 0), (9, 10, 0)], named);
    let rows = tracker.rows(TrafficWindow::Now, 2);
    assert_eq!(
        rows,
        [row("Torrent", 500.0, 0.0), row("Browser", 10.0, 0.0)]
    );
}

#[test]
fn process_names_drop_folders_and_the_exe_extension() {
    assert_eq!(
        process_name_from_path(r"C:\Program Files\App\Brave.exe"),
        "Brave"
    );
    assert_eq!(process_name_from_path("C:/tools/CURL.EXE"), "CURL");
    assert_eq!(process_name_from_path("svchost"), "svchost");
}
