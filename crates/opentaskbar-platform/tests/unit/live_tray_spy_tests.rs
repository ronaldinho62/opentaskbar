use std::os::windows::io::AsRawHandle;

use super::{
    LAST_PROCESS_IMAGE, SHELL_TRAY_MAX_BYTES, SHELL_TRAY_MIN_BYTES, process_image_path,
    shell_tray_payload_size_supported, taskbar_was_replaced, tray_process_image_path,
};

#[test]
fn a_dpi_change_of_the_same_taskbar_keeps_the_known_tray_icons() {
    let tray = (0x1_0020, 4_100);
    assert!(!taskbar_was_replaced(Some(tray), Some(tray)));

    // Explorer restarted, rebuilt its taskbar, appeared for the first time or is gone.
    let restarted = (tray.0, 5_200);
    let rebuilt = (0x3_0040, tray.1);
    assert!(taskbar_was_replaced(Some(tray), Some(restarted)));
    assert!(taskbar_was_replaced(Some(tray), Some(rebuilt)));
    assert!(taskbar_was_replaced(None, Some(tray)));
    assert!(taskbar_was_replaced(Some(tray), None));
}

#[test]
fn shell_tray_payload_size_is_bounded() {
    let min = SHELL_TRAY_MIN_BYTES as u32;
    assert!(!shell_tray_payload_size_supported(min - 1));
    assert!(shell_tray_payload_size_supported(min));
    assert!(shell_tray_payload_size_supported(SHELL_TRAY_MAX_BYTES));
    assert!(!shell_tray_payload_size_supported(SHELL_TRAY_MAX_BYTES + 1));
}

#[test]
fn tray_process_path_reuses_the_live_owner_handle() {
    let pid = std::process::id();
    let expected = process_image_path(pid);
    assert_ne!(expected, "");
    assert!(tray_process_image_path(pid).eq_ignore_ascii_case(&expected));
    let handle = LAST_PROCESS_IMAGE.with(|cached| {
        cached
            .borrow()
            .as_ref()
            .map(|(_, handle, _)| handle.as_raw_handle())
    });
    assert!(handle.is_some());
    assert!(tray_process_image_path(pid).eq_ignore_ascii_case(&expected));
    LAST_PROCESS_IMAGE.with(|cached| {
        assert_eq!(
            cached
                .borrow()
                .as_ref()
                .map(|(_, handle, _)| handle.as_raw_handle()),
            handle
        );
        *cached.borrow_mut() = None;
    });
}

#[test]
fn unknown_tray_owner_has_no_process_path() {
    assert!(tray_process_image_path(0).bytes().next().is_none());
}

#[test]
fn spy_window_stays_hidden_when_another_program_shows_the_taskbar() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetWindowRect, HWND_TOPMOST, IsWindowVisible,
        RegisterClassExW, SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED, SW_SHOWNA, SW_SHOWNOACTIVATE,
        SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos, ShowWindow, UnregisterClassW,
        WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    // A private class name: a second `Shell_TrayWnd` would disturb the live shell.
    let class = super::wide("OpenTaskbarSpyVisibilityTest");
    // SAFETY: registers, drives and destroys a window owned by this test thread.
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(super::spy_wnd_proc),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        assert_ne!(RegisterClassExW(&raw const wc), 0);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());

        for command in [
            SW_SHOW,
            SW_SHOWNA,
            SW_SHOWNOACTIVATE,
            SW_SHOWNORMAL,
            SW_RESTORE,
            SW_SHOWMAXIMIZED,
        ] {
            ShowWindow(hwnd, command);
            assert_eq!(IsWindowVisible(hwnd), 0, "ShowWindow({command})");
        }

        // Moving still works, so the spy keeps mirroring Explorer's taskbar.
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        assert_ne!(SetWindowPos(hwnd, HWND_TOPMOST, 5, 6, 70, 8, flags), 0);
        assert_eq!(IsWindowVisible(hwnd), 0, "SetWindowPos(SWP_SHOWWINDOW)");
        let mut rect = std::mem::zeroed();
        assert_ne!(GetWindowRect(hwnd, &raw mut rect), 0);
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (5, 6, 75, 14)
        );

        DestroyWindow(hwnd);
        UnregisterClassW(class.as_ptr(), std::ptr::null_mut());
    }
}
