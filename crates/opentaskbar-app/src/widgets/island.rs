// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(
    clippy::duration_suboptimal_units,
    clippy::redundant_closure_for_method_calls
)]
use crate::widgets::*;

pub fn action_row(id: u32, title: impl Into<String>, badge: Option<String>) -> FlyoutBlock {
    FlyoutBlock::ActionRow {
        id,
        title: title.into(),
        subtitle: None,
        badge,
        icon: None,
        destructive: false,
    }
}

pub const GROUPS_FLYOUT_ACTION_BASE: u32 = 100;
pub const GROUPS_FLYOUT_ICON_PX: u32 = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupFlyoutAction {
    LaunchGroup(usize),
    LaunchMember(String),
}

pub fn apps_folder_aumid_from_spec(spec: &str) -> Option<&str> {
    const PREFIX: &str = "shell:appsfolder\\";
    let trimmed = spec.trim();
    if trimmed.len() > PREFIX.len()
        && trimmed.as_bytes()[..PREFIX.len()].eq_ignore_ascii_case(PREFIX.as_bytes())
    {
        let id = trimmed[PREFIX.len()..].trim();
        if !id.is_empty() {
            return Some(id);
        }
    }
    None
}

pub use opentaskbar_widgets::prettify_app_stem;

pub fn app_group_member_title(member_path: &str) -> String {
    let trimmed = member_path.trim();
    if let Some(aumid) = apps_folder_aumid_from_spec(trimmed) {
        if let Some(packaged) = pins::resolve_packaged_app(aumid)
            && !packaged.name.trim().is_empty()
        {
            return packaged.name;
        }
        let raw = aumid.split('!').next().unwrap_or(aumid);
        let cleaned = raw.split('_').next().unwrap_or(raw);
        let short = cleaned.rsplit('.').next().unwrap_or(cleaned).trim();
        if !short.is_empty() {
            return prettify_app_stem(short);
        }
    }
    if trimmed.to_ascii_lowercase().contains(r"\windowsapps\")
        && let Some(aumid) = pins::resolve_windowsapps_aumid(trimmed)
        && let Some(packaged) = pins::resolve_packaged_app(&aumid)
        && !packaged.name.trim().is_empty()
    {
        return packaged.name;
    }
    let stem = std::path::Path::new(trimmed)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(trimmed);
    prettify_app_stem(stem)
}

pub fn resolve_app_group_member_icon(member_path: &str) -> Option<FlyoutIcon> {
    let trimmed = member_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut candidates = Vec::with_capacity(2);
    if trimmed.to_ascii_lowercase().contains(r"\windowsapps\")
        && let Some(aumid) = pins::resolve_windowsapps_aumid(trimmed)
    {
        candidates.push(format!("shell:AppsFolder\\{aumid}"));
    }
    candidates.push(trimmed.to_owned());

    for cand in &candidates {
        if let Some(raw) = icon_cache::read_cached_raw(cand) {
            return Some(FlyoutIcon {
                width: raw.width,
                height: raw.height,
                bgra: raw.pixels.to_vec(),
            });
        }
    }
    for cand in &candidates {
        if let Some((width, height, bgra)) =
            icon_cache::lookup_memory_cached(cand, GROUPS_FLYOUT_ICON_PX)
        {
            return Some(FlyoutIcon {
                width,
                height,
                bgra,
            });
        }
    }
    icon_cache::resolve_first_valid(&candidates, GROUPS_FLYOUT_ICON_PX).map(
        |(width, height, bgra)| FlyoutIcon {
            width,
            height,
            bgra,
        },
    )
}

pub fn group_member_matches_running_window(
    member_path: &str,
    window: &opentaskbar_shell::tracker::RunningWindow,
) -> bool {
    let member = member_path.trim();
    if member.is_empty() {
        return false;
    }
    let w_exe = window.exe_path.trim();
    let is_frame_host = w_exe
        .to_ascii_lowercase()
        .ends_with("applicationframehost.exe");
    if !w_exe.is_empty() && !is_frame_host && w_exe.eq_ignore_ascii_case(member) {
        return true;
    }
    let w_aumid = window.aumid.trim();
    if let Some(member_aumid) = apps_folder_aumid_from_spec(member) {
        if !w_aumid.is_empty() && w_aumid.eq_ignore_ascii_case(member_aumid) {
            return true;
        }
        if !w_exe.is_empty()
            && w_exe.to_ascii_lowercase().contains(r"\windowsapps\")
            && pins::resolve_windowsapps_aumid(w_exe)
                .is_some_and(|resolved| resolved.eq_ignore_ascii_case(member_aumid))
        {
            return true;
        }
    }
    !w_aumid.is_empty()
        && member.to_ascii_lowercase().contains(r"\windowsapps\")
        && pins::resolve_windowsapps_aumid(member)
            .is_some_and(|resolved| resolved.eq_ignore_ascii_case(w_aumid))
}

pub fn build_app_groups_flyout_spec(
    groups: &[DockAppGroup],
    running_windows: &[opentaskbar_shell::tracker::RunningWindow],
    is_dark: bool,
    mut resolve_icon: impl FnMut(&str) -> Option<FlyoutIcon>,
) -> (FlyoutSpec, Vec<GroupFlyoutAction>) {
    let pal = design::palette(is_dark);
    let mut blocks = Vec::new();
    let mut actions = Vec::new();

    for (group_idx, group) in groups.iter().enumerate() {
        if group_idx > 0 {
            blocks.push(FlyoutBlock::Separator);
        }
        let has_members = !group.executable_paths.is_empty();
        let launch_all_id = has_members.then(|| {
            let id = GROUPS_FLYOUT_ACTION_BASE + actions.len() as u32;
            actions.push(GroupFlyoutAction::LaunchGroup(group_idx));
            id
        });
        let group_title = if group.name.trim().is_empty() {
            loc::t("AppGroups")
        } else {
            group.name.clone()
        };
        blocks.push(FlyoutBlock::StatusHeader {
            title: group_title,
            status_label: loc::t_fmt(
                "AppGroupAppsCount",
                &[&group.executable_paths.len().to_string()],
            ),
            status_color: pal.widget_accent,
            action_id: launch_all_id,
            action_label: launch_all_id.map(|_| loc::t("Open")),
        });
        for member in &group.executable_paths {
            let member_id = GROUPS_FLYOUT_ACTION_BASE + actions.len() as u32;
            actions.push(GroupFlyoutAction::LaunchMember(member.clone()));
            let is_running = running_windows
                .iter()
                .any(|w| group_member_matches_running_window(member, w));
            blocks.push(FlyoutBlock::ActionRow {
                id: member_id,
                title: app_group_member_title(member),
                subtitle: None,
                badge: is_running.then(|| loc::t("Active")),
                icon: resolve_icon(member),
                destructive: false,
            });
        }
    }

    if blocks.is_empty() {
        blocks.push(FlyoutBlock::Note(loc::t("WidgetGroupsHint")));
    }

    (
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("AppGroups"),
            subtitle: None,
            width_dips: 316.0,
            blocks,
        },
        actions,
    )
}

/// Copies diagnostics text to the Windows clipboard without showing a console window.
pub fn copy_to_clipboard(text: &str) {
    use std::os::windows::process::CommandExt;
    let escaped = text.replace('\'', "''");
    let script = format!("Set-Clipboard -Value '{escaped}'");
    let _ = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x0800_0000)
        .spawn();
}

/// `QuickSettingsWidget` radio state labels: `Loading`, `Unavailable`, `On`, `Off`.
pub fn radio_label(on: bool, loading: bool) -> String {
    if loading {
        loc::t("AiUsageStatusLoading")
    } else if on {
        loc::t("QuickOn")
    } else {
        loc::t("QuickOff")
    }
}

/// Applies a settings-controlled alias ID so rename/alias entries are resolved consistently.
pub fn resolved_widget_id(id: &str, settings: &DockSettings) -> String {
    let canonical = canonical_widget_id(id).to_owned();
    let aliases = setting_value(settings, "WidgetAliases");
    aliases
        .and_then(|v| v.as_object().cloned())
        .and_then(|m| {
            m.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(id))
                .and_then(|(_, v)| v.as_str())
                .map(str::to_owned)
        })
        .unwrap_or(canonical)
}

pub fn parse_ai_usage_ring(value: &serde_json::Value) -> Option<AiUsageRing> {
    if let Ok(ring) = serde_json::from_value::<AiUsageRing>(value.clone()) {
        return Some(ring);
    }
    let text = value.as_str()?.trim().to_ascii_lowercase();
    match text.as_str() {
        "highest" => Some(AiUsageRing::Highest),
        "session" | "5h" | "1h" => Some(AiUsageRing::Session),
        "weekly" | "7d" | "30d" | "monthly" => Some(AiUsageRing::Weekly),
        _ => None,
    }
}

/// Resolves the effective `AiUsageRing` for `provider_id`, checking optional per-provider
/// overrides in `settings.extra["AiUsageRingOverrides"][canonical_id]` before falling back
/// to `settings.ai_usage_ring`.
pub fn resolved_ai_usage_ring(settings: &DockSettings, provider_id: &str) -> AiUsageRing {
    let canonical_id = canonical_widget_id(provider_id);
    if let Some(overrides) = setting_value(settings, "AiUsageRingOverrides")
        && let Some(map) = overrides.as_object()
        && let Some(ring) = map
            .iter()
            .find(|(k, _)| {
                k.eq_ignore_ascii_case(canonical_id)
                    || canonical_widget_id(k).eq_ignore_ascii_case(canonical_id)
            })
            .and_then(|(_, v)| parse_ai_usage_ring(v))
    {
        return ring;
    }
    settings.ai_usage_ring
}

pub fn is_session_window_label(label: &str) -> bool {
    matches!(
        label.trim().to_ascii_lowercase().as_str(),
        "5h" | "1h" | "session"
    )
}

pub fn is_weekly_window_label(label: &str) -> bool {
    let lower = label.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "7d" | "30d" | "weekly" | "monthly")
        || lower == loc::t("AiUsageMonthly").to_ascii_lowercase()
}

