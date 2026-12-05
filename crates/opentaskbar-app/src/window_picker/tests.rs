use super::*;

fn window(hwnd: usize, aumid: &str, exe: &str, title: &str) -> RunningWindow {
    RunningWindow {
        hwnd,
        pid: hwnd as u32 + 100,
        title: title.to_owned(),
        exe_path: exe.to_owned(),
        aumid: aumid.to_owned(),
        is_foreground: false,
    }
}

#[test]
fn matches_window_prefers_aumid_case_insensitively() {
    let app = PickerApp::new("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "");
    let w = window(
        1,
        "microsoft.windowsterminal_8wekyb3d8bbwe!APP",
        r"C:\Windows\System32\wt.exe",
        "Term",
    );
    assert!(matches_window(&app, &w));
    let other = window(2, "Other.App!App", r"C:\Windows\System32\wt.exe", "Term");
    assert!(!matches_window(&app, &other));
}

#[test]
fn matches_window_falls_back_to_executable_path() {
    let app = PickerApp::new("Packaged.Only!App", r"C:\Tools\App.EXE");
    // Classic Win32 window has no AUMID -> exe fallback, ignoring the app AUMID.
    let w = window(1, "", r"c:\tools\app.exe", "App");
    assert!(matches_window(&app, &w));
    // Both AUMIDs present -> exe is not consulted.
    let packaged_other_exe = window(2, "Packaged.Only!App", r"C:\Elsewhere\other.exe", "App");
    assert!(matches_window(&app, &packaged_other_exe));
}

#[test]
fn matches_window_empty_identity_matches_everything() {
    let w = window(1, "", "", "Any");
    assert!(matches_window(&PickerApp::default(), &w));
}

#[test]
fn order_windows_dedupes_and_puts_calling_monitor_first() {
    let windows = vec![
        window(1, "", r"C:\a.exe", "other-1"),
        window(2, "", r"C:\a.exe", "here-1"),
        window(2, "", r"C:\a.exe", "duplicate"),
        window(3, "", r"C:\a.exe", "other-2"),
        window(0, "", r"C:\a.exe", "invalid"),
        window(4, "", r"C:\b.exe", "filtered"),
    ];
    let app = PickerApp::new("", r"C:\a.exe");
    let monitor_of = |hwnd: usize| if hwnd == 2 || hwnd == 4 { 7 } else { 9 };
    let ordered = order_windows(windows, &app, 7, monitor_of);
    assert_eq!(
        ordered.iter().map(|w| w.hwnd).collect::<Vec<_>>(),
        vec![2, 1, 3]
    );
    assert_eq!(
        ordered[0].title, "here-1",
        "first occurrence must win dedupe"
    );
}

#[test]
fn order_windows_is_stable_inside_each_monitor_group() {
    let windows = vec![
        window(1, "", r"C:\a.exe", "far-1"),
        window(2, "", r"C:\a.exe", "near-1"),
        window(3, "", r"C:\a.exe", "far-2"),
        window(4, "", r"C:\a.exe", "near-2"),
    ];
    let monitor_of = |hwnd: usize| if hwnd.is_multiple_of(2) { 1 } else { 2 };
    let ordered = order_windows(windows, &PickerApp::default(), 1, monitor_of);
    assert_eq!(
        ordered.iter().map(|w| w.title.as_str()).collect::<Vec<_>>(),
        vec!["near-1", "near-2", "far-1", "far-2"]
    );
}

#[test]
fn page_count_matches_reference_integer_expression() {
    assert_eq!(page_count(0, 9), 0);
    assert_eq!(page_count(1, 9), 1);
    assert_eq!(page_count(9, 9), 1);
    assert_eq!(page_count(10, 9), 2);
    assert_eq!(page_count(18, 9), 2);
    assert_eq!(page_count(19, 9), 3);
}

#[test]
fn grid_cells_are_row_major_three_columns() {
    let cells = grid_cells(8, 0, 9, 3);
    assert_eq!(cells.len(), 8);
    assert_eq!(
        cells[0],
        GridCell {
            index: 0,
            row: 0,
            col: 0
        }
    );
    assert_eq!(
        cells[2],
        GridCell {
            index: 2,
            row: 0,
            col: 2
        }
    );
    assert_eq!(
        cells[3],
        GridCell {
            index: 3,
            row: 1,
            col: 0
        }
    );
    assert_eq!(
        cells[7],
        GridCell {
            index: 7,
            row: 2,
            col: 1
        }
    );
}

#[test]
fn grid_cells_second_page_uses_absolute_indices() {
    let cells = grid_cells(14, 1, 9, 3);
    assert_eq!(cells.len(), 5);
    assert_eq!(
        cells[0],
        GridCell {
            index: 9,
            row: 0,
            col: 0
        }
    );
    assert_eq!(
        cells[4],
        GridCell {
            index: 13,
            row: 1,
            col: 1
        }
    );
    assert_eq!(grid_cells(14, 2, 9, 3), [] as [GridCell; 0]);
}

#[test]
fn geometry_matches_reference_vector_for_1080p_work_area() {
    // 1920x1080 screen minus a 48px taskbar -> 1920x1032 work area.
    let g = geometry_for_area(1920, 1032, 12);
    assert_eq!(g.columns, 3);
    assert_eq!(g.rows, 3);
    assert_eq!(g.page_size, 9);
    assert_eq!(g.card_width, 312.0);
    assert_eq!(g.card_height, 222.0);
    // 3*(312+12) + 36 + 2 = 1010; 3*(222+12) + 36 + 58 + 43 = 839
    assert_eq!(g.frame_size(9, true), (1010, 839));
    // Last page has ceil(4/3) = 2 rows and no pager.
    assert_eq!(g.frame_size(4, false), (1010, 562));
}

#[test]
fn geometry_clamps_small_and_large_work_areas() {
    let small = geometry_for_area(400, 300, 8);
    assert_eq!(small.columns, 1);
    assert_eq!(small.rows, 1);
    assert_eq!(small.page_size, 1);
    assert_eq!(small.card_height, 132.0);

    let tiny = geometry_for_area(1, 1, 1);
    assert_eq!(tiny.columns, 1);
    assert_eq!(tiny.card_width, 1.0);
    assert_eq!(tiny.card_height, 64.0);

    let wide = geometry_for_area(3840, 2160, 1);
    assert_eq!(wide.columns, 1, "columns never exceed the window count");
}

#[test]
fn center_in_area_handles_negative_virtual_desktop_origin() {
    assert_eq!(center_in_area((0, 0, 1920, 1032), 1004, 769), (458, 131));
    // 1080-high left monitor: y = -200 + (1080 - 769) / 2 = -45.
    assert_eq!(
        center_in_area((-1920, -200, 0, 880), 1004, 769),
        (-1462, -45)
    );
}

#[test]
fn navigation_arrows_and_home_end_clamp_to_visible_page() {
    assert_eq!(
        navigate(PickerKey::Left, 0, 9, 3, 0, 3),
        PickerAction::Move(0)
    );
    assert_eq!(
        navigate(PickerKey::Right, 8, 9, 3, 0, 3),
        PickerAction::Move(8)
    );
    assert_eq!(
        navigate(PickerKey::Right, 4, 9, 3, 0, 3),
        PickerAction::Move(5)
    );
    assert_eq!(
        navigate(PickerKey::Up, 1, 9, 3, 0, 3),
        PickerAction::Move(0)
    );
    assert_eq!(
        navigate(PickerKey::Down, 7, 9, 3, 0, 3),
        PickerAction::Move(8)
    );
    assert_eq!(
        navigate(PickerKey::Home, 5, 9, 3, 0, 3),
        PickerAction::Move(0)
    );
    assert_eq!(
        navigate(PickerKey::End, 0, 9, 3, 0, 3),
        PickerAction::Move(8)
    );
}

#[test]
fn navigation_page_keys_change_page_and_reset_selection() {
    assert_eq!(
        navigate(PickerKey::PageDown, 7, 9, 3, 0, 3),
        PickerAction::SetPage(1)
    );
    assert_eq!(
        navigate(PickerKey::PageUp, 0, 9, 3, 2, 3),
        PickerAction::SetPage(1)
    );
    assert_eq!(
        navigate(PickerKey::PageDown, 0, 9, 3, 2, 3),
        PickerAction::Ignore
    );
    assert_eq!(
        navigate(PickerKey::PageUp, 0, 9, 3, 0, 3),
        PickerAction::Ignore
    );
}

#[test]
fn navigation_escape_and_confirm() {
    assert_eq!(
        navigate(PickerKey::Escape, 3, 9, 3, 0, 3),
        PickerAction::Close
    );
    assert_eq!(
        navigate(PickerKey::Confirm, 3, 9, 3, 0, 3),
        PickerAction::Confirm
    );
    assert_eq!(
        navigate(PickerKey::Right, 0, 0, 3, 0, 0),
        PickerAction::Ignore
    );
    assert_eq!(
        navigate(PickerKey::Escape, 0, 0, 3, 0, 0),
        PickerAction::Close
    );
}
