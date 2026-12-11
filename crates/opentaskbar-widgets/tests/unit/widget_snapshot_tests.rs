use super::*;

#[test]
fn snapshot_expires_after_one_second() {
    let now = Instant::now();
    let snap = WidgetPollSnapshot::with_samples(Vec::new(), "TR".to_owned(), now);
    assert!(snap.is_fresh(now));
    assert!(snap.is_fresh(now + Duration::from_millis(999)));
    assert!(!snap.is_fresh(now + Duration::from_secs(1)));
}

#[test]
fn empty_snapshot_is_never_fresh() {
    assert!(!WidgetPollSnapshot::default().is_fresh(Instant::now()));
}

#[test]
fn gated_refresh_skips_unneeded_inputs_and_releases_readings() {
    let now = Instant::now();
    let mut snap = WidgetPollSnapshot::with_samples(Vec::new(), "EN".to_owned(), now);
    snap.refresh_for(false, false);
    assert_eq!(snap.drives.len(), 0);
    assert_eq!(snap.fixed_drives().len(), 0);
    assert_eq!(snap.keyboard_code, "");
    assert!(
        snap.is_fresh(Instant::now()),
        "still stamped so tick stays gated"
    );
}

#[test]
fn refresh_stamps_the_snapshot() {
    let mut snap = WidgetPollSnapshot::default();
    snap.refresh();
    assert!(snap.is_fresh(Instant::now()));
    assert!(snap.sampled_at().is_some());
}