pub fn order_ai_windows(
    windows: &[telemetry::AiWindowData],
    ring: AiUsageRing,
) -> Vec<telemetry::AiWindowData> {
    let mut ordered = windows.to_vec();
    match ring {
        AiUsageRing::Highest => {
            ordered.sort_by(|a, b| b.used.total_cmp(&a.used));
        }
        AiUsageRing::Session => {
            ordered.sort_by_key(|w| usize::from(!is_session_window_label(&w.label)));
        }
        AiUsageRing::Weekly => {
            ordered.sort_by_key(|w| {
                if w.label.eq_ignore_ascii_case("7d") {
                    0usize
                } else if is_weekly_window_label(&w.label) {
                    1usize
                } else {
                    2usize
                }
            });
        }
    }
    ordered
}

/// The catalog's `WeatherUnit` override wins over the typed setting. The old flyout applied
/// this override while the chip/tooltip did not; both now read the same effective unit.
pub fn weather_unit(settings: &DockSettings) -> opentaskbar_core::settings::TemperatureUnit {
    use opentaskbar_core::settings::TemperatureUnit;
    match setting_str(settings, "WeatherUnit").as_deref() {
        Some(value)
            if value.eq_ignore_ascii_case("fahrenheit")
                || value.eq_ignore_ascii_case("f")
                || value == "°F" =>
        {
            TemperatureUnit::Fahrenheit
        }
        Some(_) => TemperatureUnit::Celsius,
        None => settings.weather_unit,
    }
}

/// One source for chip, flyout and tooltip temperature strings: `(temp, feels-like, today range)`.
pub fn weather_display(
    snap: &telemetry::WeatherCache,
    settings: &DockSettings,
) -> (String, String, String) {
    let unit = weather_unit(settings);
    let temp = snap.temp_c_val.map_or_else(
        || snap.temp_c.clone(),
        |c| telemetry::format_temperature(c, unit),
    );
    let feels = snap.feels_like_c_val.map_or_else(
        || snap.feels_like.clone(),
        |c| telemetry::format_temperature(c, unit),
    );
    let range = match (snap.today_hi_c, snap.today_lo_c) {
        (Some(hi), Some(lo)) => format!(
            "{} / {}",
            telemetry::format_temperature(hi, unit),
            telemetry::format_temperature(lo, unit)
        ),
        _ => snap.today_range.clone(),
    };
    (temp, feels, range)
}

/// Native Windows 10/11 `Segoe Fluent Icons` weather glyph.
pub const fn weather_icon_glyph(kind: WeatherKind) -> u16 {
    match kind {
        WeatherKind::Storm => 0xE945,  // LightningBolt
        WeatherKind::Snow => 0xE9CA,   // Frigid / Snowflake
        WeatherKind::Rain => 0xEB42,   // Drop / Rain
        WeatherKind::Cloudy => 0xE753, // Cloud
        WeatherKind::Clear => 0xE706,  // Brightness / Sun
    }
}

