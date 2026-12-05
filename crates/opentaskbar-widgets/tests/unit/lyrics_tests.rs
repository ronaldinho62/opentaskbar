use super::*;

#[test]
fn lrc_parser_handles_meta_multi_timestamps_and_ms_precision() {
    let lrc = "\
[ar:Daft Punk]
[ti:Veridis Quo]
[00:12.00][01:12.500] Chorus line
[00:05.25] First line
[00:08.5] Half second
[00:10.00]
[invalid:tag]
";
    let lines = parse_lrc(lrc);
    assert_eq!(lines.len(), 4);
    assert_eq!(
        lines[0],
        LyricLine {
            time_ms: 5250,
            text: "First line".into()
        }
    );
    assert_eq!(
        lines[1],
        LyricLine {
            time_ms: 8500,
            text: "Half second".into()
        }
    );
    assert_eq!(
        lines[2],
        LyricLine {
            time_ms: 12000,
            text: "Chorus line".into()
        }
    );
    assert_eq!(
        lines[3],
        LyricLine {
            time_ms: 72500,
            text: "Chorus line".into()
        }
    );
}

#[test]
fn binary_search_line_at_and_window_around() {
    let synced = SyncedLyrics::from_lrc(
        "artist\u{1f}track",
        "[00:05.00] Line 1\n[00:10.00] Line 2\n[00:15.00] Line 3\n[00:20.00] Line 4\n",
    );
    assert_eq!(synced.line_at(4999), None);
    assert_eq!(
        synced.line_at(5000).map(|(i, l)| (i, l.text.as_str())),
        Some((0, "Line 1"))
    );
    assert_eq!(
        synced.line_at(14999).map(|(i, l)| (i, l.text.as_str())),
        Some((1, "Line 2"))
    );
    assert_eq!(
        synced.line_at(25000).map(|(i, l)| (i, l.text.as_str())),
        Some((3, "Line 4"))
    );

    let win = synced.window_around(16000, 1, 1);
    assert_eq!(win.len(), 3);
    assert_eq!((win[0].0, win[0].2), (1, false));
    assert_eq!((win[1].0, win[1].2), (2, true));
    assert_eq!((win[2].0, win[2].2), (3, false));
}

#[test]
fn lru_evicts_oldest_beyond_eight_tracks_and_disabled_is_noop() {
    let mut cache = LyricsCache::new();
    assert!(
        cache
            .poll_for_track(false, "Song", "Artist", Some(180))
            .is_none()
    );
    assert!(cache.poll_for_track(true, "   ", "Artist", None).is_none());
    assert_eq!(cache.len(), 0);

    for i in 0..10 {
        cache.insert(SyncedLyrics::from_lrc(
            track_key(&format!("Song {i}"), "Artist"),
            "[00:01.00] Hello",
        ));
    }
    assert_eq!(cache.len(), MAX_CACHED_TRACKS);
    assert!(!cache.contains(&track_key("Song 0", "Artist")));
    assert!(!cache.contains(&track_key("Song 1", "Artist")));
    assert!(cache.contains(&track_key("Song 2", "Artist")));
    assert!(cache.contains(&track_key("Song 9", "Artist")));

    // Touch Song 2 via poll_for_track so it moves to MRU and survives next eviction.
    assert!(
        cache
            .poll_for_track(true, "Song 2", "Artist", None)
            .is_some()
    );
    cache.insert(SyncedLyrics::from_lrc(
        track_key("Song A", "Artist A"),
        "[00:01.00] A",
    ));
    assert_eq!(cache.len(), MAX_CACHED_TRACKS);
    assert!(cache.contains(&track_key("Song 2", "Artist")));
    assert!(!cache.contains(&track_key("Song 3", "Artist")));
    assert!(
        cache
            .poll_for_track(true, "Song A", "Artist A", None)
            .is_some()
    );
}
