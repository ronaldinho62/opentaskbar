use super::*;

/// Ports every `TaskbarWindowRules` vector from reference
/// `tests/OpenTaskbar.Tests/TaskbarWindowChecks.cs`.
#[test]
fn shell_rules_match_native_taskbar_eligibility() {
    assert!(has_taskbar_button(0, false, false));
    assert!(!has_taskbar_button(WS_EX_TOOLWINDOW, false, false));
    assert!(has_taskbar_button(
        WS_EX_TOOLWINDOW | WS_EX_APPWINDOW,
        false,
        false
    ));
    assert!(!has_taskbar_button(WS_EX_NOACTIVATE, false, false));
    assert!(!has_taskbar_button(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        false,
        false
    ));
    assert!(has_taskbar_button(
        WS_EX_NOACTIVATE | WS_EX_APPWINDOW,
        false,
        false
    ));
    assert!(!has_taskbar_button(0, true, false));
    assert!(has_taskbar_button(WS_EX_APPWINDOW, true, false));
    assert!(!has_taskbar_button(0, false, true));
    assert!(!has_taskbar_button(WS_EX_APPWINDOW, true, true));
}

#[test]
fn cloak_and_immersive_frame_filters() {
    // App-cloaked (1) and inherited-cloaked (4) windows are hidden; the
    // virtual-desktop shell cloak (2) is explicitly kept.
    assert!(is_hidden_cloak(1));
    assert!(is_hidden_cloak(4));
    assert!(!is_hidden_cloak(0));
    assert!(!is_hidden_cloak(CLOAKED_SHELL));
    assert!(is_hidden_cloak(CLOAKED_SHELL | 1));

    assert!(is_hidden_immersive_frame("Windows.UI.Core.CoreWindow", 0));
    assert!(is_hidden_immersive_frame("ApplicationFrameWindow", 0));
    assert!(is_hidden_immersive_frame("StartMenuSizingFrame", 0));
    assert!(is_hidden_immersive_frame("Shell_LightDismissOverlay", 0));
    assert!(!is_hidden_immersive_frame(
        "ApplicationFrameWindow",
        WS_EX_WINDOWEDGE
    ));
    assert!(!is_hidden_immersive_frame("MozillaWindowClass", 0));
    assert!(!is_hidden_immersive_frame("Notepad", 0));
}

#[test]
fn hwnd_check_rejects_null_deleted_and_hidden_cloak_without_touching_a_window() {
    // The cheap guards are evaluated before any Win32 style/prop/class call.
    let never_asked = || -> Option<bool> { panic!("desktop queried for a rejected window") };
    assert!(!has_taskbar_button_for_hwnd(0, 0, never_asked));
    assert!(!has_taskbar_button_for_hwnd(0, CLOAKED_SHELL, never_asked));
    assert!(!has_taskbar_button_for_hwnd(
        0,
        CLOAKED_SHELL | 1,
        never_asked
    ));
}

#[test]
fn shell_cloak_hides_prelaunched_windows_but_keeps_other_desktops() {
    // A prelaunched app (Settings started by SysMain) is shell-cloaked while
    // on the current desktop: it was never shown and must not get a button.
    assert!(is_hidden_shell_cloak(CLOAKED_SHELL, Some(true)));
    // A window on another virtual desktop keeps the existing exception.
    assert!(!is_hidden_shell_cloak(CLOAKED_SHELL, Some(false)));
    // Without a desktop answer the virtual-desktop behaviour is unchanged.
    assert!(!is_hidden_shell_cloak(CLOAKED_SHELL, None));
    // Uncloaked windows and other cloak reasons are not this rule's business.
    assert!(!is_hidden_shell_cloak(0, Some(true)));
    assert!(!is_hidden_shell_cloak(CLOAKED_SHELL | 1, Some(true)));
}
