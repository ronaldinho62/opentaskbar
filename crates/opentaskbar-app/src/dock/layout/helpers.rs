// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(
    clippy::case_sensitive_file_extension_comparisons,
    clippy::cast_lossless
)]
use crate::dock::layout::*;

// ---- Dock message-loop hot-path policies (WS-2) --------------------------------

/// Minimum age of the last Smart-overlap scan. The 200 ms revealed-guard tick and
/// mouse events may never shorten it, even when a real shell/foreground change
/// raised `dirty`.
pub const OVERLAP_SCAN_MIN_INTERVAL: Duration = Duration::from_secs(1);
/// Repeating `ensure_animation()` calls inside one VSync frame are dropped.
pub const ANIMATION_REQUEST_MIN_INTERVAL: Duration = Duration::from_millis(8);
/// Minimum age of a cached anchored answer; the Start-window process validation
/// (owned by WS-3) must not run on the 200 ms guard tick.
pub const ANCHOR_CACHE_TTL: Duration = Duration::from_secs(2);

/// Pure throttle decision for the cross-process overlap scan.
///
/// `dirty` is only raised by a genuine shell/foreground change (never by a mouse
/// event or the revealed-guard tick). It *requests* a rescan but cannot bypass
/// the minimum interval. `periodic_due` is the ordinary ~1 s deadline.
pub fn overlap_scan_due(
    last_scan: Option<Instant>,
    dirty: bool,
    periodic_due: bool,
    now: Instant,
) -> bool {
    let min_age_met = last_scan
        .is_none_or(|last| now.saturating_duration_since(last) >= OVERLAP_SCAN_MIN_INTERVAL);
    min_age_met && (dirty || periodic_due)
}

/// Unified motion preference resolved across app settings, Focus Mode, and OS reduced motion.
///
/// When `Reduced`, transitions resolve immediately to their final target state instead of
/// running spring/frame loops (never freezing the dock or hiding target states).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionPolicy {
    Full,
    Reduced,
}

impl MotionPolicy {
    pub fn allows_motion(self) -> bool {
        matches!(self, Self::Full)
    }
}

/// Resolves the effective motion policy combining the in-app toggle, Focus Mode, and
/// OS `SPI_GETCLIENTAREAANIMATION` preference.
pub fn resolve_motion_policy(
    animations_enabled: bool,
    focus_mode: bool,
    os_client_area_animations: bool,
) -> MotionPolicy {
    if animations_enabled && !focus_mode && os_client_area_animations {
        MotionPolicy::Full
    } else {
        MotionPolicy::Reduced
    }
}

/// `DockSettings.EffectiveAnimationsEnabled`: the app toggle plus Focus Mode.
pub fn effective_animations_enabled(animations_enabled: bool, focus_mode: bool) -> bool {
    animations_enabled && !focus_mode
}

/// Effective animation gate that also honors the Windows `SPI_GETCLIENTAREAANIMATION`
/// accessibility preference for non-critical decorative motion (such as charging waves
/// and secondary transitions).
pub fn effective_decorative_motion_enabled(animations_enabled: bool, focus_mode: bool) -> bool {
    resolve_motion_policy(
        animations_enabled,
        focus_mode,
        crate::platform::win32::client_area_animations_enabled(),
    )
    .allows_motion()
}

/// Single gate for every magnification/fisheye path (app icons *and* shell
/// buttons). Raw `animations_enabled` must never bypass Focus Mode.
pub fn fisheye_enabled(settings: &DockSettings) -> bool {
    settings.magnification_enabled
        && effective_animations_enabled(settings.animations_enabled, settings.focus_mode)
}

/// Raised-cosine target scale shared by app slots and shell buttons.
/// `expansion_fraction` is the captured budget fraction (1.0 = full radius).
pub fn fisheye_target_scale(
    settings: &DockSettings,
    pointer_x: Option<f32>,
    center_x: f32,
    configured_max: f32,
    expansion_fraction: f32,
) -> f32 {
    fisheye_target_scale_with_animations(
        settings,
        &settings.icon_animations.sanitized(),
        pointer_x,
        center_x,
        configured_max,
        expansion_fraction,
    )
}

pub fn fisheye_target_scale_with_animations(
    settings: &DockSettings,
    animations: &opentaskbar_core::settings::IconAnimationSettings,
    pointer_x: Option<f32>,
    center_x: f32,
    configured_max: f32,
    expansion_fraction: f32,
) -> f32 {
    if !fisheye_enabled(settings) || configured_max <= 1.0 {
        return 1.0;
    }
    let Some(mx) = pointer_x else {
        return 1.0;
    };
    let cell = size_profile(settings).cell + slot_gap(settings);
    let reach = animations.magnify_range as f32 / 100.0;
    let radius = influence_radius_for_expansion(cell, expansion_fraction) * reach;
    compute_target_scale((mx - center_x).abs(), radius, configured_max)
}

