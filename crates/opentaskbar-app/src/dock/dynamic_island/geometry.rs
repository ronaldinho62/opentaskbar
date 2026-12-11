// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::borrow_as_ptr)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(
    clippy::cast_lossless,
    clippy::duration_suboptimal_units,
    clippy::fn_params_excessive_bools
)]
use crate::dock::dynamic_island::*;

pub const COMPACT_HEIGHT_DIPS: f32 = island_geo::COMPACT_HEIGHT_DIPS;
pub const EXPANDED_HEIGHT_DIPS: f32 = island_geo::EXPANDED_HEIGHT_DIPS;
pub const MAX_WIDTH_DIPS: f32 = island_geo::MAX_WIDTH_DIPS;
/// Chip height when the header has no page dots (single page).
pub const CHIP_H_DIPS: f32 = 38.0;
/// Chip height when the bottom of the header carries the page dots.
pub const PAGED_CHIP_H_DIPS: f32 = 34.0;
/// Minimum width used for monitor width limits and the edge-reveal target.
pub const MIN_COMPACT_WIDTH_DIPS: f32 = 150.0;
/// Full-size details width and upper bound for the compact header.
pub const FIXED_WIDTH_DIPS: f32 = 440.0;
/// Tighter expanded height for the unified Media card (header chip is hidden).
pub const MEDIA_EXPANDED_HEIGHT_DIPS: f32 = 208.0;
/// Expanded height for the Clock + monthly mini-calendar card (header chip is hidden).
pub const CLOCK_EXPANDED_HEIGHT_DIPS: f32 = 220.0;
/// Expanded height for the Weather + 3-day thermal forecast card (header chip is hidden).
pub const WEATHER_EXPANDED_HEIGHT_DIPS: f32 = 222.0;
/// Pinned header and content viewport from the constrained Notch reference.
pub const NOTCH_STATS_HEADER_DIPS: f32 = 44.0;
pub const NOTCH_STATS_EXPANDED_HEIGHT_DIPS: f32 = 226.0;
pub const NOTCH_STATS_WHEEL_STEP_DIPS: f32 = 48.0;
/// Compact top control bar height (pin + collapse chevron) while a unified card is expanded.
pub const MEDIA_EXPANDED_HEADER_DIPS: f32 = 34.0;
/// Bottom inset for the expanded detail card when page dots sit at the capsule bottom.
pub const DETAILS_BOTTOM_WITH_DOTS_DIPS: f32 = 20.0;
/// Horizontal space between two packed Strip widgets (the hairline sits in its middle).
pub const STRIP_GAP_DIPS: f32 = 13.0;
/// Absolute Strip pill cap and its share of the monitor width.
pub const STRIP_MAX_WIDTH_DIPS: f32 = 760.0;
pub const STRIP_MONITOR_FRACTION: f32 = 0.72;
/// `Floating` style: gap between the monitor top and the capsule, plus the transparent
/// margin that gives the glass drop shadow room instead of a DWM-clipped box.
pub const FLOATING_GAP_DIPS: f32 = 8.0;
pub const FLOATING_MARGIN_DIPS: f32 = 12.0;
pub const FLOATING_EXPANDED_RADIUS_DIPS: f32 = 24.0;
/// Symmetric header geometry.
pub const HEADER_PAD_X_DIPS: f32 = 10.0;
pub const NAV_BUTTON_DIPS: f32 = 28.0;
pub const EXPAND_BUTTON_DIPS: f32 = 24.0;
pub const CONTROL_GAP_DIPS: f32 = 4.0;
pub const DOT_DIPS: f32 = 6.0;
pub const ACTIVE_DOT_W_DIPS: f32 = 14.0;
pub const DOT_GAP_DIPS: f32 = 5.0;
pub const MAX_VISIBLE_DOTS: usize = 9;
pub const SLIDE_DURATION_SECS: f32 = 0.190;
/// Gap between the island's bottom edge and a flyout opened below it
/// (`FlyoutEdge::Top` opens downward directly from the anchor).
pub const FLYOUT_GAP_DIPS: f32 = 8.0;
/// `EnumWindows`-based fullscreen detection runs at most once per this interval.
pub const FULLSCREEN_SCAN_INTERVAL: Duration = Duration::from_millis(1000);
/// Trackpads emit bursts of horizontal wheel notches; one page per burst.
pub const WHEEL_PAGE_DEBOUNCE: Duration = Duration::from_millis(220);
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;
pub const MK_SHIFT: usize = 0x0004;
/// `WH_MOUSE_LL` wheel route for island windows (posted by `dock::mouse_wheel_hook`
/// with the same payload as the dock's own route), so wheel input reaches the
/// `WS_EX_NOACTIVATE` island even when "scroll inactive windows" is off.
pub const WM_APP_ISLAND_WHEEL_ROUTE: u32 =
    windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 0x20;

pub const TIMER_VISIBILITY: usize = 1;
/// 1 s tick, armed only while the visible page is time-sensitive (seconds clock,
/// running stopwatch/countdown/focus) or the detail card is expanded. Everything
/// else follows the dock's own 2 s widget tick through `DynamicIslandManager::tick`.
pub const TIMER_WIDGETS: usize = 2;
pub const TIMER_ANIM: usize = 3;
pub const TIMER_HIDE_ANIM: usize = 4;
/// One-shot: expires the active HUD / notification overlay.
pub const TIMER_OVERLAY: usize = 5;
/// One-shot: hover-to-expand delay (`DynamicIslandHoverDelayMs`).
pub const TIMER_HOVER_EXPAND: usize = 6;
/// One-shot: auto-collapse after the pointer left (`DynamicIslandAutoCloseSecs`).
pub const TIMER_AUTO_CLOSE: usize = 7;
/// 15 Hz waveform, armed only while a visible waveform slot has a playing session.
pub const TIMER_WAVEFORM: usize = 8;
/// Short "gulp" bounce after files were dropped on the island.
pub const TIMER_GULP: usize = 9;
/// Advances both the entrance fade and the expand/collapse morph.
pub const TIMER_TRANSITION: usize = 10;
/// ~30 Hz atmospheric particle/sky layer for Weather & Clock when visible and animated.
pub const TIMER_ATMOSPHERE: usize = 11;

pub const WAVEFORM_INTERVAL_MS: u32 = 66;
pub const ATMOSPHERE_INTERVAL_MS: u32 = 33;
/// Minimal (slim resting) capsule geometry.
pub const MINIMAL_HEIGHT_DIPS: f32 = 30.0;
pub const MINIMAL_MIN_WIDTH_DIPS: f32 = 120.0;
pub const MINIMAL_MAX_WIDTH_DIPS: f32 = 340.0;
/// Overlay capsule sizes `(width, height)` in DIPs.
pub const HUD_OVERLAY_SIZE: (f32, f32) = (320.0, 50.0);
pub const NOTIFICATION_OVERLAY_SIZE: (f32, f32) = (380.0, 66.0);
/// `Closed` idle mode: a pointer this close to the monitor top reveals the island.
pub const EDGE_REVEAL_DIPS: f32 = 6.0;
/// The owner island polls HUD / notifications / privacy at most this often.
pub const SERVICES_POLL_INTERVAL: Duration = Duration::from_millis(250);
/// Auto-hide close delay once the pointer leaves the island (matches dock `AUTOHIDE_DELAY_MS`).
pub const AUTO_HIDE_CLOSE_MS: u32 = 400;
/// Collapse delay for an unexpanded hover-reveal in Minimal/Closed idle mode.
pub const REVEAL_CLOSE_MS: u32 = 600;

