//! Locale key-parity gate over the 14 frozen reference catalogs and the
//! 14 embedded Rust catalogs (formerly `scripts/check-locale-parity.ps1`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::repo_root;

const LANGS: [&str; 14] = [
    "de-DE", "en-US", "es-ES", "fr-FR", "it-IT", "ja-JP", "ko-KR", "nl-NL", "pl-PL", "pt-BR",
    "ru-RU", "tr-TR", "uk-UA", "zh-CN",
];
const EXPECTED_REFERENCE_KEYS: usize = 1046;
const EXPECTED_RUST_KEYS: usize = 2193;

const REQUIRED: &[&str] = &[
    "HudNumLockOn",
    "HudNumLockOff",
    "ErrorPinAppUnavailable",
    "ErrorPinBackgroundTargetEmpty",
    "ErrorSaveDockPin",
    "AppGroupDefaultName",
    "SettingsPageDisplaysDescription",
    "DisplayLayoutHeading",
    "DisplaySelectedHeading",
    "DisplayDockBehaviorHeading",
    "DisplayIslandBehaviorHeading",
    "DisplaySetMainDock",
    "DisplayMainDockBadge",
    "DisplayFollowPrimary",
    "DisplayIslandEnabled",
    "DisplayIslandEnabledDesc",
    "DisplayIslandPositionDesc",
    "DisplayIslandWidgets",
    "DisplayIslandWidgetsDesc",
    "DisplayOpenSettings",
    "DisplaySingleMonitorHint",
    "DisplayDisconnectedNote",
    "ErrorWidgetOpenFolder",
    "ErrorWidgetOpenEditor",
    "ErrorWidgetRemove",
    "DynamicIslandHorizontalPosition",
    "WidgetPreviewSampleData",
    "DynamicIslandReplaceVolumeOsd",
    "SettingDescDynamicIslandReplaceVolumeOsd",
    // Window picker and magnification labels.
    "WindowPickerTitle",
    "WindowPickerPrevious",
    "WindowPickerNext",
    "WindowPickerPage",
    "MagnificationExpandsDock",
    "MagnificationExpandsDockDescription",
    // Search, alignment, preview, focus and widget labels.
    "SearchNoResults",
    "ContentAlignStart",
    "ContentAlignCenter",
    "ContentAlignEnd",
    "PreviewDisabledHint",
    "FocusMinutesLabel",
    "FocusBreakMinutesLabel",
    "FocusSessionsLabel",
    "WidgetDensityCompact",
    "WidgetDensityFull",
    "AiUsageRingLabel",
    // New Rust workspace feature keys.
    "SpeedTestDownload",
    "SpeedTestUpload",
    "SpeedTestJitter",
    "SpeedTestResult",
    "SpeedTestRunning",
    "FocusBreakTitle",
    "FocusBreakStart",
    "FocusBreakSkip",
    "FocusBreakCountdown",
    "FocusBreakComplete",
    "FocusSession",
    "RadioWifi",
    "RadioBluetooth",
    "RadioOn",
    "RadioOff",
    "FullBackupInspect",
    "FullBackupContents",
    "ThemeEditorTitle",
    "ThemeEditorSave",
    "ThemeEditorReset",
    "ThemeEditorToken",
    "ThemeEditorAdvanced",
    "ThemeEditorAutosave",
    "SeekTo",
    "SeekLabel",
    "SeekDuration",
    "SeekUnavailable",
    "HardwareUnavailable",
    "StartMenuOpen",
    "StartMenuClose",
    "StartMenuToggle",
    "ProfileHiddenApps",
    "PlacementInWidgets",
    "OpenLocation",
    "GpuEngine",
    // Folder-stack context menu labels.
    "Downloads",
    "Documents",
    "DropdownSearchPlaceholder",
    "DropdownNoResults",
    "WeatherLocationUsed",
    "WeatherDetectLocation",
    "SettingDescWeatherDetectLocation",
    // Developer widgets.
    "WidgetCategoryDeveloper",
    "WidgetDevGitHubActivity",
    "WidgetDevGitHubOverview",
    "WidgetDevLeetCode",
    "DeveloperConfigure",
    "DeveloperAccessDenied",
    "DeveloperAccountNotFound",
    "DeveloperRateLimited",
    "DeveloperCached",
    "DeveloperHealthy",
    "DeveloperDays",
    "DeveloperSentWeek",
    "DeveloperDelivered",
    "DeveloperDeliveryRate",
    "DeveloperAssigned",
    "DeveloperInProgress",
    "DeveloperProjectRef",
    "DeveloperRequestsDay",
    "DeveloperUnread",
    "DeveloperWeek",
    "DeveloperStreak",
    "DeveloperOpenPulls",
    "DeveloperStars",
    "DeveloperSolved",
    "DeveloperEasy",
    "DeveloperMedium",
    "DeveloperHard",
    "DeveloperActiveDays",
    "DeveloperAccessToken",
    "DeveloperGitHubToken",
    "DeveloperUsername",
    "DeveloperInvalidInput",
    "DeveloperGitHubTokenHelp",
    "DeveloperPollingHelp",
    "WidgetDevResend",
    "WidgetDevLinear",
    "WidgetDevSupabase",
    "WidgetDevGitHub",
    "DeveloperCountK",
    "DeveloperCountM",
    "DeveloperCountB",
    "DeveloperDecimal",
    // Prayer Times widget.
    "WidgetPrayer",
    "PrayerChooseCity",
    "PrayerReminders",
    "SectionGlassEffect",
    "GlassBlurLabel",
    "GlassSaturationLabel",
    "GlassEdgeGlowLabel",
    "GlassPointerLightLabel",
    // OLED and display care.
    "SectionDisplayCare",
    "SurfaceTrueBlack",
    "OledReduceGlow",
    "OledReduceGlowHelp",
    "BurnInShift",
    "BurnInShiftHelp",
    "BurnInShiftInterval",
    "OledAutoTrigger",
    "OledAutoTriggerHelp",
    "OledLowBatteryThreshold",
    "OledAutoOnNightLight",
    "OledAutoOnNightLightHelp",
    "AmbientMode",
    "AmbientModeHelp",
    "AnimationFpsCap",
    "AnimationFpsCapHelp",
    "FpsUnlimited",
    // Theme gallery / shell-style slice T1.
    "ThemeGallery",
    "QuickThemeSwitcher",
    "ShellStyleLabel",
    "IslandGapLabel",
    "ThemePresetLiquidGlass2",
    "ThemePresetSimplyTransparent",
];

