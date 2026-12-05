// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::borrow_as_ptr, clippy::undocumented_unsafe_blocks)]
// Legacy paths assume invariants established by the caller; migration tracked separately.
#![allow(clippy::expect_used)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(
    clippy::cast_lossless,
    clippy::semicolon_if_nothing_returned,
    clippy::single_match_else,
    clippy::verbose_bit_mask
)]
use crate::ui::menu::*;

/// Pure `WM_KEYDOWN` classification (Enter **and** Space confirm, arrows navigate).
#[must_use]
pub fn menu_key_action(msg: u32, wparam: WPARAM) -> MenuKeyAction {
    if msg != WM_KEYDOWN {
        return MenuKeyAction::Other;
    }
    match wparam as u16 {
        VK_ESCAPE => MenuKeyAction::Escape,
        VK_UP => MenuKeyAction::Up,
        VK_DOWN => MenuKeyAction::Down,
        VK_PRIOR => MenuKeyAction::PageUp,
        VK_NEXT => MenuKeyAction::PageDown,
        VK_HOME => MenuKeyAction::Home,
        VK_END => MenuKeyAction::End,
        VK_LEFT => MenuKeyAction::Left,
        VK_RIGHT => MenuKeyAction::Right,
        VK_RETURN | VK_SPACE => MenuKeyAction::Confirm,
        _ => MenuKeyAction::Other,
    }
}

/// True when the window that just took focus is a screen-capture overlay, so
/// the open menu must stay visible and be part of the screenshot
/// (Win+Shift+S / Snipping Tool, ShareX, Lightshot, Greenshot, Flameshot,
/// Snipaste). A null/foreign window closes the menu as before.
#[must_use]
fn screen_capture_keeps_menu_open(hwnd: HWND) -> bool {
    crate::platform::privacy_dots::is_screen_capture_window(hwnd)
        || crate::platform::win32::is_screen_capture_overlay_active_foreground()
}

pub fn menu_row_emphasis(
    index: usize,
    pointer_hover: Option<usize>,
    keyboard_focus: Option<usize>,
) -> (bool, bool) {
    let keyboard = keyboard_focus == Some(index);
    (pointer_hover == Some(index) || keyboard, keyboard)
}

