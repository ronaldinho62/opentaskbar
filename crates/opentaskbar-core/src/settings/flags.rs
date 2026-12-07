use crate::settings::*;

pub fn default_language() -> String {
    crate::i18n::system_language()
}

pub fn default_font_size() -> f32 {
    13.0
}

pub fn is_disabled_hotkey(value: &str) -> bool {
    let value = value.trim();
    value.is_empty()
        || value.eq_ignore_ascii_case("Disabled")
        || value.eq_ignore_ascii_case("Backspace")
        || value.eq_ignore_ascii_case("Esc")
        || value.eq_ignore_ascii_case("Escape")
}

pub fn default_true() -> bool {
    true
}

pub fn default_burn_in_shift_minutes() -> i32 {
    30
}

pub const MARKETS_PRIMARY_SYMBOLS: [&str; 5] = ["BTC", "ETH", "USDTRY", "EURTRY", "GOLD"];

pub fn default_markets_primary_symbol() -> String {
    "BTC".to_owned()
}

pub fn default_dynamic_island_opacity() -> f64 {
    0.9
}

pub const DEFAULT_GLASS_BLUR_SIGMA: f64 = 9.0;
pub const DEFAULT_GLASS_SATURATION: f64 = 1.32;
pub const DEFAULT_GLASS_EDGE_GLOW: f64 = 0.88;
/// Shell-style split-island gap in DIPs (theme gallery slice T1).
pub const DEFAULT_ISLAND_GAP_DIPS: i32 = 14;
/// Shell-style icon bubble fill opacity (theme gallery slice T1).
pub const DEFAULT_ICON_CONTAINER_OPACITY: f64 = 0.35;
/// Default monthly revenue goal in USD for the Total Revenue finance widget.
pub const DEFAULT_FINANCE_MONTHLY_GOAL_USD: f64 = 15_000.0;
pub const FINANCE_MONTHLY_GOAL_MIN_USD: f64 = 1.0;
pub const FINANCE_MONTHLY_GOAL_MAX_USD: f64 = 100_000_000.0;

pub fn default_finance_monthly_goal_usd() -> f64 {
    DEFAULT_FINANCE_MONTHLY_GOAL_USD
}

pub fn default_glass_blur_sigma() -> f64 {
    DEFAULT_GLASS_BLUR_SIGMA
}

pub fn default_glass_saturation() -> f64 {
    DEFAULT_GLASS_SATURATION
}

pub fn default_glass_edge_glow() -> f64 {
    DEFAULT_GLASS_EDGE_GLOW
}

pub fn default_island_gap_dips() -> i32 {
    DEFAULT_ISLAND_GAP_DIPS
}

pub fn default_icon_container_opacity() -> f64 {
    DEFAULT_ICON_CONTAINER_OPACITY
}

/// Default strength of the glass readability limit (see `DockSettings::glass_readability`).
pub const DEFAULT_GLASS_READABILITY: f64 = 0.5;

pub fn default_glass_readability() -> f64 {
    DEFAULT_GLASS_READABILITY
}

/// Maps a per-surface opacity (`0.0..=1.0`, default `0.90`) into Clear Crystal's
/// neutral glass tint alpha so default `0.90` lands on the verified Clear Crystal
/// sweet spot (`0.12` dark / `0.18` light) while remaining user-adjustable.
pub fn clear_crystal_tint_alpha(surface_opacity: f64, is_dark: bool) -> f32 {
    let op = if surface_opacity.is_finite() {
        surface_opacity.clamp(0.0, 1.0) as f32
    } else {
        0.9
    };
    let scale = if is_dark { 0.135 } else { 0.20 };
    (op * scale).clamp(0.0, 0.65)
}

/// `SystemMeters` is written as `"Cpu, Memory, Gpu"` by `JsonStringEnumConverter`, while older
/// builds used a numeric bitmask. Accept both; keep the retired CPU-temperature bit slot unused.
pub fn deserialize_stats_meters<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<u32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Meters {
        Bits(u32),
        Names(String),
    }

    fn bit_for(name: &str) -> u32 {
        match name.trim().to_ascii_lowercase().as_str() {
            "cpu" => 1,
            "memory" => 2,
            "battery" => 4,
            "cputemperature" | "cpu temperature" => 0,
            "gpu" => 16,
            "gputemperature" | "gpu temperature" => 32,
            "all" => 1 | 2 | 16 | 32,
            _ => 0,
        }
    }

    let value = Meters::deserialize(deserializer).map_err(|_| {
        serde::de::Error::custom("StatsMeters must be a bitmask or a comma-separated flag list")
    })?;
    Ok(match value {
        Meters::Bits(bits) => bits & !(1 << 3),
        Meters::Names(names) => names
            .split(',')
            .fold(0u32, |bits, name| bits | bit_for(name)),
    })
}

/// Accepts `AppLanguageConverter` values: BCP 47 strings, legacy English names and numeric codes.
pub fn deserialize_language<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<String, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let candidate = match value {
        Value::String(text) => match text.to_ascii_lowercase().as_str() {
            "turkish" => "tr-TR".to_owned(),
            "english" => "en-US".to_owned(),
            "japanese" => "ja-JP".to_owned(),
            _ => text,
        },
        Value::Number(number) => match number.as_u64() {
            Some(0) => "tr-TR".to_owned(),
            Some(2) => "ja-JP".to_owned(),
            _ => "en-US".to_owned(),
        },
        _ => default_language(),
    };
    Ok(if crate::i18n::is_supported(&candidate) {
        candidate
    } else {
        default_language()
    })
}

pub fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

