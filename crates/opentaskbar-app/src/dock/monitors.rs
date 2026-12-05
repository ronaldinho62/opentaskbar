// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or)]
use crate::dock::*;

pub fn monitor_matches_target(monitor: &MonitorInfo, target: &str) -> bool {
    let target_trimmed = target.trim();
    if target_trimmed.is_empty() {
        return false;
    }
    let label = monitor.display_label();
    if monitor.device_name.eq_ignore_ascii_case(target_trimmed)
        || label.eq_ignore_ascii_case(target_trimmed)
    {
        return true;
    }
    let target_short = strip_display_prefix(target_trimmed);
    !target_short.is_empty()
        && (strip_display_prefix(&monitor.device_name).eq_ignore_ascii_case(target_short)
            || label.eq_ignore_ascii_case(target_short))
}

/// Resolves the index of the user's chosen main dock monitor in `all_monitors`.
/// Falls back to the Windows primary display, then index 0.
pub fn main_dock_monitor_index(
    all_monitors: &[MonitorInfo],
    settings: &DockSettings,
) -> Option<usize> {
    if all_monitors.is_empty() {
        return None;
    }
    Some(
        settings
            .target_display
            .as_deref()
            .filter(|target| !target.trim().is_empty())
            .and_then(|target| {
                all_monitors
                    .iter()
                    .position(|monitor| monitor_matches_target(monitor, target))
            })
            .or_else(|| all_monitors.iter().position(|monitor| monitor.is_primary))
            .unwrap_or(0),
    )
}

/// Resolves which monitors host dock windows and marks which one is the main dock.
///
/// The main dock is always placed FIRST in the returned vector so `created.first()`
/// and the global hotkey owner always correspond to the user's chosen main display.
/// When `show_on_all_monitors` is `false`, only the main dock monitor is returned even
/// if a saved `mirror_main_dock` preference is `true`.
pub fn resolve_dock_monitors(
    all_monitors: &[MonitorInfo],
    settings: &DockSettings,
) -> Vec<(MonitorInfo, bool)> {
    let Some(main_idx) = main_dock_monitor_index(all_monitors, settings) else {
        return Vec::new();
    };

    if settings.show_on_all_monitors {
        let mut resolved = Vec::with_capacity(all_monitors.len());
        resolved.push((all_monitors[main_idx].clone(), true));
        for (idx, monitor) in all_monitors.iter().enumerate() {
            if idx != main_idx {
                resolved.push((monitor.clone(), false));
            }
        }
        resolved
    } else {
        vec![(all_monitors[main_idx].clone(), true)]
    }
}

/// Smallest factor a secondary dock is scaled by to fit the main dock's layout.
const MIN_SECONDARY_DOCK_FIT: f32 = 0.6;

/// DIP scale for a secondary dock that mirrors a main dock spanning
/// `main_extent_dips` along the dock edge. A secondary monitor offering fewer
/// DIPs (for example 1080p at 100 % beside 4K at 125 %) draws the same layout
/// proportionally smaller instead of cramming and truncating it; a monitor
/// with room keeps its native scale.
pub fn fitted_secondary_dpi(main_extent_dips: f32, monitor: &MonitorInfo, vertical: bool) -> f32 {
    let dpi = monitor.dpi_scale;
    if !main_extent_dips.is_finite() || main_extent_dips <= 0.0 || !dpi.is_finite() || dpi <= 0.0 {
        return dpi;
    }
    let extent_px = if vertical {
        monitor.height()
    } else {
        monitor.width()
    } as f32;
    let fit = (extent_px / dpi / main_extent_dips).clamp(MIN_SECONDARY_DOCK_FIT, 1.0);
    dpi * fit
}

pub fn monitor_topology_changed(prev: &DockSettings, next: &DockSettings) -> bool {
    prev.target_display != next.target_display
        || prev.show_on_all_monitors != next.show_on_all_monitors
        || prev.mirror_main_dock != next.mirror_main_dock
}

/// One dock window's shell-button rect, in physical screen coordinates. The
/// `FlyoutKind` tag keeps Start/Search/ControlCenter anchors independent: each
/// native flyout owns its own generation and its own per-monitor selection.
pub type AnchorEntry = (usize, FlyoutKind, (i32, i32, i32, i32));

