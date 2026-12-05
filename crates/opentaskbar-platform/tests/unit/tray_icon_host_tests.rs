use super::*;
use std::collections::HashSet;

#[test]
fn normalize_desired_deduplicates_and_caps() {
    let paths: Vec<String> = (0..20).map(|i| format!(r"C:\Apps\App{i}.exe")).collect();
    let mut with_duplicate = vec![r"C:\Apps\A.EXE".to_owned(), r"c:\apps\a.exe".to_owned()];
    with_duplicate.extend(paths);
    let normalized = normalize_desired(&with_duplicate);
    assert_eq!(normalized.len(), MAX_HOSTED_ICONS);
    assert_eq!(normalized[0], r"C:\Apps\A.EXE");
    assert_eq!(
        normalize_desired(&[String::new(), "  ".to_owned()]),
        [] as [std::string::String; 0]
    );
}

#[test]
fn reconcile_plan_removes_icons_for_exited_processes() {
    let desired = vec![
        r"C:\Apps\Alive.exe".to_owned(),
        r"C:\Apps\Gone.exe".to_owned(),
    ];
    let hosted = desired.clone();
    let mut running = HashSet::new();
    running.insert("alive.exe".to_owned());
    let (remove, add, update) = reconcile_plan(&desired, &hosted, &running);
    assert_eq!(remove, vec![r"C:\Apps\Gone.exe".to_owned()]);
    assert_eq!(add, [] as [std::string::String; 0]);
    assert_eq!(update, vec![r"C:\Apps\Alive.exe".to_owned()]);
}

#[test]
fn reconcile_plan_adds_new_running_pin_and_keeps_live_icons() {
    let desired = vec![
        r"C:\Apps\Existing.exe".to_owned(),
        r"C:\Apps\New.exe".to_owned(),
    ];
    let hosted = vec![r"C:\Apps\Existing.exe".to_owned()];
    let running = HashSet::from(["existing.exe".to_owned(), "new.exe".to_owned()]);
    let (remove, add, update) = reconcile_plan(&desired, &hosted, &running);
    assert_eq!(remove, [] as [std::string::String; 0]);
    assert_eq!(add, vec![r"C:\Apps\New.exe".to_owned()]);
    assert_eq!(update, vec![r"C:\Apps\Existing.exe".to_owned()]);
}

#[test]
fn reconcile_plan_never_hosts_a_process_that_is_not_running() {
    let desired = vec![r"C:\Apps\Closed.exe".to_owned()];
    let (remove, add, update) = reconcile_plan(&desired, &[], &HashSet::new());
    assert!(remove.is_empty() && add.is_empty() && update.is_empty());
}

#[test]
fn executable_file_lower_is_case_insensitive() {
    assert_eq!(
        executable_file_lower(r"C:\Program Files\Vendor\MyApp.EXE"),
        "myapp.exe"
    );
    assert_eq!(executable_file_lower("shell:AppsFolder\\App!Id"), "app!id");
}