/// High-visibility labels that are already translated everywhere and must
/// never regress to the en-US text.
const HIGH_VISIBILITY: &[&str] = &[
    "SettingsPageDisplaysDescription",
    "DisplayLayoutHeading",
    "DisplaySelectedHeading",
    "DisplaySetMainDock",
    "DisplayMainDockBadge",
    "DisplayFollowPrimary",
    "DisplayIslandEnabled",
    "DisplayOpenSettings",
    "DynamicIslandReplaceVolumeOsd",
    "SettingDescDynamicIslandReplaceVolumeOsd",
    "Settings",
    "WindowPickerTitle",
    "WindowPickerPrevious",
    "WindowPickerNext",
    "WindowPickerPage",
    "MagnificationExpandsDock",
    "MagnificationExpandsDockDescription",
    "SearchNoResults",
    "ContentAlignCenter",
    "ContentAlignEnd",
    "PreviewDisabledHint",
    "FocusMinutesLabel",
    "FocusBreakMinutesLabel",
    "WidgetDensityCompact",
    "WidgetDensityFull",
    "AiUsageRingLabel",
    "SectionGlassEffect",
    "GlassBlurLabel",
    "GlassSaturationLabel",
    "GlassEdgeGlowLabel",
    "GlassPointerLightLabel",
    "SectionDisplayCare",
    "SurfaceTrueBlack",
    "OledReduceGlow",
    "OledReduceGlowHelp",
    "BurnInShift",
    "BurnInShiftHelp",
    "BurnInShiftInterval",
    "OledAutoTrigger",
    "OledAutoTriggerHelp",
    "OledLowBatteryThreshold",
    "OledAutoOnNightLight",
    "OledAutoOnNightLightHelp",
    "AmbientMode",
    "AmbientModeHelp",
    "AnimationFpsCap",
    "AnimationFpsCapHelp",
    "FpsUnlimited",
    "PlacementInWidgets",
    "OpenLocation",
    "GpuEngine",
    "DropdownSearchPlaceholder",
    "DropdownNoResults",
    "WeatherLocationUsed",
    "WidgetPanelHint",
    "WidgetPreviewFlyout",
    "WidgetFlyoutTrigger",
    "WidgetFlyoutTriggerClick",
    "WidgetFlyoutTriggerHover",
    "SpeedTestResult",
    "SpeedTestRunning",
    "FocusBreakTitle",
    "FocusBreakStart",
    "FocusBreakSkip",
    "FocusBreakCountdown",
    "FocusBreakComplete",
    "RadioOn",
    "RadioOff",
    "FullBackupInspect",
    "FullBackupContents",
    "ThemeEditorTitle",
    "ThemeEditorSave",
    "ThemeEditorReset",
    "ThemeEditorAdvanced",
    "SeekTo",
    "SeekDuration",
    "SeekUnavailable",
    "HardwareUnavailable",
    "StartMenuOpen",
    "StartMenuClose",
    "StartMenuToggle",
    "ProfileHiddenApps",
    "ErrorUpdateDockRunning",
    "ContentAlignmentDescription",
    "ErrorPinAppUnavailable",
    "ErrorPinBackgroundTargetEmpty",
    "ErrorSaveDockPin",
    "AppGroupDefaultName",
    "HudNumLockOn",
    "HudNumLockOff",
];