/// Springs all three shell glyph scales in one pass. Kept pure so the Start
/// hover / Focus Mode decision table can be tested without a desktop session.
pub fn step_shell_spring(
    scales: &mut [f32; 3],
    velocities: &mut [f32; 3],
    targets: [f32; 3],
    dt_seconds: f32,
    max_scale: f32,
    stiffness: f32,
    damping: f32,
) -> bool {
    let mut moving = false;
    for i in 0..3 {
        let (scale, velocity, settled) = step_spring_with(
            scales[i],
            targets[i],
            velocities[i],
            dt_seconds,
            max_scale,
            stiffness,
            damping,
        );
        scales[i] = scale;
        velocities[i] = velocity;
        moving |= !settled;
    }
    moving
}

/// Whether the VSync producer should keep posting frames.
///
/// The dock renders with DirectComposition transforms, which are *not* governed by
/// `SPI_GETCLIENTAREAANIMATION`. That OS flag only gates OS-native transitions;
/// consulting it here made the whole dock freeze when the OS flag was off while the
/// in-app toggle was on (the reported bug). Core motion therefore depends only on
/// the effective setting, and `moving` must be true to keep the producer awake.
pub fn vsync_tick_allowed(effective: bool, moving: bool) -> bool {
    effective && moving
}

/// Number of animation frames in an elapsed window, used for the pure tick counter
/// tests and for `WM_APP_VSYNC` cadence checks.
pub fn animation_tick_count(elapsed: Duration, interval: Duration) -> u32 {
    if interval.is_zero() || elapsed.is_zero() {
        return 0;
    }
    (elapsed.as_nanos() / interval.as_nanos()).min(u32::MAX as u128) as u32
}

/// Rate limit for animation wake-ups: repeated calls within a single frame would
/// otherwise post a fresh `WM_APP_VSYNC` on every high-polling-rate mouse event.
pub fn animation_request_due(last_request: Option<Instant>, now: Instant) -> bool {
    last_request
        .is_none_or(|last| now.saturating_duration_since(last) >= ANIMATION_REQUEST_MIN_INTERVAL)
}

/// Coalesces identical `WM_MOUSEMOVE` positions. Returns `true` only for a
/// genuinely new point, and records it so a 1000 Hz mouse cannot re-enter the
/// dock hit-testing/animation path with the same coordinates.
pub fn mouse_move_coalesce(last: &mut Option<(f32, f32)>, mx: f32, my: f32) -> bool {
    if *last == Some((mx, my)) {
        return false;
    }
    *last = Some((mx, my));
    true
}

/// Whether the pointer keeps magnifying the app strip. A session starts only on
/// icon artwork, but once it runs it must survive the padding between and around
/// the icons: a fast pointer outruns the spring, lands on those gaps and would
/// otherwise end the session, so the arch collapsed and restarted.
pub fn hover_session_continues(
    session_active: bool,
    over_artwork: bool,
    over_app_strip: bool,
) -> bool {
    over_artwork || (session_active && over_app_strip)
}

/// Claims the deferred-settings-reload request. Only the first claim posts
/// `WM_APP_SETTINGS_RELOAD`; further ones coalesce into the pending flag.
pub fn claim_deferred_reload(pending: &mut bool) -> bool {
    if *pending {
        return false;
    }
    *pending = true;
    true
}

/// Consumes the pending deferred reload flag on the idle message.
pub fn take_deferred_reload(pending: &mut bool) -> bool {
    std::mem::replace(pending, false)
}

// ---------------------------------------------------------------------------
// WS-8 live dock policies. Pure so draw / hit-test / host wiring share one
// decision table and every gate is unit-testable without a desktop session.
// ---------------------------------------------------------------------------

/// `DwmEnableAeroPeek`: the REG_DWORD is absent by default (enabled). Only an
/// explicit `0` disables Aero Peek; any other value (including REG_SZ garbage
/// coerced to a number by the caller) keeps the feature on.
pub fn aero_peek_enabled(registry_value: Option<u32>) -> bool {
    registry_value.unwrap_or(1) != 0
}

/// Where the Start button lives in the live strip. Derived from the very same
/// `apply_pinned_groups` policy the settings UI previews, so `End` / `InWidgets`
/// cannot drift between the saved order, the DComp draw pass and hit testing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartStripGroup {
    Head,
    AfterApps,
    InWidgets,
}

pub fn start_strip_group(settings: &DockSettings) -> StartStripGroup {
    let order = apply_pinned_groups(&[], settings);
    let start = order.iter().position(|token| token == "start");
    let trail = order
        .iter()
        .position(|token| token == "tray" || token == "bin");
    match (start, trail) {
        (Some(start), Some(trail)) if start > trail => StartStripGroup::InWidgets,
        (Some(_), _) if normalized_start_placement(settings) == StartButtonPlacement::End => {
            StartStripGroup::AfterApps
        }
        _ => StartStripGroup::Head,
    }
}

