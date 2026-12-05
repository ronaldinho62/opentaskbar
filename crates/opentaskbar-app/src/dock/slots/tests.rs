// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::redundant_closure_for_method_calls)]
use super::*;

#[test]
fn canonical_spec_keeps_launchable_paths_untouched() {
    assert_eq!(
        canonical_background_pin_spec(r"  C:\Apps\Tray App.EXE  "),
        r"C:\Apps\Tray App.EXE"
    );
    assert_eq!(
        canonical_background_pin_spec(
            r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"
        ),
        r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"
    );
    assert_eq!(canonical_background_pin_spec("   "), "");
}

#[test]
fn background_pin_stores_a_single_canonical_spec() {
    let mut settings = DockSettings::default();
    update_background_pin(&mut settings, r"C:\Apps\Tray.EXE", true);
    assert_eq!(
        settings.user_pinned_background_apps,
        vec![r"C:\Apps\Tray.EXE".to_owned()]
    );
    // Case-only re-pin must not create a duplicate row.
    update_background_pin(&mut settings, r"c:\apps\tray.exe", true);
    assert_eq!(settings.user_pinned_background_apps.len(), 1);

    // Legacy `path:` keys and raw paths identify the same stored spec.
    update_background_pin(&mut settings, r"path:c:\apps\tray.exe|7", false);
    assert_eq!(
        settings.user_pinned_background_apps,
        [] as [std::string::String; 0]
    );
}

#[test]
fn background_pin_removes_stale_ordinary_pin_with_same_identity() {
    let mut settings = DockSettings::default();
    settings
        .user_pinned_apps
        .push(r"c:\apps\tray.exe".to_owned());
    settings.pin_order = Some(vec![r"c:\apps\tray.exe".to_owned()]);
    update_background_pin(&mut settings, r"C:\Apps\Tray.exe", true);
    assert_eq!(settings.user_pinned_apps, [] as [std::string::String; 0]);
    assert!(
        settings
            .pin_order
            .as_ref()
            .is_some_and(|order| order.is_empty())
    );
}