/// Bounded legacy debt: en-US-identical values that are still acceptable in
/// each translated catalog (units, placeholders, format examples, product names).
const ENGLISH_IDENTICAL_BUDGET: [(&str, usize); 13] = [
    ("de-DE", 177),
    ("es-ES", 214),
    ("fr-FR", 235),
    ("it-IT", 226),
    ("ja-JP", 200),
    ("ko-KR", 199),
    ("nl-NL", 249),
    ("pl-PL", 213),
    ("pt-BR", 223),
    ("ru-RU", 72),
    ("tr-TR", 58),
    ("uk-UA", 189),
    ("zh-CN", 194),
];

/// Nested catalog: category → key → value.
type Catalog = BTreeMap<String, BTreeMap<String, String>>;

fn catalog_paths(catalog: &Catalog) -> Vec<(String, &String)> {
    catalog
        .iter()
        .flat_map(|(category, group)| {
            group
                .iter()
                .map(move |(key, value)| (format!("{category}.{key}"), value))
        })
        .collect()
}

fn catalog_get<'a>(catalog: &'a Catalog, path: &str) -> Option<&'a String> {
    let (category, key) = path.split_once('.')?;
    catalog.get(category)?.get(key)
}

fn valid_key(key: &str) -> bool {
    key.bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic())
        && key.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn has_forbidden_char(value: &str) -> bool {
    value.chars().any(|ch| {
        let code = ch as u32;
        (code <= 0x08)
            || code == 0x0B
            || code == 0x0C
            || (0x0E..=0x1F).contains(&code)
            || (0x2500..=0x257F).contains(&code)
    })
}

fn placeholder_indices(value: &str) -> Result<Vec<usize>, String> {
    let mut indices = Vec::new();
    let mut rest = value;
    while let Some(start) = rest.find('{') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('}') else {
            return Err("unclosed placeholder".to_owned());
        };
        let token = &rest[..end];
        match token.parse::<usize>() {
            Ok(index) => indices.push(index),
            Err(_) => {
                return Err(format!("invalid placeholder {{{token}}}, expected {{N}}"));
            }
        }
        rest = &rest[end + 1..];
    }
    indices.sort_unstable();
    Ok(indices)
}