/// Semantic accent color for weather glyphs (warm amber sun, cool sky rain, frost snow,
/// slate cloud, amber storm) adapted for Dark and Light contrast.
pub fn weather_icon_color(kind: WeatherKind, is_dark: bool) -> Rgb {
    let pal = design::palette(is_dark);
    match kind {
        WeatherKind::Storm => pal.warning,
        WeatherKind::Clear => {
            if is_dark {
                (0xf5, 0xb9, 0x52)
            } else {
                (0xd9, 0x77, 0x06)
            }
        }
        WeatherKind::Rain => {
            if is_dark {
                (0x60, 0xa5, 0xfa)
            } else {
                (0x25, 0x63, 0xeb)
            }
        }
        WeatherKind::Snow => {
            if is_dark {
                (0x93, 0xc5, 0xfd)
            } else {
                (0x02, 0x84, 0xc7)
            }
        }
        WeatherKind::Cloudy => {
            if is_dark {
                (0x94, 0xa3, 0xb8)
            } else {
                (0x47, 0x55, 0x69)
            }
        }
    }
}

/// `platform::core_audio::list_devices(false)` adapter. Assumed shape is `(id, display_name)`;
/// keeping the conversion in one place makes a signature change a one-line fix.
pub fn audio_output_devices() -> Vec<(String, String)> {
    crate::platform::core_audio::list_devices(false)
}

/// Capture endpoints for the Audio flyout's input device selector.
pub fn audio_input_devices() -> Vec<(String, String)> {
    crate::platform::core_audio::list_devices(true)
}

/// Maps a Quick Settings `IconBar` shortcut ID to its `ms-settings:` URI.
pub fn shortcut_uri(id: u32) -> &'static str {
    match id {
        100 => "ms-settings:network-wifi",
        101 => "ms-settings:bluetooth",
        102 => "ms-settings:nightlight",
        103 => "ms-settings:network-airplanemode",
        104 => "ms-settings:network-cellular",
        105 => "ms-settings:display",
        106 => "ms-settings:screenrotation",
        107 => "ms-settings:batterysaver",
        108 => "ms-settings:crossdevice",
        109 => "ms-settings:easeofaccess-closedcaptioning",
        110 => "ms-settings:quiethours",
        111 => "ms-settings:camera",
        112 => "ms-settings:easeofaccess-hearingaids",
        113 => "ms-settings:display-advanced",
        114 => "ms-settings:network-mobilehotspot",
        115 => "ms-settings:easeofaccess",
        116 => "ms-settings:taskbar",
        _ => "ms-settings:",
    }
}

/// Number of reference Control Center shortcut tiles in the Quick Settings flyout.
pub const QUICK_SETTINGS_SHORTCUT_COUNT: u32 = 17;

// Make a long resume tick cost at most two focus/break cycles. FocusSession::tick
// still owns phase transitions and chime selection at the ends of the span.
pub fn advance_focus(session: &mut FocusSession, elapsed_secs: u64) -> FocusEvent {
    let cycle_secs = session
        .focus_minutes
        .saturating_add(session.break_minutes)
        .saturating_mul(60);
    if !session.running || cycle_secs == 0 || elapsed_secs <= cycle_secs {
        return session.tick(elapsed_secs);
    }
    let first_event = session.tick(cycle_secs);
    let left = elapsed_secs - cycle_secs;
    // Leave one nonempty tail so tick handles exact phase boundaries, including zero breaks.
    let cycles = (left - 1) / cycle_secs;
    if cycles > 0 {
        session.sessions_completed = session.sessions_completed.saturating_add(cycles);
        session.focus_minutes_total = session
            .focus_minutes_total
            .saturating_add(session.focus_minutes.saturating_mul(cycles));
        let completed_before_phase = session
            .sessions_completed
            .saturating_sub(u64::from(session.phase == FocusPhase::Break));
        session.session_number = completed_before_phase % session.sessions_target.max(1) + 1;
    }
    let last_event = session.tick(left - cycles * cycle_secs);
    if first_event == FocusEvent::None {
        last_event
    } else {
        first_event
    }
}

impl WidgetRuntime {
    /// Exposes the hover coordinator's public API (WS-D already reaches it via the pub field).
    pub fn hover(&self) -> &WidgetHoverCoordinator {
        &self.hover
    }

    /// Builds the dynamic-island expanded details payload for the media widget.
    pub fn island_media_details(&self) -> MediaDetails {
        let snap = self.media_snapshot();
        media_ext::get_details(&snap, self.audio_vol, self.audio_muted)
    }

    pub(crate) fn island_detail_row(
        label: impl Into<String>,
        value: impl Into<String>,
        progress: Option<f32>,
    ) -> IslandDetailRow {
        IslandDetailRow {
            label: label.into(),
            value: value.into(),
            progress: progress
                .filter(|p| p.is_finite())
                .map(|p| p.clamp(0.0, 1.0)),
        }
    }

    pub(crate) fn cached_ai_provider_detected(&mut self, provider_id: &'static str) -> bool {
        const AI_DETECT_TTL: Duration = Duration::from_secs(5);
        if let Some(&(checked, detected)) = self.ai_detected_cache.get(provider_id)
            && checked.elapsed() < AI_DETECT_TTL
        {
            return detected;
        }
        let detected = telemetry::ai_provider_detected(provider_id);
        self.ai_detected_cache
            .insert(provider_id, (Instant::now(), detected));
        detected
    }

    pub(crate) fn cached_audio_detail(&mut self) -> (Option<String>, Option<(u32, bool)>) {
        if let Some(ref cache) = self.audio_detail_cache
            && cache.checked.elapsed() < POLL_TTL
        {
            return (cache.out_name.clone(), cache.mic);
        }
        let out_name = telemetry::default_audio_device_name(false);
        let mic = telemetry::get_mic_state();
        self.audio_detail_cache = Some(AudioDetailCache {
            checked: Instant::now(),
            out_name: out_name.clone(),
            mic,
        });
        (out_name, mic)
    }

    pub(crate) fn cached_keyboard_layouts(&mut self) -> Vec<(isize, String, String)> {
        const KB_LAYOUTS_TTL: Duration = Duration::from_secs(2);
        if let Some(ref cache) = self.keyboard_layouts_cache
            && cache.checked.elapsed() < KB_LAYOUTS_TTL
        {
            return cache.layouts.clone();
        }
        let layouts = telemetry::installed_keyboard_layouts();
        self.keyboard_layouts_cache = Some(KeyboardLayoutsCache {
            checked: Instant::now(),
            layouts: layouts.clone(),
        });
        layouts
    }