/// `StartWidgetIndex` is the zero-based insertion slot inside the widget strip
/// when Start is placed `InWidgets`. Negative / out-of-range values clamp to the
/// strip so the button always lands on a real cell.
pub fn resolved_start_widget_index(settings: &DockSettings, widget_count: usize) -> usize {
    (settings.start_widget_index.max(0) as usize).min(widget_count)
}

/// Mirroring wins over the light-strip default: `mirror_main_dock` explicitly
/// asks for a full clone on every monitor. Otherwise the secondary policy applies.
pub fn secondary_dock_layout(settings: &DockSettings, is_primary: bool) -> SecondaryLayout {
    // Mirroring wins over the light-strip default. `show_on_all_monitors = false`
    // still keeps the single-monitor policy here; `run()` targets every monitor
    // when `mirror_main_dock` is set, so the mirror path remains a full clone.
    if !is_primary && settings.mirror_main_dock && settings.show_on_all_monitors {
        SecondaryLayout::PrimaryDock
    } else {
        secondary_layout(settings, is_primary)
    }
}

/// `secondary_apps = AllMonitors` keeps every running window on a secondary
/// strip; the default scopes notifications to the monitor hosting the window.
pub fn secondary_apps_all_monitors(settings: &DockSettings) -> bool {
    matches!(settings.secondary_apps, SecondaryAppScope::AllMonitors)
}

/// Notification badge accumulation for an EVENT_SYSTEM_ALERT. Counts saturate
/// at 99 (`+99` is the widest badge the chip can paint).
pub fn notification_badge_count(current: u32, increment: u32) -> u32 {
    current.saturating_add(increment.max(1)).min(99)
}

/// Packs a physical cursor point into `LPARAM` for the coordinate-only wheel
/// route. The hook never calls `WindowFromPoint`; the UI thread unpacks and
/// hit-tests against its own dock rects.
pub fn pack_cursor_point(x: i32, y: i32) -> isize {
    (((y as i64) << 32) | (x as u32 as i64)) as isize
}

pub fn unpack_cursor_point(packed: isize) -> (i32, i32) {
    let bits = packed as u64;
    (bits as u32 as i32, (bits >> 32) as u32 as i32)
}

/// A reentrant `WM_APP_VSYNC` may be re-posted at most once. A second re-entry
/// must drop the tick or the guard/ping-pong would spin forever.
pub fn vsync_repost_allowed(already_reposted: bool) -> bool {
    !already_reposted
}

/// Minimum age of a cross-process window snapshot. `sync_slots` runs on the
/// 800 ms TIMER_POLL; it reuses the last snapshot between due deadlines and
/// never performs `EnumWindows + OpenProcess` directly on the UI thread.
pub const WINDOW_SNAPSHOT_MIN_INTERVAL: Duration = Duration::from_millis(750);
pub fn window_snapshot_due(last: Option<Instant>, in_flight: bool, now: Instant) -> bool {
    !in_flight
        && last.is_none_or(|at| now.saturating_duration_since(at) >= WINDOW_SNAPSHOT_MIN_INTERVAL)
}

/// How old a shared enumeration pass a *periodic* snapshot may accept. Docks on
/// several monitors poll on independent 800 ms timers; within this window they
/// reuse one `EnumWindows` + PropertyStore pass instead of each paying for it.
pub const PERIODIC_WINDOW_SNAPSHOT_MAX_AGE: Duration = Duration::from_millis(250);

/// `max_age` for a window snapshot request: urgent scans (window creation or
/// activation follow-ups, a pruned closed window) always force a fresh pass.
pub fn window_snapshot_max_age(urgent: bool) -> Option<Duration> {
    if urgent {
        None
    } else {
        Some(PERIODIC_WINDOW_SNAPSHOT_MAX_AGE)
    }
}

/// Delays, counted from the creation signal, for the bounded event-driven
/// follow-up scans.
///
/// `HSHELL_WINDOWCREATED` (and `EVENT_OBJECT_CREATE` for UWP hosts) arrives
/// before the new window is shown and titled, so the immediate enumeration
/// usually misses it. The first follow-up catches ordinary Win32 windows; the
/// later ones cover slow shells and packaged `ApplicationFrameWindow` hosts
/// that only get their content window/AUMID afterwards. These deliberately
/// bypass the 750 ms poll throttle but stay bounded: no timer is left armed.
pub const WINDOW_CREATION_FOLLOW_UP_DELAYS: [Duration; 3] = [
    Duration::from_millis(40),
    Duration::from_millis(150),
    Duration::from_millis(600),
];