/// Regex-free validation of the flat map contract declared in `schemas/locale.schema.json`.
/// JSON Schema cannot express cross-file/per-key rules; those stay procedural below.
fn validate_schema(root: &Path, catalogs: &BTreeMap<&str, Catalog>, failures: &mut Vec<String>) {
    let schema_path = root.join("schemas/locale.schema.json");
    let raw = match fs::read_to_string(&schema_path) {
        Ok(raw) => raw,
        Err(error) => {
            failures.push(format!("Cannot read locale schema: {error}"));
            return;
        }
    };
    let schema: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(error) => {
            failures.push(format!("Invalid locale schema JSON: {error}"));
            return;
        }
    };
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        failures.push("Locale schema must declare type: object".to_owned());
    }
    let min = schema
        .get("minProperties")
        .and_then(Value::as_u64)
        .unwrap_or_default() as usize;
    let max_length = schema
        .get("additionalProperties")
        .and_then(|value| value.get("maxLength"))
        .and_then(Value::as_u64)
        .unwrap_or_default() as usize;

    let mut reference: Option<(&str, &Catalog)> = None;
    for (lang, catalog) in catalogs {
        let total: usize = catalog.values().map(BTreeMap::len).sum();
        if total < min {
            failures.push(format!("{lang}: schema minProperties {min}, got {total}"));
        }
        for (category, group) in catalog {
            if !crate::locale_groups::CATEGORIES.contains(&category.as_str()) {
                failures.push(format!("{lang}: unknown category `{category}`"));
            }
            for (key, value) in group {
                let path = format!("{category}.{key}");
                if !valid_key(key) {
                    failures.push(format!("{lang}/{path}: key breaks ^[A-Za-z][A-Za-z0-9]*$"));
                }
                if crate::locale_groups::category_for(key) != category {
                    failures.push(format!(
                        "{lang}/{path}: key belongs in category `{}`",
                        crate::locale_groups::category_for(key)
                    ));
                }
                if value.trim().is_empty() {
                    failures.push(format!("{lang}/{path}: schema minLength 1 violated"));
                }
                if value.chars().count() > max_length {
                    failures.push(format!(
                        "{lang}/{path}: schema maxLength {max_length} violated"
                    ));
                }
                if has_forbidden_char(value) {
                    failures.push(format!(
                        "{lang}/{path}: forbidden control/mojibake character"
                    ));
                }
                let mut indices = match placeholder_indices(value) {
                    Ok(indices) => indices,
                    Err(reason) => {
                        failures.push(format!("{lang}/{path}: {reason}"));
                        continue;
                    }
                };
                indices.sort_unstable();
                if let Some((_, english)) = reference
                    && let Some(expected) = catalog_get(english, &path)
                {
                    let mut expected_indices = placeholder_indices(expected).unwrap_or_default();
                    expected_indices.sort_unstable();
                    if indices != expected_indices {
                        failures.push(format!(
                            "{lang}/{path}: placeholder indices differ from en-US"
                        ));
                    }
                }
            }
        }
        // Keep every catalog visually diffable: identical key order to en-US.
        if *lang == "en-US" {
            reference = Some((lang, catalog));
        } else if let Some((_, english)) = reference {
            for ((category, key), (en_category, en_key)) in catalog
                .iter()
                .flat_map(|(c, g)| g.keys().map(move |k| (c, k)))
                .zip(
                    english
                        .iter()
                        .flat_map(|(c, g)| g.keys().map(move |k| (c, k))),
                )
            {
                if category != en_category || key != en_key {
                    failures.push(format!(
                        "{lang}: key order differs from en-US at {category}.{key}"
                    ));
                    break;
                }
            }
        }
    }
}

