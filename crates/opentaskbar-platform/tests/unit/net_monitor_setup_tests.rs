use super::*;

fn temp_install_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "opentaskbar-netmonitor-setup-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn record_owner_keeps_the_new_entry_and_evicts_the_oldest_at_the_cap() {
    let owners: Vec<String> = (0..MAX_OWNER_ENTRIES)
        .map(|index| format!(r"C:\installs\old{index}.exe"))
        .collect();
    let recorded = record_owner(owners, r"D:\portable\OpenTaskbar.exe");
    assert_eq!(recorded.len(), MAX_OWNER_ENTRIES);
    assert_eq!(recorded.last().unwrap(), r"D:\portable\OpenTaskbar.exe");
    assert!(
        !recorded
            .iter()
            .any(|entry| entry == r"C:\installs\old0.exe"),
        "the oldest entry is evicted, not the one just recorded"
    );
    // Re-recording an existing owner at the cap changes nothing.
    let again = record_owner(recorded.clone(), r"d:\portable\opentaskbar.exe");
    assert_eq!(again, recorded);
}

#[test]
fn setup_actions_round_trip_through_their_argument() {
    for action in [SetupAction::Install, SetupAction::Uninstall] {
        assert_eq!(SetupAction::from_arg(action.arg()), Some(action));
    }
    assert_eq!(SetupAction::from_arg("remove"), None);
}

#[test]
fn task_runs_the_installed_copy_elevated_with_logon_owner_check() {
    let xml = task_xml(
        r"C:\Program Files\OpenTaskbar NetMonitor\a&b.exe",
        r"PC\user",
    );
    assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
    assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
    assert!(
        xml.contains(r#"<Command>"C:\Program Files\OpenTaskbar NetMonitor\a&amp;b.exe"</Command>"#)
    );
    assert!(xml.contains(&format!("<Arguments>{HELPER_ARG}</Arguments>")));
    // The logon trigger exists solely so a helper whose owner vanished
    // (dock uninstalled) can self-clean on next logon; the helper checks
    // ownership before starting any ETW trace and exits immediately when
    // an owner is present but no dock asked for a session yet.
    assert!(
        xml.contains("<LogonTrigger>"),
        "logon cleanup check trigger"
    );
    assert!(xml.contains("<UserId>PC\\user</UserId>"));
}

#[test]
fn rollback_restores_the_previous_installation_instead_of_deleting_it() {
    let dir = temp_install_dir("rollback-previous");
    // Previous working installation, as the failed reinstall found it.
    std::fs::write(dir.join(HELPER_FILE_NAME), b"previous helper").unwrap();
    std::fs::write(dir.join(OWNER_FILE_NAME), r"C:\previous\OpenTaskbar.exe").unwrap();
    let rollback = InstallRollback::capture(&dir);
    rollback.backup_previous().unwrap();
    // The failed install overwrote both files before registration failed.
    std::fs::write(dir.join(HELPER_FILE_NAME), b"half-installed helper").unwrap();
    std::fs::write(dir.join(OWNER_FILE_NAME), b"half-installed owner").unwrap();
    rollback.rollback();
    assert_eq!(
        std::fs::read(dir.join(HELPER_FILE_NAME)).unwrap(),
        b"previous helper"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join(OWNER_FILE_NAME)).unwrap(),
        r"C:\previous\OpenTaskbar.exe"
    );
    assert!(!dir.join(HELPER_BACKUP_FILE_NAME).exists());
    assert!(!dir.join(OWNER_BACKUP_FILE_NAME).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rollback_on_a_fresh_install_removes_only_what_this_install_wrote() {
    let dir = temp_install_dir("rollback-fresh").join("install");
    std::fs::create_dir_all(&dir).unwrap();
    let rollback = InstallRollback::capture(&dir);
    rollback.backup_previous().unwrap();
    std::fs::write(dir.join(HELPER_FILE_NAME), b"half-installed helper").unwrap();
    std::fs::write(dir.join(OWNER_FILE_NAME), b"half-installed owner").unwrap();
    rollback.rollback();
    assert!(!dir.join(HELPER_FILE_NAME).exists());
    assert!(!dir.join(OWNER_FILE_NAME).exists());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