/// Delay before the next follow-up scan after `attempt` completed scans
/// (`0` = the initial request made by the creation event).
pub fn creation_follow_up_delay(attempt: usize) -> Option<Duration> {
    WINDOW_CREATION_FOLLOW_UP_DELAYS.get(attempt).copied()
}

/// State machine for the creation → short follow-up chain.
///
/// A new creation event re-arms a fresh chain (restarting at attempt 0) rather
/// than extending it, so bursts of creations coalesce into one bounded chain.
/// Each scan completion advances one step; the chain ends after the last delay.
/// A scan deferred by an active drag re-arms without advancing, at most
/// `WINDOW_CREATION_FOLLOW_UP_DELAYS.len()` times, so the chain is neither
/// starved by a long drag nor retried forever.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowCreationFollowUp {
    /// Index of the next follow-up scan; `creation_follow_up_delay(attempt)`
    /// yields the delay to arm for it.
    attempt: usize,
    /// Follow-up scans deferred so far because a drag was active.
    deferred: usize,
    /// Whether a creation chain is currently pending. A default (never armed)
    /// chain is inactive even though `attempt` is a valid delay index.
    armed: bool,
}

impl WindowCreationFollowUp {
    /// A creation signal was observed: starts a fresh chain and returns the
    /// delay of the first follow-up timer. Suspended docks arm nothing, so the
    /// existing 800 ms poll remains the only (paused) mechanism.
    pub fn arm(&mut self, suspended: bool) -> Option<Duration> {
        if suspended {
            return None;
        }
        self.attempt = 0;
        self.deferred = 0;
        self.armed = true;
        creation_follow_up_delay(self.attempt)
    }

    /// A creation-armed follow-up timer fired but its scan was skipped because a
    /// drag is active: keep the current step and re-arm it once more, until the
    /// deferral budget is spent. Returns the re-armed delay, or `None` when the
    /// caller must advance the chain instead.
    pub fn on_drag_deferred(&mut self) -> Option<Duration> {
        let current = self.current_delay()?;
        if self.deferred >= WINDOW_CREATION_FOLLOW_UP_DELAYS.len() {
            return None;
        }
        self.deferred += 1;
        Some(current)
    }

    /// A creation-armed follow-up timer fired and its scan completed; returns
    /// the delay for the next scan in this chain.
    pub fn on_snapshot(&mut self) -> Option<Duration> {
        if !self.armed {
            return None;
        }
        self.attempt += 1;
        self.deferred = 0;
        let next = creation_follow_up_delay(self.attempt);
        self.armed = next.is_some();
        next
    }

    /// Delay currently armed for the next (or deferred) follow-up scan.
    pub fn current_delay(&self) -> Option<Duration> {
        if !self.armed {
            return None;
        }
        creation_follow_up_delay(self.attempt)
    }

    /// True while a follow-up chain is still pending.
    pub fn is_active(&self) -> bool {
        self.armed
    }

    /// Index of the next follow-up scan; `creation_follow_up_delay(attempt)`
    /// yields the delay to arm for it.
    pub fn attempt(&self) -> usize {
        self.attempt
    }

    pub fn reset(&mut self) {
        self.attempt = 0;
        self.deferred = 0;
        self.armed = false;
    }
}

/// Mouse-driven `refresh_widgets` calls collapse into at most one chip rebuild
/// per frame budget. Settings reloads and animation ticks call the unthrottled
/// entry point explicitly.
pub const WIDGET_REFRESH_MIN_INTERVAL: Duration = Duration::from_millis(120);
pub fn widget_refresh_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= WIDGET_REFRESH_MIN_INTERVAL)
}

// ---------------------------------------------------------------------------
// Fisheye budget + macOS fixed-point anchoring.
// ---------------------------------------------------------------------------

/// Horizontal room an expanding dock reserves for a full magnification arch
/// (`FULL_ARCH_WEIGHT_SUM * peak * stride * SLOT_EXPANSION_FACTOR`).
pub fn fisheye_expansion_reserve_dips(stride: f32, peak: f32) -> f32 {
    if !stride.is_finite() || !peak.is_finite() || stride <= 0.0 || peak <= 0.0 {
        return 0.0;
    }
    (FULL_ARCH_WEIGHT_SUM * peak * stride * SLOT_EXPANSION_FACTOR).ceil()
}

/// Growth budget for the app strip during a hover session.
///
/// * Fixed-width (`expands == false`): always `0`, icons magnify in place and the
///   pill width never changes.
/// * Expanding: the room between the resting pill and the largest pill the
///   window/monitor can hold, so expansion can never overflow into scrolling.
pub fn fisheye_growth_budget(
    expands: bool,
    fisheye_on: bool,
    max_extent: f32,
    rest_extent: f32,
) -> f32 {
    if !expands || !fisheye_on || !max_extent.is_finite() || !rest_extent.is_finite() {
        return 0.0;
    }
    (max_extent - rest_extent).max(0.0)
}

