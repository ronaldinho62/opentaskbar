use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static TEST_ID: AtomicUsize = AtomicUsize::new(0);

fn test_root(tag: &str) -> std::path::PathBuf {
    let id = TEST_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("ot-shell-files-{}-{tag}-{id}", std::process::id()))
}

#[test]
fn double_null_layout() {
    let buffer = double_null(&["C:\\a".to_owned(), "C:\\b".to_owned()]);
    assert_eq!(buffer.last(), Some(&0));
    assert_eq!(buffer.get(buffer.len() - 2), Some(&0));
    assert!(buffer.windows(2).any(|w| w == [0, 0]));
    assert!(buffer.iter().take(buffer.len() - 2).any(|&c| c == 0));
}

#[test]
fn filter_skips_missing_duplicates_and_desktop_self() {
    let root = test_root("basic");
    let desktop = root.join("Desktop");
    let file = desktop.join("existing.txt");
    std::fs::create_dir_all(&desktop).unwrap();
    std::fs::write(&file, b"x").unwrap();
    let desktop_s = desktop.to_string_lossy().into_owned();
    let file_s = file.to_string_lossy().into_owned();

    let filtered = filter_transfer_paths(
        &[
            file_s.clone(),
            file_s.clone(),
            desktop_s.clone(),
            root.join("missing.txt").to_string_lossy().into_owned(),
            String::new(),
        ],
        &desktop_s,
        true,
    );
    assert_eq!(filtered, vec![normalize_path(&file_s).unwrap()]);
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn filter_skips_ancestor_and_direct_child_on_move() {
    let root = test_root("ancestor");
    let desktop = root.join("Desktop");
    let child = desktop.join("child.txt");
    let outside = root.join("outside.txt");
    std::fs::create_dir_all(&desktop).unwrap();
    std::fs::write(&child, b"x").unwrap();
    std::fs::write(&outside, b"x").unwrap();
    let desktop_s = desktop.to_string_lossy().into_owned();
    let root_s = root.to_string_lossy().into_owned();
    let child_s = child.to_string_lossy().into_owned();
    let outside_s = outside.to_string_lossy().into_owned();

    let moved = filter_transfer_paths(
        &[root_s, child_s.clone(), outside_s.clone()],
        &desktop_s,
        false,
    );
    assert_eq!(moved, vec![normalize_path(&outside_s).unwrap()]);

    let copied = filter_transfer_paths(&[child_s], &desktop_s, true);
    assert_eq!(copied.len(), 1);
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn drive_roots_are_skipped() {
    let root = test_root("roots");
    std::fs::create_dir_all(&root).unwrap();
    let desktop_s = root.to_string_lossy().into_owned();
    let filtered = filter_transfer_paths(&["C:\\".to_owned()], &desktop_s, true);
    assert_eq!(filtered, [] as [std::string::String; 0]);
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn under_checks_are_case_insensitive() {
    assert!(is_under("C:\\Users\\Me", "c:\\users\\me\\Desktop"));
    assert!(!is_under("C:\\Users\\Me", "C:\\Users\\Me2"));
    assert!(!is_under("C:\\Users\\Me", "C:\\Users\\Me"));
}
