use super::*;

#[test]
fn lease_rejects_our_own_process_and_null_handles() {
    let ours = TaskbarLease {
        hwnd: 1,
        pid: std::process::id(),
    };
    assert!(!ours.is_valid());
    let null = TaskbarLease { hwnd: 0, pid: 4 };
    assert!(!null.is_valid());
}

#[test]
fn tray_class_identity_rejects_recycled_windows() {
    // A recycled HWND inherits nothing from the destroyed tray: liveness and
    // PID checks alone would pass for another Explorer window of the same
    // process, so the class must match a real tray class (case-insensitive).
    assert!(is_tray_class("Shell_TrayWnd"));
    assert!(is_tray_class("shell_traywnd"));
    assert!(is_tray_class("Shell_SecondaryTrayWnd"));
    assert!(!is_tray_class("Progman"));
    assert!(!is_tray_class("Shell_TrayWnd2"));
    assert!(!is_tray_class(""));
    // A bogus lease never validates as the primary tray either.
    let bogus = TaskbarLease {
        hwnd: 0xDEAD,
        pid: 999_999,
    };
    assert!(!bogus.is_valid_primary());
}

#[test]
fn only_the_shell_process_owns_the_taskbar() {
    assert!(is_shell_owned(2564, 2564));
    // A fake tray in a test or a second dock process is not the taskbar.
    assert!(!is_shell_owned(3188, 2564));
    // No shell running: nothing qualifies.
    assert!(!is_shell_owned(2564, 0));
    assert!(!is_shell_owned(0, 0));
}