/// Computes how long to wait after pointer exit before collapsing `expanded` / `revealed`.
pub fn compute_auto_close_delay_ms(
    pinned: bool,
    flyout_open: bool,
    auto_hide: bool,
    revealed: bool,
    expanded: bool,
    auto_close_secs: u32,
) -> Option<u32> {
    if pinned || flyout_open || (!revealed && !expanded) {
        return None;
    }
    if auto_hide {
        return Some(AUTO_HIDE_CLOSE_MS);
    }
    if !expanded {
        return Some(REVEAL_CLOSE_MS);
    }
    if auto_close_secs == 0 {
        revealed.then_some(REVEAL_CLOSE_MS)
    } else {
        Some(auto_close_secs.saturating_mul(1000))
    }
}
/// An expiring overlay under the pointer is checked again after this delay.
pub const OVERLAY_HOVER_RECHECK_MS: u32 = 800;
pub const GULP_DURATION_SECS: f32 = 0.32;
pub const GULP_SCALE: f32 = 0.08;
pub const MORPH_DURATION_SECS: f32 = 0.20;
pub const CLOSE_AFTER_MORPH_MS: u32 = (MORPH_DURATION_SECS * 1000.0) as u32 + 24;
/// Lower-priority overlays waiting behind the active one.
pub const MAX_QUEUED_OVERLAYS: usize = 4;
pub const WM_DROPFILES: u32 = 0x0233;
/// Manager key of the single follow-mouse island (never a device name).
pub const FOLLOW_MOUSE_KEY: &str = "*follow-mouse";

/// The island's default order is the registry's catalog order, not a second
/// hand-maintained list: adding a catalog widget makes it appear automatically.
pub const fn catalog_widget_count() -> usize {
    let mut count = 0;
    let mut i = 0;
    while i < registry::BUILTINS.len() {
        if registry::BUILTINS[i].catalog {
            count += 1;
        }
        i += 1;
    }
    count
}

pub const fn build_default_widget_order() -> [&'static str; catalog_widget_count()] {
    let mut order = [""; catalog_widget_count()];
    let mut i = 0;
    let mut j = 0;
    while i < registry::BUILTINS.len() {
        if registry::BUILTINS[i].catalog {
            order[j] = registry::BUILTINS[i].id;
            j += 1;
        }
        i += 1;
    }
    order
}

pub const DEFAULT_WIDGET_ORDER_ARRAY: [&str; catalog_widget_count()] = build_default_widget_order();
pub const DEFAULT_WIDGET_ORDER: &[&str] = &DEFAULT_WIDGET_ORDER_ARRAY;

use opentaskbar_core::wide;

pub fn loword_i16(v: isize) -> f32 {
    (v as u32 & 0xffff) as i16 as f32
}

pub fn hiword_i16(v: isize) -> f32 {
    ((v as u32 >> 16) & 0xffff) as i16 as f32
}

/// Island-local rectangle in DIPs: `(left, top, right, bottom)`.
pub type DipRect = (f32, f32, f32, f32);

pub fn rect_contains(rect: DipRect, x: f32, y: f32) -> bool {
    (rect.0..=rect.2).contains(&x) && (rect.1..=rect.3).contains(&y)
}

/// Returns `true` while any dock or Dynamic Island modal flyout is pumping a
/// nested Win32 message loop on this UI thread.
pub fn is_modal_flyout_active() -> bool {
    MODAL_FLYOUT_DEPTH.with(std::cell::Cell::get) > 0
}

/// RAII guard that tracks active modal flyouts on the UI thread so timers and
/// cross-window callbacks never alias `&mut WidgetRuntime` or `&mut DynamicIslandWindow`.
pub struct ModalFlyoutGuard {
    pub(crate) _private: (),
}

impl ModalFlyoutGuard {
    pub(crate) fn enter() -> Self {
        MODAL_FLYOUT_DEPTH.with(|depth| depth.set(depth.get().saturating_add(1)));
        Self { _private: () }
    }
}

impl Drop for ModalFlyoutGuard {
    fn drop(&mut self) {
        MODAL_FLYOUT_DEPTH.with(|depth| {
            let next = depth.get().saturating_sub(1);
            depth.set(next);
            // The outermost guard released: every modal flyout on this UI thread
            // just closed. Drop the flyout's transient cover bitmaps and give back
            // its D2D/DComp/GDI working-set pages (throttled, so nested or bursty
            // closes cannot trim-thrash).
            if next == 0 {
                crate::design::d2d::release_transient_covers();
                crate::dock::maybe_trim_working_set();
            }
        });
    }
}

/// RAII re-entrancy guard for `island_wnd_proc` (mirrors `DockWndProcGuard`).
pub struct IslandWndProcGuard {
    pub(crate) _private: (),
}

impl IslandWndProcGuard {
    pub(crate) fn try_enter() -> Option<Self> {
        IN_ISLAND_WNDPROC.with(|active| {
            if active.replace(true) {
                None
            } else {
                Some(Self { _private: () })
            }
        })
    }
}

impl Drop for IslandWndProcGuard {
    fn drop(&mut self) {
        IN_ISLAND_WNDPROC.with(|active| active.set(false));
    }
}

/// Re-bases a slide offset across a viewport width change so `prev_page` starts
/// at the same visual drag delta (`0.0` when resting) in the new viewport metric.
pub fn rebase_slide_offset(
    slide_offset_px: f32,
    prev_page: usize,
    prev_vp_px: f32,
    new_vp_px: f32,
) -> f32 {
    let drag_delta = slide_offset_px + (prev_page as f32) * prev_vp_px;
    -(prev_page as f32) * new_vp_px + drag_delta
}

/// Non-owning handle to the dock's single `WidgetRuntime`.
///
/// The dock keeps its runtime in a `Box` (stable heap address) for as long as its
/// `DynamicIslandManager` lives and drops the manager first; dock and islands run on the
/// same UI thread. Re-entrant modal flyout loops are guarded by `ModalFlyoutGuard` and
/// `IslandWndProcGuard` so no timer or callback aliases `&mut WidgetRuntime` while a
/// flyout holds it.
#[derive(Clone, Copy)]
pub struct SharedRuntime(pub std::ptr::NonNull<WidgetRuntime>);

impl SharedRuntime {
    /// # Safety
    /// `runtime` must stay at the same address and outlive every island that receives
    /// this handle, and must only be used from the thread that owns those windows.
    pub unsafe fn new(runtime: &mut WidgetRuntime) -> Self {
        Self(std::ptr::NonNull::from(runtime))
    }

    pub(crate) fn get(&mut self) -> &mut WidgetRuntime {
        // SAFETY: guaranteed by the `SharedRuntime::new` contract (single UI thread,
        // runtime outlives the islands).
        unsafe { self.0.as_mut() }
    }
}

/// Saved island position: offset of the capsule's top-left from its monitor's
/// top-left, in DIPs. DIPs keep the drop position stable when the monitor DPI
/// changes; the monitor itself is stored alongside this in settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandPositionOffset {
    pub dx_dips: f32,
    pub dy_dips: f32,
}

impl IslandPositionOffset {
    pub fn new(dx_dips: f32, dy_dips: f32) -> Self {
        Self { dx_dips, dy_dips }
    }

    pub fn is_finite(self) -> bool {
        self.dx_dips.is_finite() && self.dy_dips.is_finite()
    }
}

