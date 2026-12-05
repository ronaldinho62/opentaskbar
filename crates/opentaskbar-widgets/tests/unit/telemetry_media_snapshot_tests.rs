// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::redundant_closure_for_method_calls)]
use super::*;

#[test]
fn artwork_revision_bumps_only_on_real_change() {
    let mut snap = MediaSessionSnapshot::default();
    let art = Arc::new((2u32, 2u32, vec![0u8; 16]));
    snap.apply_artwork(Some(art.clone()), ArtworkState::default());
    assert_eq!(snap.artwork_revision, 1);
    snap.apply_artwork(Some(art), ArtworkState::default());
    assert_eq!(snap.artwork_revision, 1);
    snap.apply_artwork(None, ArtworkState::default());
    assert_eq!(snap.artwork_revision, 2);
    assert!(snap.cover_pixels.is_none());
    snap.apply_artwork(None, ArtworkState::default());
    assert_eq!(snap.artwork_revision, 2);
}

#[test]
fn clearing_media_invalidates_in_flight_publication() {
    let cache = Mutex::new(MediaSessionSnapshot {
        in_flight: true,
        cover_pixels: Some(Arc::new((1, 1, vec![0; 4]))),
        ..Default::default()
    });
    clear_media_session(&cache);
    let snapshot = cache.into_inner().unwrap();
    assert!(snapshot.in_flight);
    assert_ne!(snapshot.refresh_generation, 0);
    assert_eq!(snapshot.artwork_revision, 1);
    assert!(snapshot.cover_pixels.is_none());
}

#[test]
fn in_flight_guard_resets_on_drop_even_after_poison() {
    let cache = Arc::new(Mutex::new(MediaSessionSnapshot {
        in_flight: true,
        ..Default::default()
    }));
    let c2 = cache.clone();
    let _ = std::thread::spawn(move || {
        let _guard = MediaInFlightGuard(c2.clone());
        let _held = c2.lock().unwrap();
        panic!("worker panic");
    })
    .join();
    assert!(!cache.lock().unwrap_or_else(|e| e.into_inner()).in_flight);
}
