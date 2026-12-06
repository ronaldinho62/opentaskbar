use crate::widgets::*;

/// Locale-aware percentage formatting (`"{0}%"` in English, `"%{0}"` in Turkish, etc.).
pub fn format_percent(n: u32) -> String {
    loc::t_fmt("OpacityPercent", &[&n.to_string()])
}

/// Compact count for narrow widget chips.
pub(super) fn compact_count(value: u64) -> String {
    for (divisor, key) in [
        (1_000_000_000, "DeveloperCountB"),
        (1_000_000, "DeveloperCountM"),
        (1_000, "DeveloperCountK"),
    ] {
        if value >= divisor {
            let tenths = (value / (divisor / 100) + 5) / 10;
            let whole = tenths / 10;
            let digit = tenths % 10;
            let number = if digit == 0 {
                whole.to_string()
            } else {
                loc::t_fmt(
                    "DeveloperDecimal",
                    &[&whole.to_string(), &digit.to_string()],
                )
            };
            return loc::t_fmt(key, &[&number]);
        }
    }
    value.to_string()
}

/// Returns `true` when `weekday` is empty or already present inside `date` (e.g.
/// `"Fri, Nov 27"` + `"Fri"`), preventing duplicate weekday rendering on the Clock chip.
pub fn clock_weekday_is_redundant(date: &str, weekday: &str) -> bool {
    let wd = weekday.trim();
    if wd.is_empty() {
        return true;
    }
    date.to_lowercase().contains(&wd.to_lowercase())
}

/// Locale-aware percentage label for a `0.0..=1.0` day progress ratio.
pub fn day_progress_percent_text(ratio: f32) -> String {
    format_percent((ratio.clamp(0.0, 1.0) * 100.0).round() as u32)
}

pub fn network_speed_text(value: Option<u64>) -> String {
    value.map_or_else(|| loc::t("SystemDataUnavailable"), telemetry::format_speed)
}

pub fn network_total_text(value: Option<u64>, current_sample: bool) -> String {
    if current_sample {
        value.map_or_else(|| loc::t("SystemDataUnavailable"), telemetry::format_bytes)
    } else {
        loc::t("SystemDataUnavailable")
    }
}

/// A local time of day given in minutes, in the clock's 12/24-hour style.
pub fn time_of_day_text(minutes: u32, use_24_hour: bool) -> String {
    let (hour, minute) = ((minutes / 60) % 24, minutes % 60);
    if use_24_hour {
        return format!("{hour:02}:{minute:02}");
    }
    let suffix = loc::t(if hour < 12 { "ClockAm" } else { "ClockPm" });
    let hour_12 = match hour % 12 {
        0 => 12,
        value => value,
    };
    format!("{hour_12}:{minute:02} {suffix}")
}

pub fn battery_wave_phase_with_os(
    settings: &DockSettings,
    present: bool,
    charging: bool,
    elapsed: Duration,
    os_animations: bool,
) -> f32 {
    if present
        && charging
        && resolve_motion_policy(
            settings.animations_enabled,
            settings.focus_mode,
            os_animations,
        )
        .allows_motion()
    {
        (((elapsed.as_millis() % 1600) / 67) as f32) / 24.0
    } else {
        0.0
    }
}

pub fn battery_wave_phase(
    settings: &DockSettings,
    present: bool,
    charging: bool,
    elapsed: Duration,
) -> f32 {
    battery_wave_phase_with_os(
        settings,
        present,
        charging,
        elapsed,
        crate::platform::win32::client_area_animations_enabled(),
    )
}

/// CPU/RAM/GPU threshold coloring with a widget-specific base color.
pub fn threshold_color(pal: &design::Palette, pct: u32, base: Rgb) -> Rgb {
    if pct >= 90 {
        pal.danger
    } else if pct >= 75 {
        pal.warning
    } else {
        base
    }
}

pub fn ai_provider_color(id: &str) -> Rgb {
    ai_provider_color_for_theme(id, true)
}

/// Theme-aware brand color for AI usage chips: keeps vibrant hues in Dark mode and uses
/// high-contrast darkened shades in Light mode so logos never wash out on light glass.
pub fn ai_provider_color_for_theme(id: &str, is_dark: bool) -> Rgb {
    if is_dark {
        match id {
            "aiusage_claude" => (0xd9, 0x77, 0x57),
            "aiusage_codex" => (0x8d, 0x99, 0xff),
            "aiusage_opencode" => (0x58, 0xd8, 0xb2),
            "aiusage_copilot" => (0x9f, 0x9f, 0xf2),
            "aiusage_deepseek" => (0x4d, 0x6b, 0xfe),
            "aiusage_ollama" => (0xeb, 0xeb, 0xe9),
            "aiusage_kimi" => (0x73, 0xa8, 0xff),
            "aiusage_openrouter" => (0xb7, 0x9b, 0xf8),
            "aiusage_cursor"
            | "dev_resend"
            | "dev_github_notifications"
            | "dev_github_activity"
            | "dev_github_overview" => (0xf3, 0xf4, 0xf6),
            "dev_linear" => (0x7c, 0x86, 0xff),
            "dev_supabase" => (0x3e, 0xcf, 0x8e),
            "dev_leetcode" => (0xff, 0xa1, 0x16),
            _ => (0xaa, 0xb2, 0xc0),
        }
    } else {
        match id {
            "aiusage_claude" => (0xc2, 0x5a, 0x38),
            "aiusage_codex" | "dev_linear" => (0x4f, 0x46, 0xe5),
            "aiusage_opencode" | "dev_supabase" => (0x05, 0x96, 0x69),
            "aiusage_copilot" => (0x4f, 0x46, 0xe5),
            "aiusage_deepseek" => (0x25, 0x63, 0xeb),
            "aiusage_ollama" => (0x25, 0x25, 0x25),
            "aiusage_kimi" => (0x16, 0x4e, 0xc7),
            "aiusage_openrouter" => (0x7c, 0x3a, 0xed),
            "aiusage_cursor"
            | "dev_resend"
            | "dev_github_notifications"
            | "dev_github_activity"
            | "dev_github_overview" => (0x18, 0x18, 0x1b),
            "dev_leetcode" => (0xd9, 0x77, 0x06),
            _ => (0x47, 0x55, 0x69),
        }
    }
}