pub const DYNAMIC_ISLAND_ALL_DISPLAYS: &str = "*";

/// reference property names that the port exposes under a different Rust field name. `save_to` writes
/// both spellings so a settings.json written by Rust is readable by the reference build as well; the
/// reference-facing spelling wins when both appear in a file that is loaded again (that is the key the
/// reference build owns, so a conflict must not silently reverse a value written by reference).
pub const SETTINGS_ALIAS_PAIRS: [(&str, &str); 6] = [
    ("EnabledWidgets", "Widgets"),
    ("ShowClockWidget", "ShowClock"),
    ("ShowSystemStatsWidget", "ShowSystemStats"),
    ("FocusMode", "FocusModeEnabled"),
    ("UserPinnedBackgroundApps", "PinnedTrayIcons"),
    ("DynamicIslandEnable", "DynamicIslandEnabled"),
];

/// Collapses the double-spelled keys written by `save_to`. Serde rejects a JSON object that maps
/// two keys onto the same struct field, so exactly one spelling is kept before deserialization.
/// The reference-facing key wins: `settings.json` is a shared file and reference writes that spelling.
pub fn dedupe_written_aliases(map: &mut Map<String, Value>) {
    for (canonical, reference) in SETTINGS_ALIAS_PAIRS {
        if map.contains_key(reference) {
            map.remove(canonical);
        }
    }
    // `FullWidth` is a bool in Rust; reference persists the same value as the `DockLayout` enum name.
    if map.contains_key("Layout") {
        map.remove("FullWidth");
    }
    if let Some(Value::Array(profiles)) = map.get_mut("Profiles") {
        for profile in profiles.iter_mut() {
            if let Value::Object(object) = profile
                && object.contains_key("Widgets")
            {
                object.remove("EnabledWidgets");
            }
        }
    }
}

/// Parses a `[Flags]` enum string such as `"Claude, Codex"`. Shared by serde and by the raw
/// legacy-JSON migration so both paths recognize the same comma-separated spellings.
pub fn parse_flag_names_text(text: &str, names: &[(u32, &str)], all: u32) -> Option<u32> {
    let mut bits = 0u32;
    for token in text.split(',').map(str::trim) {
        if token.is_empty() || token.eq_ignore_ascii_case("None") {
            continue;
        }
        if token.eq_ignore_ascii_case("All") {
            bits |= all;
            continue;
        }
        let (bit, _) = names
            .iter()
            .find(|(_, name)| name.eq_ignore_ascii_case(token))?;
        bits |= *bit;
    }
    Some(bits)
}

pub fn parse_flag_names<'de, D>(
    deserializer: D,
    names: &[(u32, &str)],
    all: u32,
) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    match Value::deserialize(deserializer)? {
        // Saturate instead of truncating: `1 + (1 << 32)` must not become a valid Claude bit.
        Value::Number(number) => {
            Ok(u32::try_from(number.as_u64().unwrap_or(0)).unwrap_or(u32::MAX))
        }
        Value::Null => Ok(0),
        Value::String(text) => parse_flag_names_text(&text, names, all)
            .ok_or_else(|| D::Error::custom("unknown flag name in settings")),
        _ => Err(D::Error::custom("flags must be a number or enum string")),
    }
}

pub fn write_flag_names<S>(
    value: &u32,
    serializer: S,
    names: &[(u32, &str)],
    all: u32,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let text = if *value == 0 {
        "None".to_owned()
    } else if *value == all {
        "All".to_owned()
    } else {
        names
            .iter()
            .filter(|(bit, _)| value & *bit != 0)
            .map(|(_, name)| *name)
            .collect::<Vec<_>>()
            .join(", ")
    };
    serializer.serialize_str(&text)
}

pub fn deserialize_ai_providers<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    parse_flag_names(deserializer, &AI_PROVIDER_NAMES, ai_providers::ALL)
}

pub fn serialize_ai_providers<S>(value: &u32, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    write_flag_names(value, serializer, &AI_PROVIDER_NAMES, ai_providers::ALL)
}

/// Drops flag tokens and bit slots that no longer belong to any provider so an old
/// `AiUsageProviders` value cannot fail deserialization or `validate()`.
pub fn sanitize_ai_provider_flags(map: &mut Map<String, Value>) {
    let Some(value) = map.get_mut("AiUsageProviders") else {
        return;
    };
    match value {
        Value::Number(number) => {
            if let Some(bits) = number.as_u64() {
                let kept = bits & !u64::from(ai_providers::RETIRED_BIT);
                if kept != bits {
                    *number = serde_json::Number::from(kept);
                }
            }
        }
        Value::String(text) => {
            let kept: Vec<&str> = text
                .split(',')
                .map(str::trim)
                .filter(|token| {
                    token.is_empty()
                        || token.eq_ignore_ascii_case("None")
                        || token.eq_ignore_ascii_case("All")
                        || AI_PROVIDER_NAMES
                            .iter()
                            .any(|(_, name)| token.eq_ignore_ascii_case(name))
                })
                .collect();
            let replacement = if kept.is_empty() {
                "None".to_owned()
            } else {
                kept.join(", ")
            };
            if replacement != *text {
                *text = replacement;
            }
        }
        _ => {}
    }
}

pub fn resolve_hotkey_binding(custom: Option<&str>, choice: HotkeyChoice) -> Option<HotkeyBinding> {
    if custom.is_some_and(is_disabled_hotkey) {
        return None;
    }
    custom
        .filter(|text| !text.trim().is_empty())
        .and_then(crate::hotkey::parse)
        .or_else(|| HotkeyBinding::from_choice(choice))
}