/// Single source of truth for the island's window origin. `win_w`/`win_h` are
/// physical pixels; the saved offset (when present) is relative to the monitor
/// in DIPs. Without a saved position the island stays top-centered, as before.
/// Negative virtual-desktop monitor origins are handled by clamping against
/// the monitor's signed edges rather than against zero.
pub fn island_window_origin(
    monitor: &MonitorInfo,
    win_w: i32,
    win_h: i32,
    saved_offset: Option<IslandPositionOffset>,
) -> (i32, i32) {
    let dpi = monitor.dpi_scale.max(0.5);
    let (x, y) = match saved_offset.filter(|o| o.is_finite()) {
        Some(offset) => (
            monitor.left + (offset.dx_dips * dpi).round() as i32,
            monitor.top + (offset.dy_dips * dpi).round() as i32,
        ),
        None => (monitor.left + (monitor.width() - win_w) / 2, monitor.top),
    };
    // Keep the whole window inside the monitor (its work area is a subset of
    // this rect). `max` guards tiny monitors where the window is larger than
    // the display: the origin still lands on the monitor's top-left.
    (
        x.clamp(monitor.left, (monitor.right - win_w).max(monitor.left)),
        y.clamp(monitor.top, (monitor.bottom - win_h).max(monitor.top)),
    )
}

/// Resolve the settings editor's normalized horizontal position, falling back
/// to the legacy freely dragged DIP offset when no ratio is saved.
pub(crate) fn island_settings_origin(
    monitor: &MonitorInfo,
    win_w: i32,
    win_h: i32,
    settings: &DockSettings,
    key: &str,
) -> (i32, i32) {
    let saved = settings
        .dynamic_island_custom_position(key)
        .map(|(_, dx, dy)| IslandPositionOffset::new(dx, dy));
    let (x, y) = island_window_origin(monitor, win_w, win_h, saved);
    let x = settings
        .dynamic_island_horizontal_ratio(key)
        .map_or(x, |ratio| {
            monitor.left + ((monitor.width() - win_w).max(0) as f32 * ratio).round() as i32
        });
    (x, y)
}

/// Screen anchor for an island flyout. Flyouts open with `FlyoutEdge::Top`
/// (downward from the anchor), so the anchor sits a small gap below the
/// island's *visible* bottom edge, horizontally centered on the island.
/// The rect comes from `visible_island_rect()`, so a dragged island keeps its
/// flyout attached instead of falling back to the monitor's top-center.
pub fn island_flyout_anchor(
    island_left: i32,
    island_width: i32,
    island_bottom_y: i32,
    dpi: f32,
) -> (i32, i32) {
    let x = island_left + island_width / 2;
    let y = island_bottom_y + (FLYOUT_GAP_DIPS * dpi.max(0.5)).round() as i32;
    (x, y)
}

/// Returns whether `widget_id` is enabled and placed on at least one connected display.
pub fn is_widget_placed_on_connected_display(
    settings: &DockSettings,
    widget_id: &str,
    monitors: &[MonitorInfo],
) -> bool {
    // A disabled island must not suppress widgets in the dock.
    if !settings.dynamic_island_enable {
        return false;
    }
    // Focus Mode keeps only Clock/Focus in the island, and only when the user opted in;
    // anything else returns to the dock instead of vanishing with the island.
    if settings.focus_mode
        && (!is_focus_mode_widget(widget_id) || !settings.dynamic_island_show_focus_widgets())
    {
        return false;
    }
    if !settings.is_widget_enabled(widget_id) {
        return false;
    }
    let follow_mouse = settings.dynamic_island_follow_mouse();
    let names: Vec<&str> = monitors
        .iter()
        .filter(|m| {
            follow_mouse || settings.dynamic_island_display_override(m.settings_id()) != Some(false)
        })
        .map(MonitorInfo::settings_id)
        .collect();
    policy::is_assigned_to_any_display(&settings.dynamic_island_placements, widget_id, &names)
}

/// Returns whether Island placement allows the widget to remain visible on the dock of
/// `dock_device`; a `dock:<device>` placement limits it to that display's dock.
pub fn is_widget_visible_on_dock(
    settings: &DockSettings,
    widget_id: &str,
    monitors: &[MonitorInfo],
    dock_device: &str,
) -> bool {
    let dock_device = monitors
        .iter()
        .find(|monitor| super::super::monitors::monitor_matches_target(monitor, dock_device))
        .map_or(dock_device, MonitorInfo::settings_id);
    if let Some(target) =
        policy::dock_display_target(&settings.dynamic_island_placements, widget_id)
    {
        let target_is_connected = monitors
            .iter()
            .any(|monitor| monitor.settings_id().eq_ignore_ascii_case(target));
        let dock_is_allowed = if target_is_connected {
            policy::dock_display_allows_widget(
                &settings.dynamic_island_placements,
                widget_id,
                dock_device,
            )
        } else {
            let fallback_device = monitors
                .iter()
                .find(|monitor| monitor.is_primary)
                .or_else(|| monitors.first())
                .map(MonitorInfo::settings_id);
            fallback_device.is_none_or(|device| device.eq_ignore_ascii_case(dock_device))
        };
        if !dock_is_allowed {
            return false;
        }
    }
    settings
        .dynamic_island_placements
        .iter()
        .any(|(id, target)| {
            policy::same_widget_id(id, widget_id) && policy::placement_includes_dock(target)
        })
        || !is_widget_placed_on_connected_display(settings, widget_id, monitors)
}

/// Which transient overlay the island shows. HUDs preempt mirrored notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandOverlayKind {
    Hud,
    Notification,
}

impl IslandOverlayKind {
    pub fn priority(self) -> u8 {
        match self {
            Self::Hud => 2,
            Self::Notification => 1,
        }
    }
}

/// `true` when an incoming overlay replaces the active one right away (equal or higher
/// priority); otherwise it waits in the overlay queue.
pub fn overlay_preempts(active: Option<IslandOverlayKind>, incoming: IslandOverlayKind) -> bool {
    active.is_none_or(|kind| incoming.priority() >= kind.priority())
}

/// One transient island overlay.
#[derive(Clone, Debug, PartialEq)]
pub enum IslandOverlay {
    Hud(HudEvent),
    Notification(IslandNotification),
}

impl IslandOverlay {
    pub fn kind(&self) -> IslandOverlayKind {
        match self {
            Self::Hud(_) => IslandOverlayKind::Hud,
            Self::Notification(_) => IslandOverlayKind::Notification,
        }
    }

    /// On-screen time.
    pub fn duration_ms(&self, settings: &DockSettings) -> Option<u32> {
        match self {
            Self::Hud(event) => Some(event.duration_ms.max(500)),
            Self::Notification(_) => Some(settings.island_notifications_duration_ms()),
        }
    }

    pub(crate) fn has_progress(&self) -> bool {
        matches!(self, Self::Hud(event) if event.progress.is_some())
    }
}

/// Overlay geometry shared by the renderer and the hit tester (capsule-local DIPs).
#[derive(Clone, Debug, PartialEq)]
pub struct IslandOverlayLayout {
    pub width: f32,
    pub height: f32,
    pub icon: DipRect,
    /// Small secondary line (app name) or the HUD value / badge.
    pub subtitle: DipRect,
    pub title: DipRect,
    pub body: DipRect,
    /// HUD level bar.
    pub progress: Option<DipRect>,
    pub buttons: Vec<(IslandOverlayButton, DipRect)>,
}