    pub(crate) fn island_detail_action(
        id: impl Into<String>,
        label: impl Into<String>,
        primary: bool,
    ) -> IslandDetailAction {
        IslandDetailAction {
            id: id.into(),
            label: label.into(),
            primary,
        }
    }

    pub(crate) fn build_ai_island_detail(
        &mut self,
        ai: &telemetry::AiProviderMeta,
        settings: &DockSettings,
    ) -> IslandDetailSpec {
        let snap = self
            .ai_usage
            .lock()
            .ok()
            .and_then(|g| g.providers.get(ai.id).cloned())
            .unwrap_or_default();
        let full = self.ai_full_detail(ai.id);
        let ring = resolved_ai_usage_ring(settings, ai.id);
        let ordered = order_ai_windows(&snap.windows, ring);

        let detected = snap.has_cred || self.cached_ai_provider_detected(ai.id);
        let headline = if let Some(bal) = &snap.balance_text {
            bal.clone()
        } else if let Some(w) = ordered.first() {
            format!(
                "{} · {}",
                w.label,
                format_percent((design::remaining_quota_ratio(w.used) * 100.0).round() as u32)
            )
        } else if detected {
            loc::t("AiUsageConfigured")
        } else {
            loc::t("AiUsageStatusSignIn")
        };

        let subtitle = full
            .as_ref()
            .and_then(|f| f.plan.clone())
            .or_else(|| snap.plan.clone())
            .unwrap_or_else(|| ai.name.to_owned());

        let mut rows: Vec<IslandDetailRow> = ordered
            .iter()
            .take(4)
            .map(|w| {
                let pct =
                    format_percent((design::remaining_quota_ratio(w.used) * 100.0).round() as u32);
                let val = if w.reset_text.trim().is_empty() || w.reset_text == "—" {
                    pct
                } else {
                    format!("{pct} · {}", w.reset_text)
                };
                Self::island_detail_row(
                    w.label.clone(),
                    val,
                    Some(design::remaining_quota_ratio(w.used)),
                )
            })
            .collect();

        if rows.is_empty()
            && let Some(bal) = &snap.balance_text
        {
            rows.push(Self::island_detail_row(
                loc::t("AiUsageBalance"),
                bal.clone(),
                snap.credit_ratio,
            ));
        }
        if let Some(full) = &full {
            rows.extend(
                full.balance_rows.iter().map(|(label, value)| {
                    Self::island_detail_row(label.clone(), value.clone(), None)
                }),
            );
        }
        if rows.is_empty() {
            rows.push(Self::island_detail_row(
                loc::t("WidgetDetailStatus"),
                if detected {
                    loc::t("AiUsageConfigured")
                } else {
                    loc::t("AiUsageStatusSignIn")
                },
                None,
            ));
        }
        rows.truncate(4);

        IslandDetailSpec {
            widget_id: ai.id.to_owned(),
            title: widget_name(ai.id),
            headline,
            subtitle,
            rows,
            actions: vec![
                Self::island_detail_action("refresh", loc::t("AiUsageRefresh"), true),
                Self::island_detail_action("open_dashboard", loc::t("AiUsageOpenDashboard"), false),
            ],
            has_full_flyout: widget_has_flyout(ai.id),
        }
    }