/// Keep the dock centered as its content width changes during magnification.
pub fn centered_pill_left(window_width: f32, pill_width: f32) -> f32 {
    (window_width - pill_width) * 0.5
}

// ---------------------------------------------------------------------------
// Wheel routing de-duplication.
// ---------------------------------------------------------------------------

/// Where a wheel notch reached the dock from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelSource {
    /// `WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL` delivered to the window itself.
    Window,
    /// `WH_MOUSE_LL` route (`WM_APP_WHEEL_ROUTE`).
    Hook,
}

/// Twin events from the other source are matched inside this window.
pub const WHEEL_DEDUP_WINDOW: Duration = Duration::from_millis(60);

/// One physical notch can arrive twice: through the low-level hook *and* as a
/// window message (when Windows "scroll inactive windows" is on). Each accepted
/// event waits for its twin from the other source; the twin is swallowed.
/// Several notches from one source are never merged, so fast scrolling keeps
/// every step.
#[derive(Debug, Default)]
pub struct WheelDedup {
    pending: Vec<(Instant, i16, bool, WheelSource)>,
}

impl WheelDedup {
    pub fn accept(
        &mut self,
        source: WheelSource,
        delta: i16,
        horizontal: bool,
        now: Instant,
    ) -> bool {
        self.pending
            .retain(|(at, ..)| now.saturating_duration_since(*at) <= WHEEL_DEDUP_WINDOW);
        if let Some(pos) = self
            .pending
            .iter()
            .position(|&(_, d, h, s)| s != source && d == delta && h == horizontal)
        {
            self.pending.remove(pos);
            return false;
        }
        self.pending.push((now, delta, horizontal, source));
        if self.pending.len() > 32 {
            self.pending.remove(0);
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Widget order (`DockSettings::widget_order`) and Quick Settings sub-zones.
// ---------------------------------------------------------------------------

/// Case-insensitive match of a persisted order entry against a dock widget id
/// through the canonical settings id (`stats` == `SystemStats`, `Clock` == `clock`).
pub fn widget_order_matches(order_entry: &str, widget_id: &str) -> bool {
    use opentaskbar_core::settings::canonical_widget_setting_id;
    order_entry.eq_ignore_ascii_case(widget_id)
        || canonical_widget_setting_id(order_entry)
            .eq_ignore_ascii_case(&canonical_widget_setting_id(widget_id))
}

/// Orders the visible dock widgets by `widget_order`; widgets not mentioned keep
/// their catalog order after the ordered ones.
pub fn apply_widget_order<'a>(ids: &[&'a str], order: &[String]) -> Vec<&'a str> {
    let mut out: Vec<&'a str> = Vec::with_capacity(ids.len());
    for entry in order {
        if let Some(&id) = ids
            .iter()
            .find(|&&id| widget_order_matches(entry, id) && !out.contains(&id))
        {
            out.push(id);
        }
    }
    for &id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// Swaps `widget_id` one step earlier (`-1`) or later (`+1`) inside the visible
/// order and returns the new persisted `widget_order` (canonical ids, hidden
/// entries kept after the visible ones). `None` when the move is impossible.
pub fn move_widget_in_order(
    visible: &[&str],
    order: &[String],
    widget_id: &str,
    offset: i32,
) -> Option<Vec<String>> {
    use opentaskbar_core::settings::canonical_widget_setting_id;
    if offset != -1 && offset != 1 {
        return None;
    }
    let pos = visible
        .iter()
        .position(|id| widget_order_matches(id, widget_id))?;
    let target = pos as isize + offset as isize;
    if target < 0 || target as usize >= visible.len() {
        return None;
    }
    let mut moved: Vec<&str> = visible.to_vec();
    moved.swap(pos, target as usize);
    let mut out: Vec<String> = moved
        .iter()
        .map(|id| canonical_widget_setting_id(id))
        .collect();
    for entry in order {
        if !out.iter().any(|id| widget_order_matches(id, entry)) {
            out.push(entry.clone());
        }
    }
    Some(out)
}

/// Controls the Quick Settings chip can show, in the flyout's 3x3 grid order (the chip
/// keeps that order, so a selection is fully described by a bit mask).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QuickChipItem {
    Wifi,
    Bluetooth,
    NightLight,
    Airplane,
    Focus,
    Hotspot,
    Project,
    Accessibility,
    Microphone,
    /// Fork: wired link state; "on" means a cable is connected.
    Ethernet,
    /// Fork: output volume; "on" means muted. The wheel steps it by 1%.
    Volume,
}