/// Overlay capsule layout, narrowed to `max_width` on small monitors.
pub fn island_overlay_layout(
    kind: IslandOverlayKind,
    has_progress: bool,
    max_width: f32,
) -> IslandOverlayLayout {
    let fit = |preferred: f32| {
        if max_width.is_finite() && max_width > 200.0 {
            preferred.min(max_width)
        } else {
            preferred
        }
    };
    match kind {
        IslandOverlayKind::Hud => {
            let (width, height) = (fit(HUD_OVERLAY_SIZE.0), HUD_OVERLAY_SIZE.1);
            let text_l = 56.0;
            let text_r = (width - 18.0).max(text_l + 40.0);
            let (title, subtitle, progress) = if has_progress {
                let value_l = (text_r - 52.0).max(text_l + 20.0);
                (
                    (text_l, 6.0, value_l, 26.0),
                    (value_l, 6.0, text_r, 26.0),
                    Some((text_l, 31.0, text_r, 37.0)),
                )
            } else {
                (
                    (text_l, 6.0, text_r, 25.0),
                    (text_l, 26.0, text_r, 43.0),
                    None,
                )
            };
            IslandOverlayLayout {
                width,
                height,
                icon: (14.0, 9.0, 46.0, 41.0),
                subtitle,
                title,
                body: subtitle,
                progress,
                buttons: Vec::new(),
            }
        }
        IslandOverlayKind::Notification => {
            let (width, height) = (
                fit(NOTIFICATION_OVERLAY_SIZE.0),
                NOTIFICATION_OVERLAY_SIZE.1,
            );
            let text_l = 60.0;
            let text_r = (width - 44.0).max(text_l + 40.0);
            let dismiss = (width - 38.0, 10.0, width - 14.0, 34.0);
            IslandOverlayLayout {
                width,
                height,
                icon: (14.0, 15.0, 50.0, 51.0),
                subtitle: (text_l, 7.0, text_r, 21.0),
                title: (text_l, 21.0, text_r, 40.0),
                body: (text_l, 40.0, (width - 18.0).max(text_l + 40.0), 58.0),
                progress: None,
                buttons: vec![(IslandOverlayButton::Dismiss, dismiss)],
            }
        }
    }
}

/// N6: the album-art square at the leading edge of a Media chip (`dcomp` draws it at
/// `x = 7 DIP`, `min(28, h - 8)` DIP wide). A click there cycles the SMTC session.
pub fn media_album_art_hit(widget_id: &str, rel_x: f32, chip_h: f32) -> bool {
    if registry::canonical_widget_id(widget_id) != "media" {
        return false;
    }
    let art = 28.0_f32.min(chip_h - 8.0).max(20.0);
    (3.0..=art + 10.0).contains(&rel_x)
}

/// Cycles the active SMTC media session off the UI thread (`cycle_media_session` joins a
/// cross-process WinRT call).
pub fn cycle_media_session_async() {
    let spawned = std::thread::Builder::new()
        .name("opentaskbar-media-cycle".to_owned())
        .spawn(|| {
            let _ = widgets::media_ext::cycle_media_session();
        });
    if let Err(err) = spawned {
        opentaskbar_core::log::warn(format!("Media session cycle spawn failed: {err}"));
    }
}

/// Minimal capsule width for its line of text (`None` = bare slim line).
pub fn minimal_width_for(text: Option<&str>, side_reserve_dips: f32) -> f32 {
    let text_w = text.map_or(0.0, |t| t.chars().count().min(64) as f32 * 6.6);
    let side = if side_reserve_dips.is_finite() {
        side_reserve_dips.max(0.0)
    } else {
        0.0
    };
    (text_w + 2.0 * (side + 18.0)).clamp(MINIMAL_MIN_WIDTH_DIPS, MINIMAL_MAX_WIDTH_DIPS)
}

/// Page index after `delta` steps with wrap-around (`Ctrl+Left` / `Ctrl+Right`).
pub fn cycle_page_index(current: usize, count: usize, delta: isize) -> usize {
    if count == 0 {
        return 0;
    }
    let count = count as isize;
    (current as isize + delta).rem_euclid(count) as usize
}

/// `Ctrl+1..9`: virtual key `'1'..='9'` to a zero-based page index.
pub fn ctrl_digit_page(vk: u16) -> Option<usize> {
    (u16::from(b'1')..=u16::from(b'9'))
        .contains(&vk)
        .then(|| usize::from(vk - u16::from(b'1')))
}

pub fn truncate_line(text: &str, max_chars: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

/// Localized string with an English fallback while a catalog lacks the key.
pub fn localized_or(key: &str, fallback: &str) -> String {
    let text = loc::t(key);
    if text == key || text.trim().is_empty() {
        fallback.to_owned()
    } else {
        text
    }
}

pub fn cursor_pos() -> Option<POINT> {
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `pt` is a valid out pointer.
    (unsafe { GetCursorPos(&mut pt) } != 0).then_some(pt)
}

/// `HMONITOR` (as `usize`) under the cursor, `0` when unknown.
pub fn cursor_monitor_handle() -> usize {
    cursor_pos().map_or(0, |pt| {
        // SAFETY: plain value query.
        unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) as usize }
    })
}

/// Brings a notification window to the foreground (restores it if minimized).
pub fn focus_target_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let target = hwnd as HWND;
    // SAFETY: value queries / show on a validated top-level window handle.
    unsafe {
        if IsWindow(target) == 0 {
            return;
        }
        if IsIconic(target) != 0 {
            ShowWindow(target, SW_RESTORE);
        }
    }
    crate::dock::restore_app_foreground(hwnd as usize, 0);
}

/// Media-specific sub-rects inside an expanded Dynamic Island detail card.
#[derive(Clone, Debug, PartialEq)]
pub struct IslandMediaLayout {
    pub artwork: DipRect,
    pub position_label: DipRect,
    pub progress_bar: DipRect,
    pub duration_label: DipRect,
}

/// Clock-specific sub-rects inside an expanded Dynamic Island detail card.
#[derive(Clone, Debug, PartialEq)]
pub struct IslandClockLayout {
    pub time_rect: DipRect,
    pub weekday_rect: DipRect,
    pub date_rect: DipRect,
    pub tz_rect: DipRect,
    pub progress_label: DipRect,
    pub progress_bar: DipRect,
    pub divider_x: f32,
    pub divider_top: f32,
    pub divider_bottom: f32,
    pub cal_header: DipRect,
    pub cal_weekdays: DipRect,
    pub cal_grid: DipRect,
}