/// Physical rects of every dock's shell buttons, keyed by (dock HWND, kind).
/// `on_opened` (WS-B) runs on the WinEvent thread, so the registry is shared
/// rather than thread-local; the primary dock is registered first.
pub static SHELL_BUTTON_ANCHORS: Mutex<Vec<AnchorEntry>> = Mutex::new(Vec::new());
/// Gate shared with the global low-level keyboard hook, which has no `DockState`.
pub static WIN_KEY_REVEAL_GATE: AtomicBool = AtomicBool::new(true);
/// A Start-button toggle is ignored within this window to stop a double click
/// (or a cloak + pointer-up race) from opening and immediately closing Start.
pub const START_TOGGLE_DEBOUNCE: Duration = Duration::from_millis(300);

pub fn anchor_is_valid(anchor: (i32, i32, i32, i32)) -> bool {
    anchor.2 > anchor.0 && anchor.3 > anchor.1
}

/// Hover must agree with the island's case-insensitive flyout lookup: legacy
/// ids (`Clock`, `AiUsageClaude`, `CUSTOM:Usd-Try`) are valid settings keys but
/// the registry's `widget_has_flyout` lookup is case-sensitive.
pub fn widget_has_flyout_ci(id: &str) -> bool {
    let canonical = registry::canonical_widget_id(id);
    widgets::widget_has_flyout(canonical)
        || registry::widget_descriptor(canonical).is_some_and(|widget| widget.has_flyout)
        || widgets::widget_has_flyout(&id.to_ascii_lowercase())
}

pub fn first_valid_anchor(anchors: &[AnchorEntry], kind: FlyoutKind) -> (i32, i32, i32, i32) {
    anchors
        .iter()
        .find_map(|(_, k, rect)| (*k == kind && anchor_is_valid(*rect)).then_some(*rect))
        .unwrap_or((0, 0, 0, 0))
}

/// Picks the button rect of the dock on the monitor hosting `hwnd`, for one
/// specific flyout kind. `monitor_of` returns 0 for an invalid handle, which
/// falls back to the first valid dock of that kind. Kept pure so multi-monitor
/// and per-kind selection are unit testable.
pub fn select_anchor_for(
    anchors: &[AnchorEntry],
    kind: FlyoutKind,
    hwnd: usize,
    monitor_of: impl Fn(usize) -> usize,
) -> (i32, i32, i32, i32) {
    pick_anchor_for_monitor(anchors, kind, hwnd, monitor_of).1
}

/// Same selection as [`select_anchor_for`], also reporting the dock HWND that
/// supplied the rect (0 for the first-valid fallback). Needed to attribute
/// monitor-only Start opens to a real dock owner.
fn pick_anchor_for_monitor(
    anchors: &[AnchorEntry],
    kind: FlyoutKind,
    hwnd: usize,
    monitor_of: impl Fn(usize) -> usize,
) -> (usize, (i32, i32, i32, i32)) {
    let fallback = anchors
        .iter()
        .find(|(_, k, rect)| *k == kind && anchor_is_valid(*rect))
        .map_or((0, (0, 0, 0, 0)), |(owner, _, rect)| (*owner, *rect));
    if hwnd == 0 {
        return fallback;
    }
    let target = monitor_of(hwnd);
    if target == 0 {
        return fallback;
    }
    anchors
        .iter()
        .find(|(dock_hwnd, k, rect)| {
            *k == kind && anchor_is_valid(*rect) && monitor_of(*dock_hwnd) == target
        })
        .map_or(fallback, |(owner, _, rect)| (*owner, *rect))
}

/// Resolves the Start dock owner when the press did not name one (the Windows
/// key path): the dock on the monitor where the Start window opened, so a
/// multi-monitor setup never anchors to the first-inserted dock. Falls back to
/// the deterministic first-valid rect only when that monitor hosts no dock.
/// Pure so the selection is unit testable.
#[must_use]
pub fn select_start_owner_for(
    anchors: &[AnchorEntry],
    flyout_hwnd: usize,
    monitor_of: impl Fn(usize) -> usize,
) -> (usize, (i32, i32, i32, i32)) {
    pick_anchor_for_monitor(anchors, FlyoutKind::Start, flyout_hwnd, monitor_of)
}

/// Per-monitor variant used by the flyout callbacks: a global single anchor
/// puts the flyout on the wrong screen when docks exist on several monitors.
/// `hwnd == 0` (unknown flyout HWND) falls back to the first valid dock.
pub fn shell_button_anchor_for(hwnd: usize, kind: FlyoutKind) -> (i32, i32, i32, i32) {
    let Ok(anchors) = SHELL_BUTTON_ANCHORS.lock() else {
        return (0, 0, 0, 0);
    };
    let monitor_of = |handle: usize| -> usize {
        if handle == 0 {
            return 0;
        }
        // SAFETY: monitor queries tolerate stale handles and return NULL.
        unsafe { MonitorFromWindow(handle as HWND, MONITOR_DEFAULTTONEAREST) as usize }
    };
    select_anchor_for(&anchors, kind, hwnd, monitor_of)
}