impl QuickChipItem {
    pub const ALL: [Self; 11] = [
        Self::Wifi,
        Self::Bluetooth,
        Self::NightLight,
        Self::Airplane,
        Self::Focus,
        Self::Hotspot,
        Self::Project,
        Self::Accessibility,
        Self::Microphone,
        Self::Ethernet,
        Self::Volume,
    ];
    /// The chip has room for three controls next to the flyout chevron.
    pub const MAX_ON_CHIP: usize = 3;

    #[must_use]
    pub const fn bit(self) -> u16 {
        1 << self as u16
    }

    /// Stable settings key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Wifi => "wifi",
            Self::Bluetooth => "bluetooth",
            Self::NightLight => "nightlight",
            Self::Airplane => "airplane",
            Self::Focus => "focus",
            Self::Hotspot => "hotspot",
            Self::Project => "project",
            Self::Accessibility => "accessibility",
            Self::Microphone => "microphone",
            Self::Ethernet => "ethernet",
            Self::Volume => "volume",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|item| item.key().eq_ignore_ascii_case(key.trim()))
    }

    /// Localization key of the control's name.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Wifi => "WiFi",
            Self::Bluetooth => "Bluetooth",
            Self::NightLight => "NightLight",
            Self::Airplane => "QuickAirplaneMode",
            Self::Focus => "Focus",
            Self::Hotspot => "QuickMobileHotspot",
            Self::Project => "QuickProject",
            Self::Accessibility => "QuickAccessibility",
            Self::Microphone => "Microphone",
            Self::Ethernet => "QuickEthernet",
            Self::Volume => "Volume",
        }
    }

    /// Segoe Fluent glyph shared by the chip and the flyout grid.
    #[must_use]
    pub const fn glyph(self) -> u16 {
        match self {
            Self::Wifi => 0xE701,
            Self::Bluetooth => 0xE702,
            Self::NightLight => 0xE708,
            Self::Airplane => 0xF71D,
            Self::Focus => 0xE7ED,
            Self::Hotspot => 0xE704,
            Self::Project => 0xEC15,
            Self::Accessibility => 0xE776,
            Self::Microphone => 0xE720,
            Self::Ethernet => 0xE839,
            Self::Volume => 0xE767,
        }
    }

    /// The glyph as a one-character string, for text-based icon slots.
    #[must_use]
    pub const fn glyph_str(self) -> &'static str {
        match self {
            Self::Wifi => "\u{E701}",
            Self::Bluetooth => "\u{E702}",
            Self::NightLight => "\u{E708}",
            Self::Airplane => "\u{F71D}",
            Self::Focus => "\u{E7ED}",
            Self::Hotspot => "\u{E704}",
            Self::Project => "\u{EC15}",
            Self::Accessibility => "\u{E776}",
            Self::Microphone => "\u{E720}",
            Self::Ethernet => "\u{E839}",
            Self::Volume => "\u{E767}",
        }
    }

    /// Glyph for the control's state: a muted microphone is struck through.
    #[must_use]
    pub const fn state_glyph(self, on: bool) -> u16 {
        if on && matches!(self, Self::Microphone) {
            0xEC54
        } else if on && matches!(self, Self::Volume) {
            0xE74F
        } else if !on && matches!(self, Self::Ethernet) {
            0xEB55
        } else {
            self.glyph()
        }
    }

    /// [`Self::state_glyph`] as a one-character string.
    #[must_use]
    pub const fn state_glyph_str(self, on: bool) -> &'static str {
        if on && matches!(self, Self::Microphone) {
            "\u{EC54}"
        } else if on && matches!(self, Self::Volume) {
            "\u{E74F}"
        } else if !on && matches!(self, Self::Ethernet) {
            "\u{EB55}"
        } else {
            self.glyph_str()
        }
    }

    /// The microphone's "on" state means muted, which warns instead of reading as enabled.
    #[must_use]
    pub const fn warns_when_on(self) -> bool {
        matches!(self, Self::Microphone | Self::Volume)
    }

    /// Volume always reads as live (accent), and red once muted.
    #[must_use]
    pub const fn always_lit(self) -> bool {
        matches!(self, Self::Volume)
    }

    /// Whether the flyout grid shows a tile for the control (volume has its own slider).
    #[must_use]
    pub const fn in_flyout_grid(self) -> bool {
        !matches!(self, Self::Volume)
    }

    /// A dropped Ethernet link warns (red) instead of reading as merely off.
    #[must_use]
    pub const fn warns_when_off(self) -> bool {
        matches!(self, Self::Ethernet)
    }

    /// Whether the control shows its warning color in state `on`.
    #[must_use]
    pub const fn warns(self, on: bool) -> bool {
        (on && self.warns_when_on()) || (!on && self.warns_when_off())
    }

    /// Button id of the control in the Quick Settings flyout grid.
    #[must_use]
    pub const fn flyout_id(self) -> u32 {
        match self {
            Self::Wifi => 100,
            Self::Bluetooth => 101,
            Self::NightLight => 102,
            Self::Airplane => 103,
            Self::Focus => 110,
            Self::Hotspot => 114,
            Self::Project => 113,
            Self::Accessibility => 115,
            Self::Microphone => 120,
            Self::Ethernet => 117,
            Self::Volume => 118,
        }
    }

    /// Wi-Fi and Bluetooth carry a picker chevron beside their toggle.
    #[must_use]
    pub const fn has_picker(self) -> bool {
        matches!(self, Self::Wifi | Self::Bluetooth | Self::Volume)
    }
}