/// Weather-specific sub-rects inside an expanded Dynamic Island detail card.
#[derive(Clone, Debug, PartialEq)]
pub struct IslandWeatherLayout {
    pub hero_icon: DipRect,
    pub hero_temp: DipRect,
    pub city_rect: DipRect,
    pub cond_rect: DipRect,
    pub pills_rect: DipRect,
    pub divider_x: f32,
    pub divider_top: f32,
    pub divider_bottom: f32,
    pub forecast_title: DipRect,
    pub forecast_today_range: DipRect,
    pub forecast_sep_y: f32,
    pub forecast_rows: Vec<DipRect>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IslandNotchStatsMetricLayout {
    pub tile: DipRect,
    pub label: DipRect,
    pub value: DipRect,
    pub bar: Option<DipRect>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IslandNotchStatsProcessLayout {
    pub name: DipRect,
    pub bar: DipRect,
    pub value: DipRect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IslandNotchStatsLayout {
    pub viewport: DipRect,
    pub metrics: Vec<IslandNotchStatsMetricLayout>,
    pub processes_title: DipRect,
    pub process_memory_label: DipRect,
    pub processes: Vec<IslandNotchStatsProcessLayout>,
    pub empty_message: DipRect,
    pub scroll_thumb: Option<DipRect>,
    pub max_scroll: f32,
    pub scroll_offset: f32,
}

/// Expanded detail card geometry shared by the renderer and the hit tester.
#[derive(Clone, Debug, PartialEq)]
pub struct IslandDetailLayout {
    pub panel: DipRect,
    pub title: DipRect,
    pub headline: DipRect,
    pub subtitle: DipRect,
    pub rows: Vec<DipRect>,
    pub buttons: Vec<DipRect>,
    pub media: Option<IslandMediaLayout>,
    pub clock: Option<IslandClockLayout>,
    pub weather: Option<IslandWeatherLayout>,
    pub notch_stats: Option<IslandNotchStatsLayout>,
}

/// Cycles an optional keyboard-focused control index forward or backward across `0..count`.
pub fn island_key_cycle_index(
    current: Option<usize>,
    count: usize,
    backwards: bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match (current, backwards) {
        (None, false) => 0,
        (None, true) => count - 1,
        (Some(i), false) => (i + 1) % count,
        (Some(i), true) => {
            if i == 0 {
                count - 1
            } else {
                i - 1
            }
        }
    })
}

/// `[title / bold headline / subtitle | up to 4 stat rows]` above a row of buttons.
pub fn island_detail_layout(
    width_dips: f32,
    header_h: f32,
    total_h: f32,
    rows: usize,
    buttons: usize,
) -> IslandDetailLayout {
    island_detail_layout_with_bottom_inset(
        width_dips,
        header_h,
        total_h,
        island_geo::DETAILS_PADDING_BOTTOM_DIPS,
        rows,
        buttons,
    )
}

/// Same as [`island_detail_layout`] with a configurable bottom inset (e.g. to
/// leave room for page dots along the bottom edge of the expanded capsule).
pub fn island_detail_layout_with_bottom_inset(
    width_dips: f32,
    header_h: f32,
    total_h: f32,
    bottom_inset: f32,
    rows: usize,
    buttons: usize,
) -> IslandDetailLayout {
    let width = if width_dips.is_finite() {
        width_dips.max(80.0)
    } else {
        island_geo::EXPANDED_PREFERRED_MIN_DIPS
    };
    let px = island_geo::DETAILS_PADDING_X_DIPS;
    let top = header_h + island_geo::DETAILS_PADDING_TOP_DIPS;
    let bottom = (total_h - bottom_inset.max(0.0)).max(top + 40.0);
    let panel = (px, top, (width - px).max(px + 40.0), bottom);
    let inner_l = panel.0 + 14.0;
    let inner_r = (panel.2 - 14.0).max(inner_l + 20.0);
    let inner_t = panel.1 + 12.0;
    let inner_b = (panel.3 - 12.0).max(inner_t + 20.0);
    let inner_w = inner_r - inner_l;

    let rows = rows.min(4);
    let buttons = buttons.min(4);
    let btn_h = 28.0;
    let gap = 8.0;
    let mut button_rects = Vec::with_capacity(buttons);
    let content_b = if buttons > 0 {
        // Wrap buttons into 2 rows when a single row at 40 DIP min width would overflow inner_w.
        let single_row_min = buttons as f32 * 40.0 + gap * buttons.saturating_sub(1) as f32;
        if buttons > 2 && single_row_min > inner_w {
            let cols = buttons.div_ceil(2);
            let btn_rows = 2usize;
            let total_btn_h = btn_rows as f32 * btn_h + gap;
            let start_top = (inner_b - total_btn_h).max(inner_t + 10.0);
            let bw = ((inner_w - gap * cols.saturating_sub(1) as f32) / cols as f32).max(1.0);
            for i in 0..buttons {
                let r = i / cols;
                let c = i % cols;
                let x = inner_l + c as f32 * (bw + gap);
                let y = start_top + r as f32 * (btn_h + gap);
                button_rects.push((x, y, (x + bw).min(inner_r), (y + btn_h).min(inner_b)));
            }
            (start_top - 10.0).max(inner_t + 10.0)
        } else {
            let btn_top = (inner_b - btn_h).max(inner_t + 10.0);
            let bw = ((inner_w - gap * buttons.saturating_sub(1) as f32) / buttons as f32)
                .clamp(1.0, 150.0);
            let mut x = inner_l;
            for _ in 0..buttons {
                button_rects.push((
                    x,
                    btn_top,
                    (x + bw).min(inner_r),
                    (btn_top + btn_h).min(inner_b),
                ));
                x += bw + gap;
            }
            (btn_top - 10.0).max(inner_t + 10.0)
        }
    } else {
        inner_b
    };

    // Below 360 DIP, stack title/headline/subtitle above full-width stat rows so the right
    // column never collapses on narrow / high-DPI monitors.
    let single_column = width < 360.0 || inner_w < 260.0;
    let left_w = if rows > 0 && !single_column {
        (inner_w * 0.38).clamp(120.0, 220.0).min(inner_w)
    } else {
        inner_w
    };
    let title = (
        inner_l,
        inner_t,
        inner_l + left_w,
        (inner_t + 16.0).min(content_b),
    );
    let headline = (
        inner_l,
        (inner_t + 18.0).min(content_b),
        inner_l + left_w,
        (inner_t + 48.0).min(content_b),
    );
    let subtitle_t = (inner_t + 50.0).min(content_b);
    let subtitle = (
        inner_l,
        subtitle_t,
        inner_l + left_w,
        (inner_t + 68.0).min(content_b).max(subtitle_t),
    );
    let mut row_rects = Vec::with_capacity(rows);
    if rows > 0 {
        if single_column {
            let rows_top = (subtitle.3 + 6.0).min(content_b);
            let avail_h = (content_b - rows_top).max(rows as f32 * 10.0);
            let row_h = (avail_h / rows as f32).clamp(10.0, 26.0);
            for i in 0..rows {
                let t = rows_top + i as f32 * row_h;
                let b = (t + row_h - 2.0).min(content_b).max(t);
                row_rects.push((inner_l, t, inner_r, b));
            }
        } else {
            let col_l = (inner_l + left_w + 18.0).min(inner_r - 10.0);
            let row_h = ((content_b - inner_t) / rows as f32).clamp(18.0, 30.0);
            for i in 0..rows {
                let t = inner_t + i as f32 * row_h;
                row_rects.push((col_l, t, inner_r, (t + row_h - 2.0).min(content_b).max(t)));
            }
        }
    }
    IslandDetailLayout {
        panel,
        title,
        headline,
        subtitle,
        rows: row_rects,
        buttons: button_rects,
        media: None,
        clock: None,
        weather: None,
        notch_stats: None,
    }
}

/// Computes a clamped vertical offset for a scrollable detail body.
pub fn island_detail_scroll_offset(current: f32, max_scroll: f32, delta: f32) -> f32 {
    let max_scroll = if max_scroll.is_finite() {
        max_scroll.max(0.0)
    } else {
        0.0
    };
    let current = if current.is_finite() {
        current.clamp(0.0, max_scroll)
    } else {
        0.0
    };
    if delta.is_finite() {
        (current + delta).clamp(0.0, max_scroll)
    } else {
        current
    }
}

/// Layout for the constrained, scrollable System Stats Notch body.
pub fn island_notch_stats_detail_layout(
    width_dips: f32,
    total_h: f32,
    metric_count: usize,
    process_count: usize,
    show_empty_message: bool,
    requested_offset: f32,
) -> IslandDetailLayout {
    const HORIZONTAL_INSET: f32 = 18.0;
    const TILE_HEIGHT: f32 = 64.0;
    const TILE_GAP: f32 = 8.0;
    const PROCESS_ROW_HEIGHT: f32 = 24.0;

    let width = if width_dips.is_finite() {
        width_dips.max(80.0)
    } else {
        FIXED_WIDTH_DIPS
    };
    let height = if total_h.is_finite() {
        total_h.max(NOTCH_STATS_HEADER_DIPS)
    } else {
        NOTCH_STATS_EXPANDED_HEIGHT_DIPS
    };
    let viewport = (0.0, NOTCH_STATS_HEADER_DIPS, width, height);
    let content_left = HORIZONTAL_INSET.min(width * 0.25);
    // Reserve the design's scrollbar gutter while keeping the Notch cards at
    // the reference 134-DIP width on a 328-DIP display.
    let content_right = (width - HORIZONTAL_INSET - 12.0).max(content_left + 32.0);
    let content_width = (content_right - content_left).max(32.0);
    let columns = if content_width >= 280.0 { 2 } else { 1 };
    let metric_count = metric_count.min(4);
    let metric_rows = metric_count.div_ceil(columns);
    let tile_gap_x = 12.0f32.min((content_width * 0.08).max(2.0));
    let tile_width = ((content_width - tile_gap_x * (columns.saturating_sub(1) as f32))
        / columns as f32)
        .max(1.0);
    let tile_top = viewport.1 + 12.0;
    let mut metric_layouts = Vec::with_capacity(metric_count);
    for i in 0..metric_count {
        let row = i / columns;
        let column = i % columns;
        let left = content_left + column as f32 * (tile_width + tile_gap_x);
        let top = tile_top + row as f32 * (TILE_HEIGHT + TILE_GAP);
        let tile = (left, top, left + tile_width, top + TILE_HEIGHT);
        metric_layouts.push(IslandNotchStatsMetricLayout {
            tile,
            label: (left + 10.0, top + 8.0, tile.2 - 10.0, top + 25.0),
            value: (left + 10.0, top + 28.0, tile.2 - 10.0, top + 55.0),
            bar: Some((left + 10.0, top + 55.0, tile.2 - 10.0, top + 61.0)),
        });
    }

    let grid_height = if metric_rows == 0 {
        0.0
    } else {
        metric_rows as f32 * TILE_HEIGHT + metric_rows.saturating_sub(1) as f32 * TILE_GAP
    };
    let title_top = tile_top + grid_height + if metric_rows == 0 { 0.0 } else { 12.0 };
    let processes_title = (
        content_left,
        title_top,
        content_right - 56.0,
        title_top + 18.0,
    );
    let process_memory_label = (
        content_right - 56.0,
        title_top,
        content_right,
        title_top + 18.0,
    );
    let rows_top = title_top + 24.0;
    let mut process_layouts = Vec::with_capacity(process_count.min(8));
    let track_left = (content_left + content_width * 0.52).min(content_right - 48.0);
    let value_left = (content_right - 44.0).max(track_left + 16.0);
    for i in 0..process_count.min(8) {
        let top = rows_top + i as f32 * PROCESS_ROW_HEIGHT;
        process_layouts.push(IslandNotchStatsProcessLayout {
            name: (content_left, top, track_left - 6.0, top + 20.0),
            bar: (
                track_left,
                top + 9.0,
                (value_left - 6.0).max(track_left + 1.0),
                top + 15.0,
            ),
            value: (value_left, top, content_right, top + 20.0),
        });
    }
    let empty_message = (content_left, rows_top, content_right, rows_top + 24.0);
    let content_bottom = if !process_layouts.is_empty() {
        rows_top + process_layouts.len() as f32 * PROCESS_ROW_HEIGHT + 12.0
    } else if show_empty_message {
        empty_message.3 + 12.0
    } else {
        title_top + 12.0
    };
    let max_scroll = (content_bottom - viewport.3).max(0.0);
    let scroll_offset = island_detail_scroll_offset(requested_offset, max_scroll, 0.0);
    let shift = |rect: DipRect| {
        (
            rect.0,
            rect.1 - scroll_offset,
            rect.2,
            rect.3 - scroll_offset,
        )
    };
    let track_top = viewport.1 + 8.0;
    let track_bottom = (viewport.3 - 8.0).max(track_top);
    let track_height = track_bottom - track_top;
    let content_height = (content_bottom - viewport.1).max(1.0);
    let scroll_thumb = (max_scroll > 0.0 && track_height > 0.0).then(|| {
        let thumb_height = (track_height * (track_height / content_height))
            .clamp(24.0f32.min(track_height), track_height);
        let travel = track_height - thumb_height;
        let progress = if max_scroll > 0.0 {
            scroll_offset / max_scroll
        } else {
            0.0
        };
        let top = track_top + travel * progress.clamp(0.0, 1.0);
        (width - 9.0, top, width - 6.0, top + thumb_height)
    });
    let notch_stats = IslandNotchStatsLayout {
        viewport,
        metrics: metric_layouts
            .into_iter()
            .map(|metric| IslandNotchStatsMetricLayout {
                tile: shift(metric.tile),
                label: shift(metric.label),
                value: shift(metric.value),
                bar: metric.bar.map(shift),
            })
            .collect(),
        processes_title: shift(processes_title),
        process_memory_label: shift(process_memory_label),
        processes: process_layouts
            .into_iter()
            .map(|process| IslandNotchStatsProcessLayout {
                name: shift(process.name),
                bar: shift(process.bar),
                value: shift(process.value),
            })
            .collect(),
        empty_message: shift(empty_message),
        scroll_thumb,
        max_scroll,
        scroll_offset,
    };

    IslandDetailLayout {
        panel: viewport,
        title: (0.0, 0.0, 0.0, 0.0),
        headline: (0.0, 0.0, 0.0, 0.0),
        subtitle: (0.0, 0.0, 0.0, 0.0),
        rows: Vec::new(),
        buttons: Vec::new(),
        media: None,
        clock: None,
        weather: None,
        notch_stats: Some(notch_stats),
    }
}

/// Dedicated expanded layout for the Dynamic Island Media card:
/// large rounded artwork on the left, track metadata + icon transport buttons
/// on the right, and a full-width timeline bar with elapsed/total times below.
pub fn island_media_detail_layout(
    width_dips: f32,
    header_h: f32,
    total_h: f32,
    bottom_inset: f32,
) -> IslandDetailLayout {
    let width = if width_dips.is_finite() {
        width_dips.max(80.0)
    } else {
        FIXED_WIDTH_DIPS
    };
    let px = island_geo::DETAILS_PADDING_X_DIPS;
    // The header chip is hidden while the Media card is expanded, so start
    // directly beneath the compact top control row (pin + collapse chevron).
    let top = (header_h - 4.0).max(24.0);
    let bottom = (total_h - bottom_inset.max(0.0)).max(top + 40.0);
    let panel = (px, top, (width - px).max(px + 40.0), bottom);

    let inner_l = panel.0 + 10.0;
    let inner_r = (panel.2 - 10.0).max(inner_l + 40.0);
    let inner_t = panel.1 + 4.0;
    let inner_b = (panel.3 - 8.0).max(inner_t + 40.0);

    // Bottom timeline row: `[elapsed] [==== progress ====] [duration]`
    let timeline_h = 20.0;
    let timeline_t = (inner_b - timeline_h).max(inner_t + 20.0);
    let time_w = 34.0;
    let bar_gap = 6.0;
    let position_label = (inner_l, timeline_t, inner_l + time_w, inner_b);
    let duration_label = (
        (inner_r - time_w).max(inner_l + time_w),
        timeline_t,
        inner_r,
        inner_b,
    );
    let bar_l = position_label.2 + bar_gap;
    let bar_r = (duration_label.0 - bar_gap).max(bar_l + 12.0);
    let bar_cy = (timeline_t + inner_b) * 0.5;
    let progress_bar = (bar_l, bar_cy - 2.5, bar_r, bar_cy + 2.5);

    // Upper body above the timeline bar: artwork on the left, track + transport buttons on the right.
    let upper_b = (timeline_t - 12.0).max(inner_t + 32.0);
    let upper_h = (upper_b - inner_t).max(32.0);
    let art_sz = upper_h.clamp(48.0, 108.0);
    let art_t = inner_t + (upper_h - art_sz) * 0.5;
    let artwork = (inner_l, art_t, inner_l + art_sz, art_t + art_sz);

    let right_l = artwork.2 + 14.0;
    let right_r = inner_r.max(right_l + 40.0);
    let headline = (right_l, art_t + 2.0, right_r, (art_t + 24.0).min(upper_b));
    let subtitle = (
        right_l,
        headline.3 + 2.0,
        right_r,
        (headline.3 + 20.0).min(upper_b),
    );

    // Right-side icon transport buttons: Prev (36), Play/Pause (42), Next (36).
    let side_btn = 36.0;
    let play_btn = 42.0;
    let btn_gap = 10.0;
    let cluster_w = side_btn + btn_gap + play_btn + btn_gap + side_btn;
    let btn_x0 = right_l + ((right_r - right_l - cluster_w) * 0.5).max(0.0);
    let btn_cy = (artwork.3 - play_btn * 0.5).max(subtitle.3 + play_btn * 0.5 + 4.0);
    let prev_rect = (
        btn_x0,
        btn_cy - side_btn * 0.5,
        btn_x0 + side_btn,
        btn_cy + side_btn * 0.5,
    );
    let play_x = prev_rect.2 + btn_gap;
    let play_rect = (
        play_x,
        btn_cy - play_btn * 0.5,
        play_x + play_btn,
        btn_cy + play_btn * 0.5,
    );
    let next_x = play_rect.2 + btn_gap;
    let next_rect = (
        next_x,
        btn_cy - side_btn * 0.5,
        next_x + side_btn,
        btn_cy + side_btn * 0.5,
    );

    IslandDetailLayout {
        panel,
        title: (0.0, 0.0, 0.0, 0.0),
        headline,
        subtitle,
        rows: Vec::new(),
        buttons: vec![prev_rect, play_rect, next_rect],
        media: Some(IslandMediaLayout {
            artwork,
            position_label,
            progress_bar,
            duration_label,
        }),
        clock: None,
        weather: None,
        notch_stats: None,
    }
}

/// Dedicated expanded layout for the Dynamic Island Clock card:
/// left column with large time, full weekday + date, timezone pill, settings
/// icon button, and slim day-progress bar; right column with a compact monthly
/// mini calendar highlighting today.
pub fn island_clock_detail_layout(
    width_dips: f32,
    header_h: f32,
    total_h: f32,
    bottom_inset: f32,
) -> IslandDetailLayout {
    let width = if width_dips.is_finite() {
        width_dips.max(80.0)
    } else {
        FIXED_WIDTH_DIPS
    };
    let px = island_geo::DETAILS_PADDING_X_DIPS;
    let top = (header_h - 4.0).max(24.0);
    let bottom = (total_h - bottom_inset.max(0.0)).max(top + 40.0);
    let panel = (px, top, (width - px).max(px + 40.0), bottom);

    let inner_l = panel.0 + 10.0;
    let inner_r = (panel.2 - 10.0).max(inner_l + 40.0);
    let inner_t = panel.1 + 4.0;
    let inner_b = (panel.3 - 6.0).max(inner_t + 40.0);
    let inner_w = (inner_r - inner_l).max(80.0);

    let left_w = (inner_w * 0.42).clamp(132.0, 174.0);
    let left_r = (inner_l + left_w).min(inner_r - 40.0);

    let time_rect = (
        inner_l,
        inner_t + 4.0,
        left_r,
        (inner_t + 38.0).min(inner_b),
    );
    let weekday_rect = (
        inner_l,
        time_rect.3 + 4.0,
        left_r,
        (time_rect.3 + 23.0).min(inner_b),
    );
    let date_rect = (
        inner_l,
        weekday_rect.3 + 1.0,
        left_r,
        (weekday_rect.3 + 19.0).min(inner_b),
    );

    let progress_bar = (
        inner_l,
        (inner_b - 6.0).max(date_rect.3 + 6.0),
        left_r,
        (inner_b - 1.5).max(date_rect.3 + 10.0),
    );
    let progress_label = (
        inner_l,
        (progress_bar.1 - 18.0).max(date_rect.3 + 2.0),
        left_r,
        (progress_bar.1 - 3.0).max(date_rect.3 + 16.0),
    );

    let btn_sz = 22.0;
    let settings_btn = (
        (left_r - btn_sz).max(inner_l),
        (progress_label.1 - btn_sz - 3.0).max(date_rect.3 + 4.0),
        left_r,
        (progress_label.1 - 3.0).max(date_rect.3 + 4.0 + btn_sz),
    );
    let tz_rect = (
        inner_l,
        settings_btn.1 + 2.0,
        (settings_btn.0 - 6.0).max(inner_l + 20.0),
        settings_btn.3 - 2.0,
    );

    let divider_x = (left_r + 12.0).min(inner_r - 20.0);
    let divider_top = inner_t + 6.0;
    let divider_bottom = (inner_b - 4.0).max(divider_top + 10.0);

    let cal_l = (divider_x + 12.0).min(inner_r - 20.0);
    let cal_r = inner_r;
    let cal_header = (cal_l, inner_t + 4.0, cal_r, (inner_t + 22.0).min(inner_b));
    let cal_weekdays = (
        cal_l,
        cal_header.3 + 2.0,
        cal_r,
        (cal_header.3 + 17.0).min(inner_b),
    );
    let cal_grid = (
        cal_l,
        cal_weekdays.3 + 3.0,
        cal_r,
        (inner_b - 2.0).max(cal_weekdays.3 + 20.0),
    );

    IslandDetailLayout {
        panel,
        title: (0.0, 0.0, 0.0, 0.0),
        headline: time_rect,
        subtitle: date_rect,
        rows: Vec::new(),
        buttons: vec![settings_btn],
        media: None,
        clock: Some(IslandClockLayout {
            time_rect,
            weekday_rect,
            date_rect,
            tz_rect,
            progress_label,
            progress_bar,
            divider_x,
            divider_top,
            divider_bottom,
            cal_header,
            cal_weekdays,
            cal_grid,
        }),
        weather: None,
        notch_stats: None,
    }
}

/// Dedicated expanded layout for the Dynamic Island Weather card:
/// left column with hero icon + temperature, city, condition, compact metric pills,
/// and refresh button; right column with 3-day thermal-bar forecast.
pub fn island_weather_detail_layout(
    width_dips: f32,
    header_h: f32,
    total_h: f32,
    bottom_inset: f32,
    forecast_count: usize,
) -> IslandDetailLayout {
    let width = if width_dips.is_finite() {
        width_dips.max(80.0)
    } else {
        FIXED_WIDTH_DIPS
    };
    let px = island_geo::DETAILS_PADDING_X_DIPS;
    let top = (header_h - 4.0).max(24.0);
    let bottom = (total_h - bottom_inset.max(0.0)).max(top + 40.0);
    let panel = (px, top, (width - px).max(px + 40.0), bottom);

    let inner_l = panel.0 + 10.0;
    let inner_r = (panel.2 - 10.0).max(inner_l + 40.0);
    let inner_t = panel.1 + 4.0;
    let inner_b = (panel.3 - 6.0).max(inner_t + 40.0);
    let inner_w = (inner_r - inner_l).max(80.0);

    let left_w = (inner_w * 0.43).clamp(136.0, 178.0);
    let left_r = (inner_l + left_w).min(inner_r - 40.0);

    let hero_icon = (inner_l, inner_t + 6.0, inner_l + 34.0, inner_t + 40.0);
    let hero_temp = (
        hero_icon.2 + 8.0,
        inner_t + 4.0,
        left_r,
        (inner_t + 40.0).min(inner_b),
    );
    let city_rect = (
        inner_l,
        hero_temp.3 + 6.0,
        left_r,
        (hero_temp.3 + 24.0).min(inner_b),
    );
    let cond_rect = (
        inner_l,
        city_rect.3 + 1.0,
        left_r,
        (city_rect.3 + 18.0).min(inner_b),
    );

    let btn_sz = 24.0;
    let refresh_btn = (
        (left_r - btn_sz).max(inner_l),
        (inner_b - btn_sz - 2.0).max(cond_rect.3 + 6.0),
        left_r,
        (inner_b - 2.0).max(cond_rect.3 + 6.0 + btn_sz),
    );
    let pills_rect = (
        inner_l,
        (inner_b - 44.0).max(cond_rect.3 + 6.0),
        (refresh_btn.0 - 6.0).max(inner_l + 30.0),
        inner_b - 2.0,
    );

    let divider_x = (left_r + 12.0).min(inner_r - 20.0);
    let divider_top = inner_t + 6.0;
    let divider_bottom = (inner_b - 4.0).max(divider_top + 10.0);

    let right_l = (divider_x + 12.0).min(inner_r - 20.0);
    let right_r = inner_r;
    let hdr_b = (inner_t + 22.0).min(inner_b);
    let forecast_title = (
        right_l,
        inner_t + 4.0,
        (right_r - 68.0).max(right_l + 40.0),
        hdr_b,
    );
    let forecast_today_range = ((right_r - 72.0).max(right_l), inner_t + 4.0, right_r, hdr_b);
    let forecast_sep_y = hdr_b + 3.0;

    let rows_top = forecast_sep_y + 8.0;
    let rows_count = forecast_count.min(3);
    let mut forecast_rows = Vec::with_capacity(rows_count);
    if rows_count > 0 {
        let avail_h = (inner_b - rows_top - 4.0).max(rows_count as f32 * 18.0);
        let row_h = (avail_h / rows_count as f32).clamp(22.0, 36.0);
        let total_rows_h = row_h * rows_count as f32;
        let start_y = rows_top + ((avail_h - total_rows_h) * 0.5).max(0.0);
        for i in 0..rows_count {
            let rt = start_y + i as f32 * row_h;
            forecast_rows.push((right_l, rt, right_r, (rt + row_h).min(inner_b)));
        }
    }

    IslandDetailLayout {
        panel,
        title: (0.0, 0.0, 0.0, 0.0),
        headline: hero_temp,
        subtitle: cond_rect,
        rows: Vec::new(),
        buttons: vec![refresh_btn],
        media: None,
        clock: None,
        weather: Some(IslandWeatherLayout {
            hero_icon,
            hero_temp,
            city_rect,
            cond_rect,
            pills_rect,
            divider_x,
            divider_top,
            divider_bottom,
            forecast_title,
            forecast_today_range,
            forecast_sep_y,
            forecast_rows,
        }),
        notch_stats: None,
    }
}

/// Hover/press sub-zone inside a chip, mirroring the dock (`media` transport buttons,
/// Quick Settings toggles, timer play/pause).
pub fn chip_sub_zone(widget_id: &str, rel_x: f32, width: f32) -> Option<u8> {
    match registry::canonical_widget_id(widget_id) {
        "media" => {
            let controls_l = width - 116.0;
            if rel_x < controls_l {
                None
            } else if rel_x < controls_l + 26.0 {
                Some(0)
            } else if rel_x < controls_l + 55.0 {
                Some(1)
            } else if rel_x < controls_l + 82.0 {
                Some(2)
            } else {
                Some(3)
            }
        }
        "quicksettings" => Some(crate::dock::layout::quick_settings_zone(rel_x, width)),
        "screenshot" => Some(crate::widgets::widget_screenshot::screenshot_chip_zone(
            rel_x, width,
        )),
        "focus" | "stopwatch" | "countdown" => Some(u8::from(rel_x >= width - 36.0)),
        _ => None,
    }
}

/// Whether a chip must refresh every second (seconds clock, running timers).
pub fn chip_is_time_sensitive(spec: &WidgetChipSpec, settings: &DockSettings) -> bool {
    match spec {
        WidgetChipSpec::Timed { running, .. } => *running,
        WidgetChipSpec::Clock { .. } => settings.clock_show_seconds,
        _ => false,
    }
}

/// Custom island colour from `DynamicIslandBackgroundColor` (`#RRGGBB` / `#AARRGGBB`).
pub fn custom_island_rgb(settings: &DockSettings) -> Option<Rgb> {
    settings
        .dynamic_island_background_hex()
        .and_then(design::parse_hex_rgb)
        .or_else(|| {
            settings
                .dynamic_island_background_color
                .as_deref()
                .and_then(design::parse_hex_rgb)
        })
}

/// `(glass tint, rim)` for the island. `UseTheme` follows the active theme surface
/// (`DockMaterial`/`DockBorderMaterial`, then `WidgetIsland`/`WidgetIslandStroke`);
/// otherwise the custom background colour tints the glass.
pub fn island_theme_tint(settings: &DockSettings) -> (Option<Rgb>, Option<Rgb>) {
    if settings.dynamic_island_use_theme {
        let (tint, rim) = design::theme::theme_surface_tint("DockMaterial", "DockBorderMaterial");
        if tint.is_some() && rim.is_some() {
            return (tint, rim);
        }
        let (island_tint, island_rim) =
            design::theme::theme_surface_tint("WidgetIsland", "WidgetIslandStroke");
        (tint.or(island_tint), rim.or(island_rim))
    } else {
        (custom_island_rgb(settings), None)
    }
}

/// Solid / glass-fallback fill colour of the island capsule.
pub fn island_fill_rgb(settings: &DockSettings, is_dark: bool) -> Rgb {
    let neutral = if is_dark {
        (0x2b, 0x2b, 0x30)
    } else {
        (0xf7, 0xf7, 0xfa)
    };
    if settings.dynamic_island_use_theme {
        island_theme_tint(settings)
            .0
            .unwrap_or_else(|| design::active_palette(is_dark).dock_pill)
    } else {
        custom_island_rgb(settings).unwrap_or(neutral)
    }
}

/// A single line of the 246px details panel (`WidgetChipDetails` / `GetDetails()`).
#[derive(Clone, Debug, PartialEq)]
pub struct DetailLine {
    pub label: String,
    pub value: String,
    pub accent: bool,
}

impl DetailLine {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            accent: false,
        }
    }