fn read_catalog(path: &Path) -> Result<Catalog, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let json: Value = serde_json::from_str(&text)
        .map_err(|error| format!("Invalid JSON in {}: {error}", path.display()))?;
    let object = json
        .as_object()
        .ok_or_else(|| format!("Catalog {} is not a JSON object", path.display()))?;
    let mut catalog = Catalog::new();
    for (category, group) in object {
        let group = group
            .as_object()
            .ok_or_else(|| format!("{}: category {category} is not an object", path.display()))?;
        let mut entries = BTreeMap::new();
        for (key, value) in group {
            let text = value.as_str().ok_or_else(|| {
                format!(
                    "{}: value of {category}.{key} is not a string",
                    path.display()
                )
            })?;
            entries.insert(key.clone(), text.to_owned());
        }
        catalog.insert(category.clone(), entries);
    }
    Ok(catalog)
}

fn validate_msix_languages(root: &Path) -> Result<(), String> {
    use std::collections::BTreeSet;
    let xml = fs::read_to_string(root.join("packaging/msix/AppxManifest.Rust.xml"))
        .map_err(|error| error.to_string())?;
    let doc = roxmltree::Document::parse(&xml).map_err(|error| error.to_string())?;
    let resources = doc
        .root_element()
        .children()
        .find(|node| node.has_tag_name("Resources"))
        .ok_or("missing MSIX Resources")?;
    let mut declared = BTreeSet::new();
    for node in resources
        .children()
        .filter(|node| node.has_tag_name("Resource"))
    {
        let language = node
            .attribute("Language")
            .ok_or("MSIX Resource has no language")?;
        if !declared.insert(language.to_ascii_lowercase()) {
            return Err(format!("duplicate MSIX language: {language}"));
        }
    }
    let mut embedded = BTreeSet::new();
    for entry in fs::read_dir(root.join("crates/opentaskbar-core/locales"))
        .map_err(|error| error.to_string())?
    {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().and_then(|extension| extension.to_str()) == Some("json") {
            let name = path
                .file_stem()
                .and_then(|name| name.to_str())
                .ok_or("invalid locale filename")?;
            embedded.insert(name.to_ascii_lowercase());
        }
    }
    let expected = LANGS
        .iter()
        .map(|language| language.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    if declared != expected || embedded != expected {
        return Err(format!(
            "MSIX and embedded locale mismatch: declared={declared:?}, embedded={embedded:?}"
        ));
    }
    Ok(())
}

pub fn run() -> Result<String, Vec<String>> {
    let root = repo_root();
    let reference_dir = root.join("tests/reference/locales");
    let rust_dir = root.join("crates/opentaskbar-core/locales");
    let mut failures = Vec::new();
    if let Err(error) = validate_msix_languages(&root) {
        failures.push(error);
    }
    let mut reference = BTreeMap::new();
    let mut rust = BTreeMap::new();

    for &lang in &LANGS {
        match read_catalog(&reference_dir.join(format!("{lang}.json"))) {
            Ok(catalog) => {
                reference.insert(lang, catalog);
            }
            Err(error) => failures.push(error),
        }
        match read_catalog(&rust_dir.join(format!("{lang}.json"))) {
            Ok(catalog) => {
                rust.insert(lang, catalog);
            }
            Err(error) => failures.push(error),
        }
    }

    let Some(reference_en) = reference.get("en-US") else {
        failures.push("Reference en-US catalog is unavailable".to_owned());
        return Err(failures);
    };
    let Some(rust_en) = rust.get("en-US") else {
        failures.push("Rust en-US catalog is unavailable".to_owned());
        return Err(failures);
    };

    validate_schema(&root, &reference, &mut failures);
    validate_schema(&root, &rust, &mut failures);

    if catalog_paths(reference_en).len() != EXPECTED_REFERENCE_KEYS {
        failures.push(format!(
            "Reference en-US has {} keys; expected {EXPECTED_REFERENCE_KEYS}",
            catalog_paths(reference_en).len()
        ));
    }
    if catalog_paths(rust_en).len() != EXPECTED_RUST_KEYS {
        failures.push(format!(
            "Rust en-US has {} keys; expected {EXPECTED_RUST_KEYS}",
            catalog_paths(rust_en).len()
        ));
    }

    for &lang in &LANGS {
        let Some(reference_catalog) = reference.get(lang) else {
            continue;
        };
        let Some(catalog) = rust.get(lang) else {
            continue;
        };
        if catalog_paths(reference_catalog).len() != EXPECTED_REFERENCE_KEYS {
            failures.push(format!(
                "Frozen reference catalog {lang} has {} keys; expected {EXPECTED_REFERENCE_KEYS}",
                catalog_paths(reference_catalog).len()
            ));
        }
        if catalog_paths(catalog).len() != EXPECTED_RUST_KEYS {
            failures.push(format!(
                "Rust catalog {lang} has {} keys; expected {EXPECTED_RUST_KEYS}",
                catalog_paths(catalog).len()
            ));
        }
        let ref_paths: Vec<String> = catalog_paths(reference_catalog)
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        if ref_paths
            != catalog_paths(reference_en)
                .into_iter()
                .map(|(path, _)| path)
                .collect::<Vec<_>>()
        {
            failures.push(format!("Frozen reference key set differs for {lang}"));
        }
        let paths: Vec<String> = catalog_paths(catalog)
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        if paths
            != catalog_paths(rust_en)
                .into_iter()
                .map(|(path, _)| path)
                .collect::<Vec<_>>()
        {
            failures.push(format!("Rust key set differs for {lang}"));
        }
        for &key in REQUIRED {
            if catalog_get(catalog, &crate::locale_groups::path_for(key)).is_none() {
                failures.push(format!("{lang} missing required key {key}"));
            }
        }
        if lang == "en-US" {
            continue;
        }
        for &key in HIGH_VISIBILITY {
            let path = crate::locale_groups::path_for(key);
            if let (Some(value), Some(english)) =
                (catalog_get(catalog, &path), catalog_get(rust_en, &path))
                && value == english
            {
                failures.push(format!(
                    "{lang} high-visibility key {key} regressed to the en-US text"
                ));
            }
        }
        let identical = catalog_paths(rust_en)
            .into_iter()
            .filter(|(path, english)| catalog_get(catalog, path) == Some(english))
            .count();
        let Some((_, budget)) = ENGLISH_IDENTICAL_BUDGET
            .iter()
            .find(|(tag, _)| *tag == lang)
        else {
            failures.push(format!("Missing en-US-identical budget for {lang}"));
            continue;
        };
        if identical > *budget {
            failures.push(format!(
                "{lang} has {identical} en-US-identical values; budget is {budget}"
            ));
        }
    }

    if !failures.is_empty() {
        return Err(failures);
    }
    Ok(format!(
        "Locale parity OK: {} frozen reference catalogs x {EXPECTED_REFERENCE_KEYS} keys; {} Rust catalogs x {EXPECTED_RUST_KEYS} keys; {} required keys present everywhere; {} high-visibility labels translated.",
        LANGS.len(),
        LANGS.len(),
        REQUIRED.len(),
        HIGH_VISIBILITY.len()
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn schema_shape_is_checked() {
        assert!(valid_key("WeatherCityProvince"));
        assert!(!valid_key("weather-city"));
        assert!(!valid_key("1Key"));
        assert!(has_forbidden_char("bo\u{2500}x"));
        assert!(!has_forbidden_char("Merhaba dünya"));
    }

    #[test]
    fn placeholder_rules_are_checked() {
        assert_eq!(placeholder_indices("Force quit {1} of {0}"), Ok(vec![0, 1]));
        assert!(placeholder_indices("{name}").is_err());
        assert!(placeholder_indices("{0} and {").is_err());
    }

    #[test]
    fn schema_file_declares_flat_map_contract() {
        let raw = fs::read_to_string(repo_root().join("schemas/locale.schema.json")).unwrap();
        let schema: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["additionalProperties"]["type"], "string");
        assert!(schema["minProperties"].as_u64().unwrap() >= 1046);
    }
}