/// Wi-Fi, Bluetooth and Night light: the chip's controls before it was configurable.
pub const QUICK_CHIP_DEFAULT_MASK: u16 = 0b111;

static QUICK_CHIP_MASK: std::sync::atomic::AtomicU16 =
    std::sync::atomic::AtomicU16::new(QUICK_CHIP_DEFAULT_MASK);

/// Chip controls for a selection mask, in flyout order, at most [`QuickChipItem::MAX_ON_CHIP`];
/// an empty selection falls back to the default trio.
#[must_use]
pub fn quick_chip_items_from_mask(mask: u16) -> Vec<QuickChipItem> {
    let pick = |mask: u16| -> Vec<QuickChipItem> {
        QuickChipItem::ALL
            .into_iter()
            .filter(|item| mask & item.bit() != 0)
            .take(QuickChipItem::MAX_ON_CHIP)
            .collect()
    };
    let items = pick(mask);
    if items.is_empty() {
        pick(QUICK_CHIP_DEFAULT_MASK)
    } else {
        items
    }
}

/// Publishes the selection the chip was last built with, for hit-testing paths that do not
/// carry the settings (hover zones, tooltips anchored by the island geometry).
pub fn set_quick_chip_mask(mask: u16) {
    QUICK_CHIP_MASK.store(mask, std::sync::atomic::Ordering::Relaxed);
}

/// Controls currently shown on the chip.
#[must_use]
pub fn quick_chip_items() -> Vec<QuickChipItem> {
    quick_chip_items_from_mask(QUICK_CHIP_MASK.load(std::sync::atomic::Ordering::Relaxed))
}

/// Hover/click zone of the full-flyout chevron. Slot `i` uses zone `2 * i` for its
/// toggle and `2 * i + 1` for its picker chevron.
pub const QUICK_SETTINGS_PANEL_ZONE: u8 = 6;
pub const QUICK_SETTINGS_PAD: f32 = 4.0;
pub const QUICK_SETTINGS_GAP: f32 = 10.0;
pub const QUICK_SETTINGS_ICON_WIDTH: f32 = 32.0;
pub const QUICK_SETTINGS_CHEVRON_WIDTH: f32 = 18.0;
/// Round single-control button (Night light and every control without a picker).
pub const QUICK_SETTINGS_SINGLE_WIDTH: f32 = 30.0;
pub const QUICK_SETTINGS_PANEL_WIDTH: f32 = 30.0;

/// Horizontal layout of the chip's segmented control group, shared by paint and hit-test.
#[derive(Clone, Debug, PartialEq)]
pub struct QuickChipGeometry {
    pub start: f32,
    pub total: f32,
    /// `(left, icon_width, chevron_width)` per slot; `chevron_width` is `0` without a picker.
    pub slots: Vec<(f32, f32, f32)>,
    pub panel_left: f32,
}

#[must_use]
pub fn quick_settings_geometry(items: &[QuickChipItem], width: f32) -> QuickChipGeometry {
    let w = if width.is_finite() && width > 1.0 {
        width
    } else {
        1.0
    };
    let widths: Vec<(f32, f32)> = items
        .iter()
        .map(|item| {
            if item.has_picker() {
                (QUICK_SETTINGS_ICON_WIDTH, QUICK_SETTINGS_CHEVRON_WIDTH)
            } else {
                (QUICK_SETTINGS_SINGLE_WIDTH, 0.0)
            }
        })
        .collect();
    let total = widths.iter().map(|(icon, chev)| icon + chev).sum::<f32>()
        + QUICK_SETTINGS_GAP * widths.len() as f32
        + QUICK_SETTINGS_PANEL_WIDTH;
    let start = ((w - total) * 0.5).max(QUICK_SETTINGS_PAD);
    let mut left = start;
    let slots = widths
        .into_iter()
        .map(|(icon, chev)| {
            let slot = (left, icon, chev);
            left += icon + chev + QUICK_SETTINGS_GAP;
            slot
        })
        .collect();
    QuickChipGeometry {
        start,
        total,
        slots,
        panel_left: left,
    }
}

/// Chip width that fits `items` exactly: the control group's container reaches
/// the chip's edges, so no empty space is left at either end.
#[must_use]
pub fn quick_settings_chip_width(items: &[QuickChipItem]) -> f32 {
    quick_settings_geometry(items, 1.0).total + QUICK_SETTINGS_PAD * 2.0
}

