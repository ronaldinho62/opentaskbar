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
fn only_the_shell_process_owns_the_taskbar() {
    assert!(is_shell_owned(2564, 2564));
    // A fake tray in a test or a second dock process is not the taskbar.
    assert!(!is_shell_owned(3188, 2564));
    // No shell running: nothing qualifies.
    assert!(!is_shell_owned(2564, 0));
    assert!(!is_shell_owned(0, 0));
}
