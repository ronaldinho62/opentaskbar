use super::*;

#[test]
fn setup_actions_round_trip_through_their_argument() {
    for action in [SetupAction::Install, SetupAction::Uninstall] {
        assert_eq!(SetupAction::from_arg(action.arg()), Some(action));
    }
    assert_eq!(SetupAction::from_arg("remove"), None);
}

#[test]
fn task_runs_the_installed_copy_elevated_on_demand_only() {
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
    assert!(
        !xml.contains("<Triggers>"),
        "the helper must never start on its own"
    );
}
