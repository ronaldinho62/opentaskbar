use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static TEST_ID: AtomicUsize = AtomicUsize::new(0);

fn test_path(tag: &str) -> PathBuf {
    let id = TEST_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "ot-taskbar-journal-{}-{tag}-{id}.txt",
        std::process::id()
    ))
}

#[test]
fn journal_uses_the_shared_reference_path() {
    assert_eq!(
        journal_path(),
        opentaskbar_core::paths::journal_path("taskbar-state.txt")
    );
    assert_eq!(journal_path().file_name().unwrap(), "taskbar-state.txt");
    assert_eq!(
        journal_path().parent(),
        Some(opentaskbar_core::paths::shared_app_data_dir().as_path())
    );
}

#[test]
fn parse_state_masks_and_rejects_invalid_values() {
    assert_eq!(parse_state("0"), Some(0));
    assert_eq!(parse_state(" 3 "), Some(3));
    assert_eq!(parse_state("2"), Some(2));
    // Bits outside ABS_AUTOHIDE | ABS_ALWAYSONTOP are invalid (reference ParseJournal).
    for bad in [
        "4",
        "0x2",
        "-1",
        "+1",
        "",
        "  ",
        "2\n3",
        "abc",
        "4294967296",
    ] {
        assert_eq!(parse_state(bad), None, "must reject {bad:?}");
    }
    assert_eq!(resolve_state(0, false, 2), 0);
    assert_eq!(resolve_state(2, true, 2), 2);
    assert_eq!(resolve_state(2, true, 0), 0);
    assert_eq!(resolve_state(2, false, 0), 2);
}

#[test]
fn auto_hide_left_by_an_unfinished_restore_is_not_adopted() {
    // Sign-out cut the restore short: the user's bar was not auto-hiding.
    assert_eq!(resolve_state(0, true, 1), 0);
    assert_eq!(resolve_state(2, true, 3), 2);
    // The user's own auto-hide stays, and so does turning it off meanwhile.
    assert_eq!(resolve_state(1, true, 1), 1);
    assert_eq!(resolve_state(1, true, 0), 0);
}

#[test]
fn journal_writes_a_single_masked_line_without_newline() {
    let path = test_path("format");
    let _ = fs::remove_file(&path);
    write_state_to(&path, 0x82).expect("journal must write");
    assert_eq!(fs::read_to_string(&path).unwrap(), "2");
    assert_eq!(read_state_from(&path), Some(2));
    assert!(!path.with_extension("txt.tmp").exists());

    write_state_to(&path, 1).expect("journal must overwrite");
    assert_eq!(fs::read_to_string(&path).unwrap(), "1");
    let _ = fs::remove_file(&path);
}

#[test]
fn invalid_journal_falls_back_to_zero_or_live_state() {
    let path = test_path("invalid");
    fs::write(&path, "7").unwrap();
    assert_eq!(read_state_from(&path), None);
    let _ = fs::remove_file(&path);
    assert_eq!(read_state_from(&path), None);
    // No way to inject a path into effective_state; the pure decision above
    // covers the mapping, while DEFAULT_STATE documents the hidden fallback.
    assert_eq!(DEFAULT_STATE, 0);
}