    /// Universal Dynamic Island expanded detail spec for every built-in and custom widget.
    pub fn island_detail_spec(
        &mut self,
        widget_id: &str,
        settings: &DockSettings,
    ) -> IslandDetailSpec {
        let canonical = if custom_widgets::is_custom(widget_id) {
            widget_id.to_owned()
        } else {
            canonical_widget_id(widget_id).to_owned()
        };
        let id = canonical.as_str();
        let title = widget_name(id);
        let has_full_flyout = widget_has_flyout(id);
        fn row(l: impl Into<String>, v: impl Into<String>, r: Option<f32>) -> IslandDetailRow {
            WidgetRuntime::island_detail_row(l, v, r)
        }
        fn act(
            id: impl Into<String>,
            label: impl Into<String>,
            primary: bool,
        ) -> IslandDetailAction {
            WidgetRuntime::island_detail_action(id, label, primary)
        }
        let dash_or = |s: &str| {
            if s.is_empty() {
                "—".to_owned()
            } else {
                s.to_owned()
            }
        };
        let run_label = |running: bool| {
            loc::t(if running {
                "WidgetDetailRunning"
            } else {
                "WidgetDetailPaused"
            })
        };
        let vol_label = |vol: u32, muted: bool| {
            if muted {
                loc::t("AudioMuted")
            } else {
                format_percent(vol)
            }
        };
        let make_spec = |headline, subtitle, rows, actions| IslandDetailSpec {
            widget_id: canonical.clone(),
            title: title.clone(),
            headline,
            subtitle,
            rows,
            actions,
            has_full_flyout,
        };

        if let Some(widget) = telemetry::DeveloperWidget::from_id(id) {
            return super::developer::island(widget, settings);
        }
        if custom_widgets::is_custom(id) {
            let chip = custom_widgets::chip(id);
            let details = custom_widgets::details(id);
            let headline = chip.as_ref().map_or_else(
                || {
                    if custom_widgets::error(id).is_some() {
                        "—".to_owned()
                    } else {
                        "…".to_owned()
                    }
                },
                |c| c.value.clone(),
            );
            let subtitle = chip.as_ref().map_or_else(
                || custom_widgets::error(id).unwrap_or_else(|| loc::t("AiUsageStatusLoading")),
                |c| c.label.clone(),
            );
            let mut rows: Vec<IslandDetailRow> = details
                .into_iter()
                .take(4)
                .map(|(k, v)| row(k, v, None))
                .collect();
            if rows.is_empty() {
                rows.push(row(
                    loc::t("WidgetDetailStatus"),
                    headline.clone(),
                    chip.and_then(|c| c.ratio),
                ));
            }
            return make_spec(
                headline,
                subtitle,
                rows,
                vec![act("refresh", loc::t("AiUsageRefresh"), false)],
            );
        }

        if let Some(ai) = telemetry::ai_provider_meta(id) {
            return self.build_ai_island_detail(ai, settings);
        }
        if id == "prayer" {
            let configured = settings.prayer_location().is_some();
            let actions = vec![act(
                "refresh",
                loc::t(if configured {
                    "AiUsageRefresh"
                } else {
                    "PrayerChooseCity"
                }),
                true,
            )];
            if let Some(moment) = self.prayer_moment(settings)
                && let Some(cache) = self.prayer_cache(settings)
            {
                let day = &cache.days[moment.next_day_index];
                let time = |p| {
                    let (utc, o) = day.event(p);
                    telemetry::format_prayer_time(utc, o, settings.clock_24_hour)
                };
                return make_spec(
                    time(moment.next),
                    format!("{} · {}", loc::t("PrayerNext"), moment.next.localized()),
                    telemetry::PrayerPeriod::ALL
                        .into_iter()
                        .map(|p| row(p.localized(), time(p), None))
                        .collect(),
                    actions,
                );
            }
            return make_spec(
                "—".to_owned(),
                loc::t(if !configured {
                    "PrayerChooseCity"
                } else if self.prayer_fetching() {
                    "PrayerStatusFetching"
                } else {
                    "PrayerUnavailable"
                }),
                vec![],
                actions,
            );
        }

        let mut spec = match id {
            "clock" => {
                let info = telemetry::local_clock_info();
                let (time, date) = telemetry::format_clock(&info, settings);
                let (day, _, _, left) = day_progress_metrics();
                let date_val = if date.is_empty() {
                    info.short_date.clone()
                } else {
                    date
                };
                make_spec(
                    time,
                    info.full_date,
                    vec![
                        row(loc::t("Today"), date_val, None),
                        row(
                            loc::t("WidgetDetailDay"),
                            format!("{} · {}", info.tz_name, info.tz_label),
                            None,
                        ),
                        row(
                            loc::t("DayProgressDay"),
                            format!(
                                "{} · {}",
                                day_progress_percent_text(day),
                                loc::t_fmt("DayProgressRemaining", &[&left.to_string()])
                            ),
                            Some(day),
                        ),
                    ],
                    vec![act("open_settings", loc::t("LauncherDateTime"), false)],
                )
            }
            "weather" => {
                let snap = self
                    .weather
                    .lock()
                    .ok()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                let (temp, feels, range) = weather_display(&snap, settings);
                let city = if snap.city.is_empty() {
                    settings.weather_city.clone()
                } else {
                    snap.city.clone()
                };
                let cond = if snap.condition.is_empty() {
                    loc::t("WeatherUnavailable")
                } else {
                    snap.condition.clone()
                };
                let wind = snap.formatted_wind(weather_unit(settings));
                make_spec(
                    if snap.temp_c.is_empty() {
                        "—".to_owned()
                    } else {
                        temp
                    },
                    if city.is_empty() {
                        cond
                    } else {
                        format!("{city} · {cond}")
                    },
                    vec![
                        row(
                            loc::t("FeelsLikeLabel"),
                            if snap.feels_like.is_empty() {
                                "—".to_owned()
                            } else {
                                feels
                            },
                            None,
                        ),
                        row(loc::t("WeatherHumidity"), dash_or(&snap.humidity), None),
                        row(loc::t("WeatherWind"), dash_or(&wind), None),
                        row(loc::t("WeatherToday"), dash_or(&range), None),
                    ],
                    vec![act("refresh", loc::t("AiUsageRefresh"), true)],
                )
            }
            "dayprogress" => {
                let (day, week, year, left) = day_progress_metrics();
                make_spec(
                    day_progress_percent_text(day),
                    loc::t_fmt("DayProgressRemaining", &[&left.to_string()]),
                    vec![
                        row(
                            loc::t("DayProgressDay"),
                            day_progress_percent_text(day),
                            Some(day),
                        ),
                        row(
                            loc::t("DayProgressWeek"),
                            day_progress_percent_text(week),
                            Some(week),
                        ),
                        row(
                            loc::t("DayProgressYear"),
                            day_progress_percent_text(year),
                            Some(year),
                        ),
                    ],
                    Vec::new(),
                )
            }
            "stopwatch" => {
                let state = run_label(self.stopwatch_running);
                let mut rows = vec![row(loc::t("WidgetDetailState"), state.clone(), None)];
                if self.stopwatch_laps.is_empty() {
                    rows.push(row(loc::t("StopwatchLap"), loc::t("StopwatchNoLaps"), None));
                } else {
                    for (i, &(secs, cs)) in self.stopwatch_laps.iter().rev().take(3).enumerate() {
                        let num = self.stopwatch_laps.len() - i;
                        rows.push(row(
                            format!("{} #{num:02}", loc::t("StopwatchLap")),
                            format_mm_ss_cs(secs, cs),
                            None,
                        ));
                    }
                }
                make_spec(
                    format_mm_ss_cs(self.stopwatch_secs, self.stopwatch_cs),
                    state,
                    rows,
                    vec![
                        act(
                            "toggle",
                            loc::t(if self.stopwatch_running {
                                "TimedWidgetPause"
                            } else {
                                "TimedWidgetStart"
                            }),
                            true,
                        ),
                        act("lap", loc::t("StopwatchLap"), false),
                        act("reset", loc::t("Reset"), false),
                    ],
                )
            }
            "countdown" => {
                let ratio = if self.countdown_total_secs > 0 {
                    (self.countdown_remaining_secs as f32 / self.countdown_total_secs as f32)
                        .clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let state = run_label(self.countdown_running);
                make_spec(
                    format_mm_secs(self.countdown_remaining_secs),
                    state.clone(),
                    vec![
                        row(
                            loc::t("WidgetCountdown"),
                            format!(
                                "{} / {}",
                                format_mm_secs(self.countdown_remaining_secs),
                                format_mm_secs(self.countdown_total_secs)
                            ),
                            Some(ratio),
                        ),
                        row(loc::t("WidgetDetailState"), state, None),
                    ],
                    vec![
                        act(
                            "toggle",
                            loc::t(if self.countdown_running {
                                "TimedWidgetPause"
                            } else {
                                "TimedWidgetStart"
                            }),
                            true,
                        ),
                        act(
                            "add_1m",
                            format!("+{}", loc::t_fmt("CountdownMinutesShort", &["1"])),
                            false,
                        ),
                        act("reset", loc::t("Reset"), false),
                    ],
                )
            }
            "focus" => {
                self.focus.with_mut(|s| s.sync_from_settings(settings));
                self.sync_focus_mirrors();
                let snap = self.focus.snapshot();
                make_spec(
                    format_mm_secs(snap.remaining_secs),
                    snap.status_text(),
                    vec![
                        row(
                            snap.phase.label(),
                            format_mm_secs(snap.remaining_secs),
                            Some(snap.progress_ratio()),
                        ),
                        row(
                            loc::t("FocusSessionsLabel"),
                            format!("{}/{}", snap.session_number, snap.sessions_target),
                            Some(snap.session_number as f32 / snap.sessions_target.max(1) as f32),
                        ),
                        row(loc::t("WidgetDetailState"), run_label(snap.running), None),
                    ],
                    vec![
                        act(
                            "toggle",
                            loc::t(if snap.running {
                                "FocusPause"
                            } else {
                                "FocusStart"
                            }),
                            true,
                        ),
                        act("skip", loc::t("FocusSkip"), false),
                        act("reset", loc::t("FocusReset"), false),
                    ],
                )
            }
            "stats" => {
                let (_, used_gib, total_gib) = telemetry::sample_ram_info();
                let mut rows = vec![
                    row(
                        loc::t("Cpu"),
                        format_percent(self.cpu_pct),
                        Some(self.cpu_pct as f32 / 100.0),
                    ),
                    row(
                        loc::t("Memory"),
                        format!(
                            "{} ({used_gib:.1}/{total_gib:.0} GB)",
                            format_percent(self.ram_pct)
                        ),
                        Some(self.ram_pct as f32 / 100.0),
                    ),
                ];
                if gpu_metrics_visible(self.gpu_samples, self.gpu_misses) {
                    rows.push(row(
                        loc::t("Gpu"),
                        format_percent(self.gpu_pct),
                        Some(self.gpu_pct as f32 / 100.0),
                    ));
                }
                if let Some(c) = self.gpu_temp_c {
                    rows.push(row(
                        loc::t("GpuTemperature"),
                        telemetry::format_temperature(f64::from(c), weather_unit(settings)),
                        Some(c as f32 / 100.0),
                    ));
                }
                make_spec(
                    loc::t_fmt(
                        "StatsCpuRamSummary",
                        &[&format_percent(self.cpu_pct), &format_percent(self.ram_pct)],
                    ),
                    format!("{} · {}", loc::t("StatsUptime"), self.stats_uptime),
                    rows,
                    vec![
                        act("refresh", loc::t("AiUsageRefresh"), false),
                        act("taskmgr", loc::t("TaskManager"), false),
                    ],
                )
            }
            "netspeed" => {
                let running = self.speedtest.state().is_running();
                let down = network_speed_text(self.net.rx_bps);
                let up = network_speed_text(self.net.tx_bps);
                make_spec(
                    format!("↓ {down} · ↑ {up}"),
                    if self.net.adapter_name.is_empty() {
                        self.speedtest.state().label()
                    } else {
                        self.net.adapter_name.clone()
                    },
                    vec![
                        row(loc::t("NetworkDownload"), down, None),
                        row(loc::t("NetworkUpload"), up, None),
                        row(
                            loc::t("NetworkSessionReceived"),
                            network_total_text(self.net.session_rx, self.net.rx_bps.is_some()),
                            None,
                        ),
                        row(
                            loc::t("NetworkSessionSent"),
                            network_total_text(self.net.session_tx, self.net.tx_bps.is_some()),
                            None,
                        ),
                    ],
                    vec![
                        act(
                            "speedtest",
                            loc::t(if running {
                                "SpeedTestCancel"
                            } else {
                                "SpeedTestStart"
                            }),
                            true,
                        ),
                        act("network_settings", loc::t("NetworkSettings"), false),
                    ],
                )
            }
            "battery" => {
                let b = sample_battery();
                let status = if !b.has_battery {
                    loc::t("WidgetDetailNoBattery")
                } else if b.charging {
                    loc::t("Charging")
                } else if b.on_ac {
                    loc::t_fmt("BatteryPluggedIn", &[&b.percent.to_string()])
                } else {
                    loc::t("WidgetDetailOnBattery")
                };
                let mut rows = vec![
                    row(
                        loc::t("WidgetDetailCharge"),
                        if b.has_battery {
                            format_percent(b.percent)
                        } else {
                            "—".to_owned()
                        },
                        b.has_battery.then_some(b.percent as f32 / 100.0),
                    ),
                    row(loc::t("WidgetDetailStatus"), status.clone(), None),
                ];
                if let Some(secs) = b
                    .life_secs
                    .filter(|&s| b.has_battery && !b.on_ac && s >= 60)
                {
                    rows.push(row(
                        loc::t("Battery"),
                        loc::t_fmt(
                            "StatsUptimeHoursFormat",
                            &[
                                &(secs / 3600).to_string(),
                                &format!("{:02}", (secs % 3600) / 60),
                            ],
                        ),
                        None,
                    ));
                }
                make_spec(
                    if b.has_battery {
                        format_percent(b.percent)
                    } else {
                        loc::t("BatteryUnavailable")
                    },
                    status,
                    rows,
                    vec![act("power_settings", loc::t("BatterySaver"), false)],
                )
            }
            "bluetoothbattery" => {
                let ignored = setting_string_list(settings, "IgnoredWirelessDevices");
                let poll_secs = wireless_poll_secs(settings);
                let low = setting_i64(
                    settings,
                    "WirelessBatteryLowThreshold",
                    i64::from(settings.wireless_battery_low_threshold.max(0)),
                )
                .max(0);
                let devices: Vec<BluetoothBatteryDevice> = self
                    .bt_battery
                    .lock()
                    .ok()
                    .map(|g| {
                        g.devices
                            .iter()
                            .filter(|d| !bt_is_ignored(&ignored, d))
                            .take(4)
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                // Last-known rows are labelled "(cached)" instead of looking live.
                let shown_percent = |d: &BluetoothBatteryDevice| {
                    if d.is_live() {
                        format_percent(d.percent)
                    } else {
                        loc::t_fmt("WirelessBatteryStale", &[&format_percent(d.percent)])
                    }
                };
                let headline = devices.first().map_or_else(
                    || loc::t("BluetoothNoDevices"),
                    |d| format!("{} · {}", d.name, shown_percent(d)),
                );
                let mut rows: Vec<IslandDetailRow> = devices
                    .iter()
                    .map(|d| {
                        row(
                            d.name.clone(),
                            shown_percent(d),
                            Some(d.percent as f32 / 100.0),
                        )
                    })
                    .collect();
                if rows.is_empty() {
                    rows.push(row(
                        loc::t("BluetoothDevices"),
                        loc::t("WirelessBatteryNoDevices"),
                        None,
                    ));
                }
                make_spec(
                    headline,
                    loc::t_fmt(
                        "WirelessBatterySubtitle",
                        &[&poll_secs.to_string(), &low.to_string()],
                    ),
                    rows,
                    vec![
                        act("refresh", loc::t("WirelessBatteryRefresh"), true),
                        act(
                            "bluetooth_settings",
                            loc::t("QuickBluetoothSettings"),
                            false,
                        ),
                    ],
                )
            }
            "storage" => {
                let drives = self.poll_snapshot.fixed_drives();
                let headline = drives.first().map_or_else(
                    || loc::t("StorageNoFixedDrives"),
                    |d| format!("{}: {}", d.letter, d.format_capacity_pair()),
                );
                let mut rows: Vec<IslandDetailRow> = drives
                    .iter()
                    .take(4)
                    .map(|d| {
                        let used = (d.total_gb - d.free_gb).max(0.0);
                        row(
                            format!("{}:", d.letter),
                            d.format_capacity_pair(),
                            Some((used / d.total_gb.max(1.0)) as f32),
                        )
                    })
                    .collect();
                if rows.is_empty() {
                    rows.push(row(
                        loc::t("WidgetStorage"),
                        loc::t("StorageNoFixedDrives"),
                        None,
                    ));
                }
                make_spec(
                    headline,
                    loc::t("WidgetStorage"),
                    rows,
                    vec![act("explorer", loc::t("OpenFileExplorer"), false)],
                )
            }
            "media" => {
                let snap = self.media_snapshot();
                let has_media = !snap.title.is_empty();
                let subtitle = if !has_media {
                    loc::t("MediaStartPlaybackHint")
                } else if !snap.artist.is_empty() {
                    snap.artist
                } else {
                    media_ext::match_aumid_app_name(&snap.source_app_id).unwrap_or_default()
                };
                make_spec(
                    if has_media {
                        snap.title
                    } else {
                        loc::t("MediaNothingPlaying")
                    },
                    subtitle,
                    Vec::new(),
                    vec![
                        act("prev", loc::t("MediaPrevious"), false),
                        act("play_pause", loc::t("MediaPlayPause"), true),
                        act("next", loc::t("MediaNext"), false),
                    ],
                )
            }
            "audio" => {
                let (cached_out_name, cached_mic) = self.cached_audio_detail();
                let out_name = cached_out_name.unwrap_or_else(|| loc::t("Speakers"));
                let vol_text = vol_label(self.audio_vol, self.audio_muted);
                let mut rows = vec![
                    row(
                        loc::t("AudioOutput"),
                        vol_text.clone(),
                        Some(self.audio_vol as f32 / 100.0),
                    ),
                    row(loc::t("WidgetDetailDevice"), out_name.clone(), None),
                ];
                if let Some((in_vol, in_muted)) = cached_mic {
                    rows.push(row(
                        loc::t("AudioInput"),
                        vol_label(in_vol, in_muted),
                        Some(in_vol as f32 / 100.0),
                    ));
                }
                make_spec(
                    vol_text,
                    out_name,
                    rows,
                    vec![
                        act(
                            "mute",
                            loc::t(if self.audio_muted {
                                "AudioUnmute"
                            } else {
                                "AudioMute"
                            }),
                            true,
                        ),
                        act("vol_down", "-5%", false),
                        act("vol_up", "+5%", false),
                    ],
                )
            }
            "quicksettings" => make_spec(
                title.clone(),
                format!(
                    "{}: {}",
                    loc::t("WiFi"),
                    radio_label(self.wifi_on, self.radio_loading)
                ),
                vec![
                    row(
                        loc::t("WiFi"),
                        radio_label(self.wifi_on, self.radio_loading),
                        None,
                    ),
                    row(
                        loc::t("Bluetooth"),
                        radio_label(self.bluetooth_on, self.radio_loading),
                        None,
                    ),
                    row(
                        loc::t("NightLight"),
                        loc::t(if self.night_light_on {
                            "QuickOn"
                        } else {
                            "QuickOff"
                        }),
                        None,
                    ),
                    row(
                        loc::t("Volume"),
                        vol_label(self.audio_vol, self.audio_muted),
                        Some(self.audio_vol as f32 / 100.0),
                    ),
                ],
                vec![
                    act("wifi", loc::t("WiFi"), self.wifi_on),
                    act("bluetooth", loc::t("Bluetooth"), self.bluetooth_on),
                    act("nightlight", loc::t("NightLight"), self.night_light_on),
                ],
            ),
            "keyboard" => {
                let code = self.current_keyboard_code();
                let layouts = self.cached_keyboard_layouts();
                let active_name = layouts
                    .iter()
                    .find(|(_, c, _)| c == &code)
                    .map_or_else(|| code.clone(), |(_, _, d)| d.clone());
                let mut rows: Vec<IslandDetailRow> = layouts
                    .iter()
                    .take(4)
                    .map(|(_, c, d)| row(c.clone(), d.clone(), None))
                    .collect();
                if rows.is_empty() {
                    rows.push(row(code.clone(), active_name.clone(), None));
                }
                make_spec(
                    code,
                    active_name,
                    rows,
                    vec![act("next_layout", loc::t("WidgetKeyboardLayout"), true)],
                )
            }
            "stacks" => {
                let mut rows: Vec<IslandDetailRow> = settings
                    .stack_folders
                    .iter()
                    .take(4)
                    .map(|path| {
                        let name = std::path::Path::new(path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(path);
                        row(loc::t("FolderLabel"), name, None)
                    })
                    .collect();
                if rows.is_empty() {
                    rows.push(row(
                        loc::t("FolderStacks"),
                        loc::t("WidgetStacksHint"),
                        None,
                    ));
                }
                make_spec(
                    loc::t_fmt("FolderCount", &[&settings.stack_folders.len().to_string()]),
                    loc::t("FolderStacks"),
                    rows,
                    Vec::new(),
                )
            }
            "groups" => {
                let mut rows: Vec<IslandDetailRow> = settings
                    .app_groups
                    .iter()
                    .take(4)
                    .map(|g| {
                        row(
                            g.name.clone(),
                            loc::t_fmt(
                                "AppGroupAppsCount",
                                &[&g.executable_paths.len().to_string()],
                            ),
                            None,
                        )
                    })
                    .collect();
                if rows.is_empty() {
                    rows.push(row(loc::t("AppGroups"), loc::t("WidgetGroupsHint"), None));
                }
                make_spec(
                    loc::t_fmt("GroupCount", &[&settings.app_groups.len().to_string()]),
                    loc::t("AppGroups"),
                    rows,
                    Vec::new(),
                )
            }
            _ => make_spec(
                title.clone(),
                loc::t("WidgetDetails"),
                vec![row(loc::t("WidgetDetailStatus"), title.clone(), None)],
                Vec::new(),
            ),
        };
        spec.rows.truncate(4);
        spec.actions.truncate(3);
        spec
    }

    /// Dispatches a quick action emitted from a Dynamic Island expanded detail card.
    pub fn handle_island_detail_action(
        &mut self,
        widget_id: &str,
        action_id: &str,
        settings: &DockSettings,
    ) -> bool {
        let id = if custom_widgets::is_custom(widget_id) {
            widget_id
        } else {
            canonical_widget_id(widget_id)
        };
        if custom_widgets::is_custom(id) {
            if action_id == "refresh" {
                custom_widgets::poll_widget(id, settings);
                return true;
            }
            return false;
        }
        if let Some(ai) = telemetry::ai_provider_meta(id) {
            return match action_id {
                "refresh" => {
                    self.renew_claude_session_on_click(ai.id);
                    telemetry::refresh_ai_provider(&self.ai_usage, ai.id, true);
                    self.refresh_ai_full(ai.id);
                    true
                }
                "open_dashboard" => {
                    pins::launch(ai.dashboard_url.to_owned());
                    true
                }
                _ => false,
            };
        }
        match (id, action_id) {
            ("prayer", "refresh") => {
                if settings.prayer_location().is_some() {
                    self.request_prayer_manual_refresh(settings);
                } else {
                    crate::dock::spawn_settings_for_widget("prayer");
                }
                true
            }
            ("clock", "open_settings") => {
                pins::launch("ms-settings:dateandtime".to_owned());
                true
            }
            ("weather", "refresh") => {
                telemetry::refresh_weather(&self.weather, &settings.weather_city, true);
                self.weather_retry_at = Some(Instant::now() + Duration::from_secs(30 * 60));
                true
            }
            ("stopwatch", "toggle") => {
                self.stopwatch_running = !self.stopwatch_running;
                true
            }
            ("stopwatch", "lap") => {
                self.stopwatch_laps
                    .push((self.stopwatch_secs, self.stopwatch_cs));
                true
            }
            ("stopwatch", "reset") => {
                self.stopwatch_running = false;
                self.stopwatch_secs = 0;
                self.stopwatch_cs = 0;
                self.stopwatch_debt_secs = 0.0;
                self.stopwatch_laps.clear();
                true
            }
            ("countdown", "toggle") => {
                if self.countdown_remaining_secs == 0 {
                    self.countdown_remaining_secs = self.countdown_total_secs;
                }
                self.countdown_running = !self.countdown_running;
                true
            }
            ("countdown", "add_1m") => {
                self.countdown_total_secs =
                    self.countdown_total_secs.saturating_add(60).min(1440 * 60);
                self.countdown_remaining_secs = self
                    .countdown_remaining_secs
                    .saturating_add(60)
                    .min(1440 * 60);
                true
            }
            ("countdown", "add_5m") => {
                self.countdown_total_secs =
                    self.countdown_total_secs.saturating_add(300).min(1440 * 60);
                self.countdown_remaining_secs = self
                    .countdown_remaining_secs
                    .saturating_add(300)
                    .min(1440 * 60);
                true
            }
            ("countdown", "reset") => {
                self.countdown_running = false;
                self.countdown_remaining_secs = self.countdown_total_secs;
                true
            }
            ("focus", "toggle") => {
                self.focus.with_mut(|s| s.toggle());
                self.sync_focus_mirrors();
                true
            }
            ("focus", "skip") => {
                let event = self.focus.with_mut(|s| {
                    s.skip_phase();
                    FocusEvent::PhaseEnded(s.phase)
                });
                if matches!(event, Some(FocusEvent::PhaseEnded(_))) {
                    play_break_chime();
                }
                self.sync_focus_mirrors();
                true
            }
            ("focus", "reset") => {
                self.focus.with_mut(|s| s.reset());
                self.sync_focus_mirrors();
                true
            }
            ("stats", "refresh") => {
                (self.cpu_pct, self.ram_pct) = self.stats.sample();
                self.stats_uptime = telemetry::system_uptime_string();
                self.invalidate_top_processes();
                true
            }
            ("stats", "taskmgr") => {
                pins::launch("taskmgr.exe".to_owned());
                true
            }
            ("netspeed", "speedtest") => {
                if self.speedtest.state().is_running() {
                    self.speedtest.cancel();
                } else {
                    self.start_speedtest(settings);
                }
                true
            }
            ("netspeed", "network_settings") => {
                pins::launch("ms-settings:network".to_owned());
                true
            }
            ("battery", "power_settings") => {
                pins::launch("ms-settings:batterysaver".to_owned());
                true
            }
            ("bluetoothbattery", "refresh") => {
                self.refresh_bluetooth_devices_forced(settings);
                true
            }
            ("bluetoothbattery", "bluetooth_settings") => {
                pins::launch("ms-settings:bluetooth".to_owned());
                true
            }
            ("storage", "explorer") => {
                pins::launch("explorer.exe".to_owned());
                true
            }
            ("media", "prev") => {
                self.dispatch_media_command(VK_MEDIA_PREV_TRACK);
                true
            }
            ("media", "play_pause") => {
                self.dispatch_media_command(VK_MEDIA_PLAY_PAUSE);
                true
            }
            ("media", "next") => {
                self.dispatch_media_command(VK_MEDIA_NEXT_TRACK);
                true
            }
            ("audio", "mute") => {
                toggle_audio_mute();
                (self.audio_vol, self.audio_muted) = get_audio_state();
                self.tooltip_text = None;
                true
            }
            ("audio", "vol_down") => {
                adjust_audio_volume(-5);
                (self.audio_vol, self.audio_muted) = get_audio_state();
                self.tooltip_text = None;
                true
            }
            ("audio", "vol_up") => {
                adjust_audio_volume(5);
                (self.audio_vol, self.audio_muted) = get_audio_state();
                self.tooltip_text = None;
                true
            }
            ("audio", "sound_settings") => {
                pins::launch("ms-settings:sound".to_owned());
                true
            }
            ("quicksettings", "wifi") => {
                self.toggle_radio("wifi");
                true
            }
            ("quicksettings", "bluetooth") => {
                self.toggle_radio("bluetooth");
                true
            }
            ("quicksettings", "nightlight") => {
                if telemetry::toggle_night_light() {
                    self.night_light_on =
                        telemetry::read_night_light().unwrap_or(!self.night_light_on);
                    self.last_night_light_check = Some(Instant::now());
                } else {
                    pins::launch("ms-settings:nightlight".to_owned());
                }
                true
            }
            ("keyboard", "next_layout") => {
                self.cycle_keyboard_layout(true);
                true
            }
            _ => false,
        }
    }
}