/// Zone under `rel_x` for the controls currently on the chip.
#[must_use]
pub fn quick_settings_zone(rel_x: f32, width: f32) -> u8 {
    quick_settings_zone_for(&quick_chip_items(), rel_x, width)
}

/// Zone under `rel_x` for `items`: the gap before a control belongs to it, and everything
/// right of the last control opens the full flyout.
#[must_use]
pub fn quick_settings_zone_for(items: &[QuickChipItem], rel_x: f32, width: f32) -> u8 {
    let x = if rel_x.is_finite() {
        rel_x.max(0.0)
    } else {
        0.0
    };
    let geometry = quick_settings_geometry(items, width);
    for (index, (left, icon, chev)) in geometry.slots.into_iter().enumerate() {
        let zone = (index * 2) as u8;
        if x < left + icon {
            return zone;
        }
        if chev > 0.0 && x < left + icon + chev {
            return zone + 1;
        }
    }
    QUICK_SETTINGS_PANEL_ZONE
}

/// The portrait Quick Settings summary retains its single Wi-Fi toggle action.
pub(crate) fn widget_direct_click_x(id: &str, rel_x: f32, vertical: bool) -> f32 {
    if id == "quicksettings" && vertical {
        0.0
    } else {
        rel_x
    }
}

// ---------------------------------------------------------------------------
// Individual folder stacks on the dock.
// ---------------------------------------------------------------------------

/// Row cap for one folder-stack flyout.
pub const STACK_FLYOUT_MAX_ITEMS: usize = 40;
/// Item counts in the hover tooltip are re-read at most this often.
pub const STACK_COUNT_TTL: Duration = Duration::from_secs(2);

/// One child of a folder stack (pure data, filled by the dock from `read_dir`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    /// Modification time as seconds since the Unix epoch (`0` when unknown).
    pub modified_secs: u64,
}

/// Hidden, system, dot, temporary and partial-download entries never appear in
/// a folder stack.
pub fn stack_entry_visible(name: &str, hidden: bool, system: bool) -> bool {
    if hidden || system || name.is_empty() || name.starts_with('.') {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".tmp")
        || lower.ends_with(".temp")
        || lower == "desktop.ini"
        || lower == "thumbs.db"
    {
        return false;
    }
    is_stack_visible_file(name)
}

/// Folders first (alphabetical), then files newest-first, capped at `cap`.
/// Precomputes lowercase sort keys once per entry and partitions to the top
/// `cap` entries before sorting so large folders never allocate per comparison.
pub fn order_stack_entries(entries: Vec<StackEntry>, cap: usize) -> Vec<StackEntry> {
    if cap == 0 || entries.is_empty() {
        return Vec::new();
    }
    let mut keyed: Vec<(String, StackEntry)> = entries
        .into_iter()
        .map(|entry| (entry.name.to_lowercase(), entry))
        .collect();
    let cmp = |(ka, a): &(String, StackEntry), (kb, b): &(String, StackEntry)| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| {
                if a.is_dir {
                    ka.cmp(kb)
                } else {
                    b.modified_secs
                        .cmp(&a.modified_secs)
                        .then_with(|| ka.cmp(kb))
                }
            })
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.path.cmp(&b.path))
    };
    if keyed.len() > cap {
        keyed.select_nth_unstable_by(cap, cmp);
        keyed.truncate(cap);
    }
    keyed.sort_by(cmp);
    keyed.into_iter().map(|(_, entry)| entry).collect()
}

/// Display label of a stack folder: its last path component, or the path itself
/// for drive roots (`C:\`).
pub fn stack_label(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    std::path::Path::new(trimmed)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map_or_else(|| path.trim().to_owned(), str::to_owned)
}

/// Hover tooltip `"{label} ({count})"`, or the bare label when the folder is unreadable.
pub fn stack_tooltip(label: &str, count: Option<usize>) -> String {
    match count {
        Some(count) => format!("{label} ({count})"),
        None => label.to_owned(),
    }
}

/// True when a cached `(read_at, count)` pair is still fresh.
pub fn stack_count_fresh(cached: Option<(Instant, usize)>, now: Instant) -> bool {
    cached.is_some_and(|(at, _)| now.saturating_duration_since(at) < STACK_COUNT_TTL)
}

/// Appends `folder` to the stack list unless it is already present (case-insensitive).
pub fn add_stack_folder(folders: &mut Vec<String>, folder: &str) -> bool {
    let trimmed = folder.trim();
    if trimmed.is_empty() || folders.iter().any(|f| f.eq_ignore_ascii_case(trimmed)) {
        return false;
    }
    folders.push(trimmed.to_owned());
    true
}