pub fn submenu_should_close_on_scroll(is_submenu: bool, scroll_changed: bool) -> bool {
    !is_submenu && scroll_changed
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuWheelTarget {
    Root,
    Submenu,
}

pub fn menu_wheel_target(
    point: (i32, i32),
    root: RECT,
    submenu: Option<RECT>,
) -> Option<MenuWheelTarget> {
    let contains = |rect: RECT| {
        point.0 >= rect.left && point.0 < rect.right && point.1 >= rect.top && point.1 < rect.bottom
    };
    if submenu.is_some_and(contains) {
        Some(MenuWheelTarget::Submenu)
    } else if contains(root) {
        Some(MenuWheelTarget::Root)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
pub fn create_pane_window(
    info: SessionInfo,
    entries: Vec<MenuEntry>,
    width_dips: f32,
    viewport_h: i32,
    x: i32,
    y: i32,
    is_submenu: bool,
    formats: Option<MenuTextFormats>,
) -> Option<Box<MenuPane>> {
    let SessionInfo {
        session,
        hinstance,
        class_name: class_ptr,
        dpi,
        is_dark,
        border,
    } = info;
    let dpi = dpi.max(0.5);
    // DWrite is mandatory: without text formats every row would render blank.
    // Bail before creating any HWND (and before the modal loop) on failure.
    let formats = formats.or_else(create_menu_formats)?;
    let (menu_w, content_h, row_rects) = measure_entries(&entries, width_dips, dpi);
    // The window is only as tall as the capped viewport; row_rects and
    // `content_h` still describe the full unscrolled menu.
    let viewport_h = viewport_h.max(1).min(content_h.max(1));
    let use_spatial_glass = border.glass_config.enabled;
    let base_ex_style =
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if is_submenu { WS_EX_NOACTIVATE } else { 0 };
    let create_hwnd = |ex_style: u32| -> HWND {
        unsafe {
            CreateWindowExW(
                ex_style,
                class_ptr,
                wide("").as_ptr(),
                WS_POPUP,
                x,
                y,
                menu_w,
                viewport_h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            )
        }
    };
    let mut hwnd = create_hwnd(
        base_ex_style
            | if use_spatial_glass {
                WS_EX_NOREDIRECTIONBITMAP
            } else {
                0
            },
    );
    if hwnd.is_null() {
        return None;
    }

    let (acrylic, d2d, spatial_glass, dcomp_fg, glass_formats) = if use_spatial_glass {
        configure_host_backdrop_window(hwnd as usize, is_dark, true);
        // Apply Windows 11 native rounded corners (with DWM border disabled so only
        // SpatialGlassHost's crisp rim or our rounded Direct2D hairline renders)
        // to get clean OS drop shadow elevation.
        set_dwm_u32(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        set_dwm_u32(hwnd, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        let mut host = SpatialGlassHost::attach(hwnd as usize, false, border.glass_config);
        if let Some(ref mut g) = host {
            g.sync_rect(
                0.0,
                0.0,
                menu_w as f32,
                viewport_h as f32,
                (8.0 * dpi).round(),
                dpi,
                0.0,
                0.0,
            );
        }
        let fg = DCompForeground::new(hwnd as usize);
        let fmts = Some(formats);
        if host.is_some() && fg.is_some() {
            (true, None, host, fg, fmts)
        } else {
            // Release any partial DComp bindings and recreate the HWND without
            // WS_EX_NOREDIRECTIONBITMAP so ID2D1HwndRenderTarget can actually present.
            drop(fg);
            drop(host);
            unsafe {
                DestroyWindow(hwnd);
            }
            hwnd = create_hwnd(base_ex_style);
            if hwnd.is_null() {
                return None;
            }
            set_dwm_u32(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(is_dark));
            set_dwm_u32(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
            set_dwm_u32(hwnd, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
            let acrylic = set_dwm_u32(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW);
            (
                acrylic,
                create_menu_d2d(hwnd, menu_w as u32, viewport_h as u32, dpi, fmts),
                None,
                None,
                None,
            )
        }
    } else {
        set_dwm_u32(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(is_dark));
        set_dwm_u32(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        set_dwm_u32(hwnd, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        (
            false,
            create_menu_d2d(hwnd, menu_w as u32, viewport_h as u32, dpi, Some(formats)),
            None,
            None,
            None,
        )
    };

    // Never show a menu HWND that cannot paint. `ShowWindow` below is the only
    // place this pane becomes visible, so destroying here leaves no blank,
    // focus-stealing window behind and lets the modal loop be skipped entirely.
    if !has_renderer(d2d.is_some(), glass_formats.is_some()) {
        unsafe {
            DestroyWindow(hwnd);
        }
        return None;
    }

    let mut pane = Box::new(MenuPane {
        hwnd,
        dpi,
        is_dark,
        acrylic,
        screen_rect: RECT {
            left: x,
            top: y,
            right: x + menu_w,
            bottom: y + viewport_h,
        },
        entries,
        content_h,
        viewport_h,
        scroll_y: 0,
        row_rects,
        hovered: None,
        keyboard_index: None,
        open_submenu_idx: None,
        tracking: false,
        d2d,
        spatial_glass,
        dcomp_fg,
        glass_formats,
        is_submenu,
        border,
        session,
    });
    pane.paint_glass_surface();
    let ptr = (&mut *pane) as *mut MenuPane as isize;
    unsafe {
        set_window_long_ptr(hwnd, GWLP_USERDATA, ptr);
        let flags = SWP_SHOWWINDOW | if is_submenu { SWP_NOACTIVATE } else { 0 };
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, menu_w, viewport_h, flags);
        if !is_submenu {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
            if GetForegroundWindow() != hwnd {
                opentaskbar_core::log::warn(
                    "Context menu could not acquire foreground keyboard focus.",
                );
            }
        }
    }
    Some(pane)
}

pub fn destroy_pane(pane: &mut MenuPane) {
    // Clear the window user data first so any synchronous WM_* dispatched during
    // teardown cannot re-enter with a dangling `MenuPane` pointer.
    set_window_long_ptr(pane.hwnd, GWLP_USERDATA, 0);
    pane.dcomp_fg = None;
    pane.spatial_glass = None;
    pane.glass_formats = None;
    pane.d2d = None;
    unsafe {
        DestroyWindow(pane.hwnd);
    }
}

/// Displays a popup menu anchored to an explicit physical screen point. Unlike
/// [`show_popup_menu_with_anchor`], monitor selection, DPI, work area and popup
/// alignment all come from the same point — the icon that was actually clicked.
pub fn show_popup_menu_at_point(
    owner_hwnd: usize,
    is_dark: bool,
    entries: &[MenuEntry],
    border: BorderStyle,
    anchor: Option<MenuAnchor>,
    point: POINT,
) -> Option<u32> {
    if entries.is_empty() {
        return None;
    }
    let class_name = wide("OpenTaskBarContextMenu");
    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    register_popup_class("OpenTaskBarContextMenu", menu_wnd_proc, hinstance, 0);

    let monitor_point = menu_monitor_point(point, anchor);
    let (work_area, monitor_dpi) =
        crate::ui::flyout::monitor_work_area_at(monitor_point.x, monitor_point.y);
    let dpi = monitor_dpi
        .filter(|scale| scale.is_finite() && *scale > 0.0)
        .unwrap_or_else(|| win32::dpi_scale(owner_hwnd))
        .max(0.5);

    // Without DWrite there is no text to render: refuse before any window is
    // created rather than showing a blank, modal popup.
    let formats = create_menu_formats()?;
    let menu_width_dips = compute_menu_width_dips_with_formats(
        entries,
        MENU_W_DIPS,
        menu_max_width_dips(),
        Some(&formats),
    );
    let (menu_w, content_h, _) = measure_entries(entries, menu_width_dips, dpi);
    let work = ScreenRect {
        left: work_area.left,
        top: work_area.top,
        right: work_area.right,
        bottom: work_area.bottom,
    };
    // Cap the viewport before placement: a menu taller than the monitor must
    // still be placed inside the work area, with its lower rows reachable by
    // scrolling instead of leaving the screen.
    let margin = (8.0 * dpi).round() as i32;
    let menu_h =
        capped_viewport_height_px(content_h, work.bottom.saturating_sub(work.top), margin, dpi);
    let (x, y) = compute_popup_origin(point, menu_w, menu_h, work, dpi, anchor);

    let mut session = Box::new(MenuSession {
        hinstance,
        class_name,
        dpi,
        is_dark,
        border,
        root: std::ptr::null_mut(),
        submenu: None,
        submenu_opened_at: None,
        submenu_parent_rect: None,
        submenu_parent_row: None,
        selected_id: None,
        done: AtomicBool::new(false),
    });
    let session_info = session.info();
    let mut root = create_pane_window(
        session_info,
        entries.to_vec(),
        menu_width_dips,
        menu_h,
        x,
        y,
        false,
        Some(formats),
    )?;
    session.root = (&mut *root) as *mut MenuPane;

    modal_loop(
        || session.done.load(Ordering::Acquire),
        |_| ModalStep::Continue,
    );

    let selected = session.selected_id;
    if let Some(mut sub) = session.submenu.take() {
        destroy_pane(&mut sub);
    }
    destroy_pane(&mut root);
    selected
}

/// Displays a popup menu with an explicit border style and optional dock/bar
/// anchor, at the live cursor position. Source-compatible wrapper: callers that
/// do not own the click path keep compiling; dock right-clicks set an explicit
/// origin via [`with_explicit_menu_origin`] instead.
pub fn show_popup_menu_with_anchor(
    owner_hwnd: usize,
    is_dark: bool,
    entries: &[MenuEntry],
    border: BorderStyle,
    anchor: Option<MenuAnchor>,
) -> Option<u32> {
    let explicit = take_explicit_menu_origin();
    let (point, anchor) = match explicit {
        Some(origin) => (origin.point, origin.anchor.or(anchor)),
        None => {
            let mut pt = POINT { x: 0, y: 0 };
            unsafe {
                GetCursorPos(&mut pt);
            }
            (pt, anchor)
        }
    };
    show_popup_menu_at_point(owner_hwnd, is_dark, entries, border, anchor, point)
}

unsafe extern "system" fn menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return 1;
    }
    let Some(_guard) = MenuWndProcGuard::try_enter(hwnd as usize) else {
        // Re-entrant call on this HWND: fall through to the default procedure.
        // No `&mut` to the pane or session is created here.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let pane_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MenuPane };
    if pane_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // `session.root` aliases the root `MenuPane`, so `&mut *pane_ptr` and
    // `&mut *session_ptr` must never be alive at the same time. Keep raw
    // pointers and create short-lived borrows only inside the match arms;
    // clone any pane data into owned locals before calling into the session
    // (those calls can synchronously re-enter this WndProc).
    let session_ptr = unsafe { (*pane_ptr).session };

    match msg {
        msg if menu_close_action(msg) == MenuCloseAction::EndSession => {
            // End the modal loop rather than default-processing WM_CLOSE (which
            // would destroy one HWND while the session still holds the others).
            if !session_ptr.is_null() {
                unsafe {
                    (*session_ptr).selected_id = None;
                    (*session_ptr).done.store(true, Ordering::Release);
                }
            }
            0
        }
        WM_PAINT => {
            unsafe {
                (&mut *pane_ptr).paint();
            }
            0
        }
        WM_SETCURSOR => {
            let cur = if unsafe { (*pane_ptr).hovered.is_some() } {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            unsafe {
                SetCursor(LoadCursorW(std::ptr::null_mut(), cur));
            }
            1
        }
        WM_MOUSEMOVE => {
            if !unsafe { (*pane_ptr).tracking } {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    TrackMouseEvent(&mut tme);
                    (*pane_ptr).tracking = true;
                }
            }
            let x = (lparam as u32 & 0xffff) as i16 as i32;
            let y = ((lparam as u32 >> 16) & 0xffff) as i16 as i32;
            unsafe {
                if let Some(ref mut glass) = (*pane_ptr).spatial_glass {
                    glass.set_pointer(x as f32, y as f32);
                }
            }
            let next = unsafe {
                let pane = &*pane_ptr;
                hit_row_index(&pane.row_rects, pane.scroll_y, pane.viewport_h, x, y)
            };
            if next != unsafe { (*pane_ptr).hovered } {
                unsafe {
                    (*pane_ptr).hovered = next;
                }
                if !unsafe { (*pane_ptr).is_submenu } && !session_ptr.is_null() {
                    // Clone before touching the session: `open_submenu` borrows
                    // `session.root`, which aliases `pane_ptr` for the root menu.
                    let pane = unsafe { pane_ptr.as_ref() }
                        .expect("menu pane pointer must be valid in its own wndproc");
                    let sub_items: Option<Vec<MenuEntry>> = match next {
                        Some(idx) => match pane.entries.get(idx) {
                            Some(MenuEntry::Submenu { items, .. }) => Some(items.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let row_rect: Option<RECT> =
                        next.and_then(|idx| pane.row_rects.get(idx).copied().flatten());
                    unsafe {
                        let session = &mut *session_ptr;
                        match (next, sub_items, row_rect) {
                            (Some(idx), Some(items), Some(rc)) => {
                                session.open_submenu(idx, items, rc)
                            }
                            // Moved to a different row: that is an explicit
                            // intent change, not a transition into the submenu.
                            (Some(_), _, _) => session.close_submenu(),
                            // No hovered row: this is the padding gap between
                            // the parent row and the submenu edge. The grace
                            // policy below decides whether to keep it open.
                            (None, _, _) => {}
                        }
                    }
                }
                unsafe {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            // `hovered` stays `None` while the pointer crosses the padding strip
            // on its way to the submenu, so a hover-change-only check would
            // destroy the submenu too early. Re-evaluate every move instead.
            if !unsafe { (*pane_ptr).is_submenu } && !session_ptr.is_null() {
                let origin = unsafe { ((*pane_ptr).screen_rect.left, (*pane_ptr).screen_rect.top) };
                unsafe {
                    (*session_ptr).refresh_submenu_hover(Some((x + origin.0, y + origin.1)));
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            unsafe {
                (*pane_ptr).tracking = false;
                if let Some(ref mut glass) = (*pane_ptr).spatial_glass {
                    glass.clear_pointer();
                }
                if (*pane_ptr).hovered.take().is_some() {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            if !session_ptr.is_null() {
                let mut pt = POINT { x: 0, y: 0 };
                let pointer = unsafe { GetCursorPos(&mut pt) != 0 }.then_some((pt.x, pt.y));
                // Leaving the parent pane is normal when the pointer enters the
                // submenu; the pure policy keeps it alive if the pointer is on
                // the submenu (or still on its parent row during the grace).
                unsafe {
                    (*session_ptr).refresh_submenu_hover(pointer);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam as u32 & 0xffff) as i16 as i32;
            let y = ((lparam as u32 >> 16) & 0xffff) as i16 as i32;
            let idx = unsafe {
                let pane = &*pane_ptr;
                hit_row_index(&pane.row_rects, pane.scroll_y, pane.viewport_h, x, y)
            };
            if let Some(idx) = idx {
                enum ClickAction {
                    Select(u32),
                    Submenu(Vec<MenuEntry>, RECT),
                }
                let action = unsafe {
                    match &(&(*pane_ptr).entries)[idx] {
                        MenuEntry::Item { id, .. } => Some(ClickAction::Select(*id)),
                        MenuEntry::Submenu { items, .. } if !(*pane_ptr).is_submenu => {
                            (&(*pane_ptr).row_rects)[idx]
                                .map(|rc| ClickAction::Submenu(items.clone(), rc))
                        }
                        _ => None,
                    }
                };
                if !session_ptr.is_null() {
                    unsafe {
                        let session = &mut *session_ptr;
                        match action {
                            Some(ClickAction::Select(id)) => {
                                session.selected_id = Some(id);
                                session.done.store(true, Ordering::Release);
                            }
                            Some(ClickAction::Submenu(items, rc)) => {
                                session.open_submenu(idx, items, rc);
                            }
                            None => {}
                        }
                    }
                }
            } else if !session_ptr.is_null() {
                unsafe {
                    (*session_ptr).done.store(true, Ordering::Release);
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            // Wheel scrolling over a capped menu reveals the rows below the
            // viewport (including the final Exit command).
            let mut cursor = POINT { x: 0, y: 0 };
            if unsafe { GetCursorPos(&mut cursor) } == 0 || session_ptr.is_null() {
                return 0;
            }
            let (target_ptr, is_submenu) = unsafe {
                let session = &mut *session_ptr;
                let root = session.root;
                if root.is_null() {
                    return 0;
                }
                let root_rect = (*root).screen_rect;
                let submenu_rect = session.submenu.as_ref().map(|pane| pane.screen_rect);
                match menu_wheel_target((cursor.x, cursor.y), root_rect, submenu_rect) {
                    Some(MenuWheelTarget::Root) => (root, false),
                    Some(MenuWheelTarget::Submenu) => (
                        session
                            .submenu
                            .as_mut()
                            .map_or(std::ptr::null_mut(), |pane| &mut **pane as *mut MenuPane),
                        true,
                    ),
                    None => return 0,
                }
            };
            if target_ptr.is_null() {
                return 0;
            }
            let (_, _, row_h_px, _) = snapped_metrics_px(unsafe { (*target_ptr).dpi });
            let max_scroll = unsafe { (*target_ptr).content_h - (*target_ptr).viewport_h }.max(0);
            if max_scroll > 0 {
                let delta = ((wparam >> 16) & 0xffff) as i16;
                let step = wheel_scroll_delta_px(delta, row_h_px);
                let next = unsafe {
                    clamp_scroll_y(
                        (*target_ptr).scroll_y.saturating_add(step),
                        (*target_ptr).content_h,
                        (*target_ptr).viewport_h,
                    )
                };
                if next != unsafe { (*target_ptr).scroll_y } {
                    unsafe {
                        (*target_ptr).scroll_y = next;
                        (*target_ptr).hovered = None;
                    }
                    if submenu_should_close_on_scroll(is_submenu, true) {
                        unsafe {
                            (*session_ptr).close_submenu();
                        }
                    }
                    unsafe {
                        InvalidateRect((*target_ptr).hwnd, std::ptr::null(), 0);
                    }
                }
            }
            0
        }
        WM_KEYDOWN => {
            let action = menu_key_action(msg, wparam);
            if action == MenuKeyAction::Other {
                return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            }
            // Snapshot pane data before touching the session: `open_submenu` /
            // `close_submenu` can synchronously re-enter this WndProc, so no
            // borrow of `pane_ptr` may be alive across those calls.
            let is_submenu = unsafe { (*pane_ptr).is_submenu };
            let entries = unsafe { (&*pane_ptr).entries.clone() };
            let cursor = unsafe { (*pane_ptr).keyboard_index.or((*pane_ptr).hovered) };
            let submenu_open =
                !session_ptr.is_null() && unsafe { (*session_ptr).submenu.is_some() };
            let mut invalidate = false;

            match action {
                MenuKeyAction::Escape => {
                    if !session_ptr.is_null() {
                        unsafe {
                            let session = &mut *session_ptr;
                            if session.submenu.is_some() {
                                // First Escape closes the submenu, second ends the menu.
                                session.close_submenu();
                            } else {
                                session.selected_id = None;
                                session.done.store(true, Ordering::Release);
                            }
                        }
                        invalidate = true;
                    }
                }
                MenuKeyAction::Up
                | MenuKeyAction::Down
                | MenuKeyAction::PageUp
                | MenuKeyAction::PageDown
                | MenuKeyAction::Home
                | MenuKeyAction::End => {
                    let (_, _, row_h_px, _) = snapped_metrics_px(unsafe { (*pane_ptr).dpi });
                    let page_rows =
                        ((unsafe { (*pane_ptr).viewport_h }).max(1) / row_h_px.max(1)).max(1);
                    let next = menu_keyboard_target(&entries, cursor, action, page_rows as usize);
                    let pad_y = (PAD_Y_DIPS * (unsafe { (*pane_ptr).dpi }).max(0.5)).round() as i32;
                    if let Some(next) = next
                        && let Some(rc) =
                            unsafe { (&*pane_ptr).row_rects.get(next).copied().flatten() }
                    {
                        let scrolled = scroll_y_for_row(
                            &rc,
                            unsafe { (*pane_ptr).scroll_y },
                            unsafe { (*pane_ptr).viewport_h },
                            pad_y,
                        );
                        let scrolled =
                            clamp_scroll_y(scrolled, unsafe { (*pane_ptr).content_h }, unsafe {
                                (*pane_ptr).viewport_h
                            });
                        if scrolled != unsafe { (*pane_ptr).scroll_y } {
                            unsafe {
                                (*pane_ptr).scroll_y = scrolled;
                            }
                        }
                    }
                    unsafe {
                        (*pane_ptr).keyboard_index = next;
                    }
                    // Moving the highlight is explicit intent: abandon any open submenu.
                    if !session_ptr.is_null() && submenu_open {
                        unsafe {
                            (*session_ptr).close_submenu();
                        }
                    }
                    invalidate = true;
                }
                MenuKeyAction::Left => {
                    if !session_ptr.is_null() && submenu_open {
                        unsafe {
                            (*session_ptr).close_submenu();
                        }
                        invalidate = true;
                    }
                }
                MenuKeyAction::Right => {
                    if !session_ptr.is_null()
                        && !is_submenu
                        && let Some(idx) = cursor
                        && let Some(MenuEntry::Submenu { items, .. }) = entries.get(idx)
                        && let Some(rect) =
                            unsafe { (&*pane_ptr).row_rects.get(idx).copied().flatten() }
                    {
                        let items = items.clone();
                        unsafe {
                            (*session_ptr).open_submenu(idx, items, rect);
                        }
                        invalidate = true;
                    }
                }
                MenuKeyAction::Confirm => {
                    if let Some(idx) = cursor {
                        match entries.get(idx) {
                            Some(MenuEntry::Item { id, .. }) if !session_ptr.is_null() => unsafe {
                                (*session_ptr).selected_id = Some(*id);
                                (*session_ptr).done.store(true, Ordering::Release);
                            },
                            Some(MenuEntry::Submenu { items, .. }) if !is_submenu => {
                                if let Some(rect) =
                                    unsafe { (&*pane_ptr).row_rects.get(idx).copied().flatten() }
                                {
                                    let items = items.clone();
                                    if !session_ptr.is_null() {
                                        unsafe {
                                            (*session_ptr).open_submenu(idx, items, rect);
                                        }
                                        invalidate = true;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                MenuKeyAction::Other => unreachable!("classified as Other above"),
            }
            if invalidate {
                unsafe {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_ACTIVATE if (wparam & 0xffff) == 0 && unsafe { !(*pane_ptr).is_submenu } => {
            let other = lparam as HWND;
            if !session_ptr.is_null() {
                let is_own_sub = unsafe {
                    (*session_ptr)
                        .submenu
                        .as_ref()
                        .is_some_and(|sub| sub.hwnd == other)
                };
                if !is_own_sub && !screen_capture_keeps_menu_open(other) {
                    unsafe {
                        (*session_ptr).done.store(true, Ordering::Release);
                    }
                }
            }
            0
        }
        WM_KILLFOCUS if unsafe { !(*pane_ptr).is_submenu } => {
            let other = wparam as HWND;
            if !session_ptr.is_null() {
                let is_own_sub = unsafe {
                    (*session_ptr)
                        .submenu
                        .as_ref()
                        .is_some_and(|sub| sub.hwnd == other)
                };
                if !is_own_sub && !screen_capture_keeps_menu_open(other) {
                    unsafe {
                        (*session_ptr).done.store(true, Ordering::Release);
                    }
                }
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
