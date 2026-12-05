use super::*;

#[test]
fn shell_overlay_classes_merge_layout_and_start_lists() {
    for class in [
        "XamlExplorerHostIslandWindow",
        "MultitaskingViewFrame",
        "TaskSwitcherWnd",
        "windows.ui.core.corewindow",
        "Windows.UI.Core.CoreWindow",
        "StartMenuSizingFrame",
        "shell_lightdismissoverlay",
        "StartMenuExperienceHost",
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ] {
        assert!(is_shell_overlay_class(class), "expected overlay: {class}");
    }
    assert!(!is_shell_overlay_class("Notepad"));
    assert!(!is_shell_overlay_class(""));
    assert!(!is_shell_overlay(0));
    assert!(!is_shell_overlay_for(0, "notepad.exe"));
}

#[test]
fn core_window_is_overlay_only_for_start_shell_hosts() {
    // A random UWP app shares the CoreWindow class but is a real app window.
    assert!(is_shell_overlay_for_class(
        "Windows.UI.Core.CoreWindow",
        true
    ));
    assert!(!is_shell_overlay_for_class(
        "Windows.UI.Core.CoreWindow",
        false
    ));
    assert!(!is_shell_overlay_for_class(
        "windows.ui.core.corewindow",
        false
    ));
    assert!(is_shell_overlay_for_class("Shell_TrayWnd", false));
    assert!(is_shell_overlay_for_class(
        "XamlExplorerHostIslandWindow",
        false
    ));
    assert!(!is_shell_overlay_for_class("Notepad", true));
}

#[test]
fn display_for_falls_back_to_primary_when_unknown() {
    let all = displays();
    if let Some(primary) = all.iter().find(|display| display.is_primary) {
        let resolved = display_for("__unknown_display__").expect("primary display");
        assert_eq!(resolved.handle, primary.handle);
    }
}