    pub fn accent(mut self) -> Self {
        self.accent = true;
        self
    }
}

/// Per-widget details provider result (`GetDetails()` on TimedWidgetTile / Clock / etc.).
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetDetails {
    pub widget_id: String,
    pub title: String,
    pub lines: Vec<DetailLine>,
}

impl WidgetDetails {
    pub fn new(widget_id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            widget_id: widget_id.into(),
            title: title.into(),
            lines: Vec::new(),
        }
    }

    pub fn line(mut self, label: impl Into<String>, value: impl Into<String>) -> Self {
        self.lines.push(DetailLine::new(label, value));
        self
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Global input pre-process outcome. `Consumed` means the dock must not forward
/// the key to the focused widget or the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputDisposition {
    PassThrough,
    Consumed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandInput {
    Escape,
    Left,
    Right,
    Other,
}

/// Island page specification: collapsed chip width and optional expanded width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageWidth {
    pub collapsed: f32,
    pub expanded: f32,
}

pub const STANDARD_PAGE: PageWidth = PageWidth {
    collapsed: 168.0,
    expanded: island_geo::EXPANDED_PREFERRED_MIN_DIPS,
};
pub const TIMED_PAGE: PageWidth = PageWidth {
    collapsed: 196.0,
    expanded: island_geo::EXPANDED_PREFERRED_MIN_DIPS,
};
pub const MEDIA_PAGE: PageWidth = PageWidth {
    collapsed: 314.0,
    expanded: 560.0,
};