/// Picks the anchor for a flyout opened by a *known* dock. When the clicked
/// dock has a valid rect, that rect wins outright; a monitor match on the
/// flyout HWND is only a fallback. Pure so multi-monitor and per-kind choices
/// stay unit testable.
#[must_use]
pub fn select_anchor_for_owner(
    anchors: &[AnchorEntry],
    kind: FlyoutKind,
    owner_hwnd: usize,
    flyout_hwnd: usize,
    monitor_of: impl Fn(usize) -> usize,
) -> (i32, i32, i32, i32) {
    if owner_hwnd != 0 {
        let owned = anchors
            .iter()
            .find(|(dock_hwnd, k, rect)| {
                *dock_hwnd == owner_hwnd && *k == kind && anchor_is_valid(*rect)
            })
            .map(|(_, _, rect)| *rect);
        if let Some(rect) = owned {
            return rect;
        }
    }
    select_anchor_for(anchors, kind, flyout_hwnd, monitor_of)
}

/// Start lookup used by `on_opened`. When the click named a dock, that dock's
/// rect wins. Otherwise (Windows-key open, or a press-time anchor for one of
/// the docks) the anchor comes from the dock on the monitor where the Start
/// window opened, falling back to the first-valid dock only when no dock sits
/// on that monitor - never to an arbitrary monitor.
pub fn start_button_anchor_for_dock(flyout_hwnd: usize, dock_hwnd: usize) -> (i32, i32, i32, i32) {
    let Ok(anchors) = SHELL_BUTTON_ANCHORS.lock() else {
        return (0, 0, 0, 0);
    };
    let monitor_of = |handle: usize| -> usize {
        if handle == 0 {
            return 0;
        }
        // SAFETY: monitor queries tolerate stale handles and return NULL.
        unsafe { MonitorFromWindow(handle as HWND, MONITOR_DEFAULTTONEAREST) as usize }
    };
    let selected = select_anchor_for_owner(
        &anchors,
        FlyoutKind::Start,
        dock_hwnd,
        flyout_hwnd,
        monitor_of,
    );
    // The rect captured at press wins whenever it is valid, even if the
    // registry refresh has not landed yet on the WinEvent thread.
    let (owner, clicked) = crate::platform::start_menu_state::pressed_start_anchor();
    let owner_matches = if dock_hwnd != 0 {
        owner == dock_hwnd
    } else {
        // A press-time rect without a named dock must still belong to the dock
        // this call resolved, so one monitor's button can never anchor another.
        owner != 0 && owner == select_start_owner_for(&anchors, flyout_hwnd, monitor_of).0
    };
    if owner_matches {
        crate::platform::start_menu_state::choose_start_anchor(clicked, selected)
    } else {
        selected
    }
}

/// Back-compatible per-monitor Start lookup used by `on_opened`.
pub fn start_button_anchor_for(hwnd: usize) -> (i32, i32, i32, i32) {
    shell_button_anchor_for(hwnd, FlyoutKind::Start)
}

/// Drops every anchor published by `destroyed`, so a dock that was destroyed
/// (monitor hot-unplug, settings reload) cannot keep supplying a stale Start
/// rect to a later `on_opened` selection.
pub fn retain_dock(anchors: &mut Vec<AnchorEntry>, destroyed: usize) {
    anchors.retain(|(owner, _, _)| *owner != destroyed);
}

pub fn publish_shell_button_anchor(hwnd: usize, kind: FlyoutKind, anchor: (i32, i32, i32, i32)) {
    if let Ok(mut anchors) = SHELL_BUTTON_ANCHORS.lock() {
        if let Some(entry) = anchors
            .iter_mut()
            .find(|(owner, k, _)| *owner == hwnd && *k == kind)
        {
            entry.2 = anchor;
        } else {
            anchors.push((hwnd, kind, anchor));
        }
    }
}

/// Wire codes used by `WM_APP_SHELL_FLYOUT`: stable, distinct per kind, and
/// deliberately small so the message payload stays obvious at every call site.
pub fn flyout_code(kind: FlyoutKind) -> usize {
    match kind {
        FlyoutKind::Start => 0,
        FlyoutKind::Search => 1,
        FlyoutKind::ControlCenter => 2,
    }
}

pub fn flyout_kind_from_code(code: usize) -> FlyoutKind {
    match code {
        1 => FlyoutKind::Search,
        2 => FlyoutKind::ControlCenter,
        _ => FlyoutKind::Start,
    }
}
