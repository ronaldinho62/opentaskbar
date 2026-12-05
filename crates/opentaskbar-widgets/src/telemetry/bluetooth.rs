use crate::telemetry::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BluetoothDeviceKind {
    Generic,
    Headphones,
    Mouse,
    Keyboard,
    Speaker,
    Watch,
    Phone,
    Gamepad,
}

impl BluetoothDeviceKind {
    /// Native Windows 11 `Segoe Fluent Icons` glyph matching each Bluetooth device category.
    pub const fn fluent_glyph(self) -> &'static str {
        match self {
            Self::Headphones => "\u{E7F6}",
            Self::Mouse => "\u{E962}",
            Self::Keyboard => "\u{E765}",
            Self::Speaker => "\u{E7F5}",
            Self::Watch => "\u{E916}",
            Self::Phone => "\u{E8EA}",
            Self::Gamepad => "\u{E7FC}",
            Self::Generic => "\u{E702}",
        }
    }

    /// UTF-16 code point matching [`Self::fluent_glyph`] for `FlyoutBlock::GlyphActionRow`.
    pub const fn fluent_glyph_u16(self) -> u16 {
        match self {
            Self::Headphones => 0xE7F6,
            Self::Mouse => 0xE962,
            Self::Keyboard => 0xE765,
            Self::Speaker => 0xE7F5,
            Self::Watch => 0xE916,
            Self::Phone => 0xE8EA,
            Self::Gamepad => 0xE7FC,
            Self::Generic => 0xE702,
        }
    }
}

/// Parses one kind-override value (`"mouse"`, `"headset"`, `"headphones"`, etc.).
/// `"auto"` or unknown values return `None` (meaning use automatic classification).
pub fn parse_bluetooth_kind_token(raw: &str) -> Option<BluetoothDeviceKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mouse" | "fare" => Some(BluetoothDeviceKind::Mouse),
        "headset" | "headphones" | "headphone" | "audio" | "kulaklık" | "kulaklik" => {
            Some(BluetoothDeviceKind::Headphones)
        }
        "keyboard" | "klavye" => Some(BluetoothDeviceKind::Keyboard),
        "gamepad" | "controller" => Some(BluetoothDeviceKind::Gamepad),
        "speaker" => Some(BluetoothDeviceKind::Speaker),
        "watch" => Some(BluetoothDeviceKind::Watch),
        "phone" => Some(BluetoothDeviceKind::Phone),
        _ => None,
    }
}

/// Serializes a manual kind override into the canonical token stored in
/// `settings.extra["WirelessBatteryKindOverrides"]`.
pub const fn bluetooth_kind_override_token(kind: BluetoothDeviceKind) -> &'static str {
    match kind {
        BluetoothDeviceKind::Mouse => "mouse",
        BluetoothDeviceKind::Headphones => "headset",
        BluetoothDeviceKind::Keyboard => "keyboard",
        BluetoothDeviceKind::Gamepad => "gamepad",
        BluetoothDeviceKind::Speaker => "speaker",
        BluetoothDeviceKind::Watch => "watch",
        BluetoothDeviceKind::Phone => "phone",
        BluetoothDeviceKind::Generic => "auto",
    }
}

/// Cycles a device's kind override: `Auto (None) -> Mouse -> Headset -> Auto (None)`.
pub const fn next_bluetooth_kind_override(
    current: Option<BluetoothDeviceKind>,
) -> Option<BluetoothDeviceKind> {
    match current {
        None => Some(BluetoothDeviceKind::Mouse),
        Some(BluetoothDeviceKind::Mouse) => Some(BluetoothDeviceKind::Headphones),
        Some(_) => None,
    }
}

/// Concise UI badge label for a device's kind override (`Auto` / `Mouse` / `Headset`).
pub fn bluetooth_kind_override_label(current: Option<BluetoothDeviceKind>) -> String {
    match current {
        None | Some(BluetoothDeviceKind::Generic) => loc::t("Automatic"),
        Some(BluetoothDeviceKind::Mouse) => loc::t("LauncherMouse"),
        Some(BluetoothDeviceKind::Headphones) => loc::t("WidgetDeviceHeadset"),
        Some(BluetoothDeviceKind::Keyboard) => loc::t("DynamicIslandShortKeyboard"),
        Some(BluetoothDeviceKind::Gamepad) => loc::t("WidgetDeviceGamepad"),
        Some(BluetoothDeviceKind::Speaker) => loc::t("WidgetDeviceSpeaker"),
        Some(BluetoothDeviceKind::Watch) => loc::t("WidgetDeviceWatch"),
        Some(BluetoothDeviceKind::Phone) => loc::t("WidgetDevicePhone"),
    }
}

/// Localized display label for a resolved Bluetooth device kind.
pub fn bluetooth_kind_label(kind: BluetoothDeviceKind) -> String {
    match kind {
        BluetoothDeviceKind::Generic => loc::t("WidgetDetailDevice"),
        other => bluetooth_kind_override_label(Some(other)),
    }
}

/// Parses `settings.extra["WirelessBatteryKindOverrides"]` in either JSON object form
/// (`{ "<id_or_name>": "mouse" | "headset" }`) or semicolon-separated string form
/// (`"name=mouse;name2=headset"`). Keys are normalized to lowercase for matching.
pub fn parse_bluetooth_kind_overrides(
    value: Option<&serde_json::Value>,
) -> HashMap<String, BluetoothDeviceKind> {
    let mut out = HashMap::new();
    let Some(value) = value else {
        return out;
    };
    if let Some(map) = value.as_object() {
        for (k, v) in map {
            let key = k.trim();
            if key.is_empty() {
                continue;
            }
            if let Some(token) = v.as_str()
                && let Some(kind) = parse_bluetooth_kind_token(token)
            {
                out.insert(key.to_ascii_lowercase(), kind);
            }
        }
    } else if let Some(raw) = value.as_str() {
        for entry in raw.split([';', ',', '\n']) {
            let Some((k, v)) = entry.split_once('=') else {
                continue;
            };
            let key = k.trim();
            if key.is_empty() {
                continue;
            }
            if let Some(kind) = parse_bluetooth_kind_token(v) {
                out.insert(key.to_ascii_lowercase(), kind);
            }
        }
    }
    out
}

/// Looks up an explicit user kind override for `device` (by stable `id`, canonical BT MAC id,
/// or fallback `name`).
pub fn lookup_bluetooth_kind_override<S: std::hash::BuildHasher>(
    device: &BluetoothBatteryDevice,
    overrides: &HashMap<String, BluetoothDeviceKind, S>,
) -> Option<BluetoothDeviceKind> {
    if overrides.is_empty() {
        return None;
    }
    let id_key = device.id.trim().to_ascii_lowercase();
    if let Some(&kind) = overrides.get(&id_key) {
        return Some(kind);
    }
    if let Some(canon) = canonical_bt_id(&device.id)
        && let Some(&kind) = overrides.get(&canon.to_ascii_lowercase())
    {
        return Some(kind);
    }
    let name_key = device.name.trim().to_ascii_lowercase();
    overrides.get(&name_key).copied()
}

/// Resolves the effective [`BluetoothDeviceKind`] for `device`, honoring any manual override
/// in `WirelessBatteryKindOverrides` before falling back to automatic classification.
pub fn resolve_bluetooth_device_kind<S: std::hash::BuildHasher>(
    device: &BluetoothBatteryDevice,
    overrides: &HashMap<String, BluetoothDeviceKind, S>,
) -> BluetoothDeviceKind {
    lookup_bluetooth_kind_override(device, overrides).unwrap_or(device.kind)
}

pub fn clean_bluetooth_name(raw: &str) -> String {
    let text = raw.trim();
    for suffix in [
        " Hands-Free AG",
        " Headset",
        " Audio Gateway",
        " Stereo",
        " A2DP",
    ] {
        if let Some(idx) = text.to_ascii_lowercase().find(&suffix.to_ascii_lowercase())
            && idx > 0
        {
            return text[..idx].trim().to_owned();
        }
    }
    text.to_owned()
}

pub fn classify_bluetooth_device(name: &str, instance_id: &str) -> BluetoothDeviceKind {
    let lower = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&[
        "hands-free",
        "headset",
        "headphone",
        "earbud",
        "airpods",
        "buds",
        "stereo",
        "audio gateway",
        "kulaklık",
        "kulaklik",
    ]) {
        return BluetoothDeviceKind::Headphones;
    }
    if has(&[
        "mouse",
        "trackball",
        "fare",
        // ASUS ROG gaming mice (Harpe, Pugio, Gladius, etc.)
        "harpe",
        "aim lab",
        "gladius",
        "pugio",
        "keris",
        "spatha",
        // Razer mice
        "viper",
        "deathadder",
        "basilisk",
        "naga",
        "mamba",
        // Logitech/G-series mice
        "superlight",
        "g pro",
        "g502",
        "g305",
        "g304",
        "mx master",
        "mx anywhere",
        // SteelSeries mice
        "rival",
        "sensei",
        "aerox",
        "steelseries prime",
        // Generic cues
        "gaming mouse",
        "optical mouse",
        "wireless mouse",
    ]) {
        return BluetoothDeviceKind::Mouse;
    }
    if has(&["keyboard", "keypad", "klavye"]) {
        return BluetoothDeviceKind::Keyboard;
    }
    if has(&[
        "gamepad",
        "controller",
        "joystick",
        "xbox",
        "dualsense",
        "dualshock",
    ]) {
        return BluetoothDeviceKind::Gamepad;
    }
    if has(&["speaker", "soundbar", "hoparlör", "hoparlor"]) {
        return BluetoothDeviceKind::Speaker;
    }
    if has(&["watch", "band"]) {
        return BluetoothDeviceKind::Watch;
    }
    if has(&["phone", "iphone", "galaxy", "pixel"]) {
        return BluetoothDeviceKind::Phone;
    }
    let id_lower = instance_id.to_ascii_lowercase();
    if ["0000111e", "0000110b", "0000110d"]
        .iter()
        .any(|u| id_lower.contains(u))
    {
        return BluetoothDeviceKind::Headphones;
    }
    BluetoothDeviceKind::Generic
}

/// One wireless battery row. Every field describing the *same* sample lives here, so the
/// level, spare battery, sample time, staleness and link state can never be torn apart by a
/// concurrent refresh (they are replaced together under the cache lock).
#[derive(Clone, Debug)]
pub struct BluetoothBatteryDevice {
    /// Stable physical identity (Bluetooth address / container / VID:PID:serial[:slot]).
    /// Selection, rename aliases and ignore actions bind to this, never to the name or the
    /// row index.
    pub id: String,
    pub name: String,
    pub percent: u32,
    pub kind: BluetoothDeviceKind,
    /// `WirelessDeviceReading.GetSourceLabel()` equivalent (HID++, BLE GATT, XInput, ...).
    pub source_label: String,
    pub charging: bool,
    /// Last-known value (device disconnected / not re-verified this poll).
    pub stale: bool,
    /// Verified live link at sample time.
    pub connected: bool,
    pub sampled_at: Option<Instant>,
    /// Spare / dock battery (Arctis Nova Pro, Arctis Pro) of the same sample.
    pub secondary_level: Option<u8>,
}

impl BluetoothBatteryDevice {
    pub fn new(id: String, name: String, percent: u32, kind: BluetoothDeviceKind) -> Self {
        Self {
            id,
            name,
            percent,
            kind,
            source_label: loc::t("Bluetooth"),
            charging: false,
            stale: false,
            connected: true,
            sampled_at: Some(Instant::now()),
            secondary_level: None,
        }
    }

    /// `true` when the row is a verified live reading (low-battery alerts only fire for these).
    pub fn is_live(&self) -> bool {
        self.connected && !self.stale
    }

    /// Whether this row matches an `IgnoredWirelessDevices` entry (stable id first; plain
    /// names are still honoured for lists written by older builds).
    pub fn matches_ignore_entry(&self, entry: &str) -> bool {
        let entry = entry.trim();
        if entry.is_empty() {
            return false;
        }
        if entry.eq_ignore_ascii_case(&self.id) || entry.eq_ignore_ascii_case(&self.name) {
            return true;
        }
        // Match canonical `bt:<MAC12>` against legacy `bt-pnp:...` entries carrying the same MAC.
        if let Some(entry_bt) = canonical_bt_id(entry)
            && let Some(self_bt) = canonical_bt_id(&self.id)
        {
            return entry_bt.eq_ignore_ascii_case(&self_bt);
        }
        false
    }
}

/// Extracts canonical `bt:<MAC12_UPPER>` from either an existing `bt:<MAC12>` id or a PnP
/// instance id containing a 48-bit Bluetooth MAC (`DEV_<12 hex>` or `...&<12 hex>_...`).
pub fn canonical_bt_id(raw: &str) -> Option<String> {
    let upper = raw.trim().to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix("BT:") {
        let mac = rest.split('#').next().unwrap_or(rest);
        if mac.len() == 12 && mac.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(format!("bt:{mac}"));
        }
        return None;
    }
    let instance = upper.strip_prefix("BT-PNP:").unwrap_or(&upper);
    opentaskbar_platform::wireless_battery::bt_id_from_instance(instance)
}

#[derive(Clone, Default)]
pub struct BluetoothBatteryCache {
    pub devices: Vec<BluetoothBatteryDevice>,
    pub last_fetch: Option<Instant>,
    pub loading: bool,
    /// Generation of the refresh whose result `devices` holds. A late, older refresh (e.g. a
    /// slow PowerShell fallback) can never replace a newer snapshot.
    pub generation: u64,
    /// Hash of the summary-relevant device fields (`id`, `name`, `percent`, live flags).
    /// `sampled_at` is deliberately excluded so back-to-back refreshes with identical
    /// readings don't invalidate consumers that cache rendered rows by revision.
    pub revision: u64,
}

/// FNV-1a over the fields `wireless_battery_summary_pairs` renders. Equal readings across
/// refreshes hash equally, so the revision only moves on a real user-visible change.
pub(crate) fn bluetooth_summary_revision(devices: &[BluetoothBatteryDevice]) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x1000_0000_01b3;
    let mut hash = FNV_OFFSET;
    for dev in devices {
        for text in [&dev.id, &dev.name] {
            for byte in text.as_bytes() {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(FNV_PRIME);
            }
            hash ^= FNV_PRIME;
        }
        for flag in [
            u64::from(dev.percent),
            u64::from(dev.stale),
            u64::from(dev.connected),
            u64::from(dev.charging),
        ] {
            hash ^= flag;
            hash = hash.wrapping_mul(FNV_PRIME);
        }
    }
    hash
}

/// Applies a refresh result tagged with `generation`. Returns `false` (and leaves the cache
/// untouched) when a newer generation has already been applied.
pub fn apply_bluetooth_snapshot(
    cache: &mut BluetoothBatteryCache,
    generation: u64,
    devices: Vec<BluetoothBatteryDevice>,
) -> bool {
    if generation < cache.generation {
        return false;
    }
    cache.devices = devices;
    cache.generation = generation;
    cache.revision = bluetooth_summary_revision(&cache.devices);
    cache.last_fetch = Some(Instant::now());
    true
}

/// Marks cached rows stale on a refresh error unless a newer generation has already been
/// applied. Returns `true` when the error applied to `cache`.
pub fn apply_bluetooth_error(cache: &mut BluetoothBatteryCache, generation: u64) -> bool {
    if generation < cache.generation {
        return false;
    }
    for device in &mut cache.devices {
        device.stale = true;
        device.connected = false;
        device.charging = false;
    }
    cache.revision = bluetooth_summary_revision(&cache.devices);
    true
}

/// Synchronous PnP Bluetooth battery query (`{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`)
/// used as the fallback when the native providers report nothing. Runs on the caller's
/// (worker) thread — no extra thread. Only devices whose physical link is verified
/// (`DEVPKEY_Device_IsConnected` = `{83DA6326-97A6-4088-9453-A1923F573B29} 15`) are live;
/// rows are keyed by PnP instance id, never merged by name.
///
/// `Err` means the query itself failed (PowerShell missing / non-zero exit), which callers
/// must not confuse with `Ok(vec![])` (no battery-reporting device).
pub fn query_bluetooth_battery_powershell() -> Result<Vec<BluetoothBatteryDevice>, String> {
    let ps = r#"Get-PnpDevice -Class Bluetooth -Status OK -ErrorAction SilentlyContinue | ForEach-Object { $p = Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2' -ErrorAction SilentlyContinue; $c = Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{83DA6326-97A6-4088-9453-A1923F573B29} 15' -ErrorAction SilentlyContinue; if ($p -and $null -ne $p.Data) { "$($_.FriendlyName)|$($_.InstanceId)|$($c.Data)|$($p.Data)" } }"#;
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("powershell exited with {}", out.status));
    }
    Ok(parse_bluetooth_powershell_lines(&String::from_utf8_lossy(
        &out.stdout,
    )))
}

/// Parses `FriendlyName|InstanceId|IsConnected|Battery` lines. Unverified links are skipped
/// (a paired, switched-off headset keeps its last PnP battery value).
pub fn parse_bluetooth_powershell_lines(text: &str) -> Vec<BluetoothBatteryDevice> {
    let mut found: Vec<BluetoothBatteryDevice> = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.trim().rsplitn(4, '|').collect();
        if parts.len() != 4 {
            continue;
        }
        let (level, connected, instance_id, raw_name) = (
            parts[0].trim(),
            parts[1].trim(),
            parts[2].trim(),
            parts[3].trim(),
        );
        let Ok(val) = level.parse::<u32>() else {
            continue;
        };
        if val > 100 || raw_name.is_empty() || instance_id.is_empty() {
            continue;
        }
        if !connected.eq_ignore_ascii_case("true") {
            continue;
        }
        let id = opentaskbar_platform::wireless_battery::bt_id_from_instance(instance_id)
            .unwrap_or_else(|| format!("bt-pnp:{}", instance_id.to_ascii_uppercase()));
        if found.iter().any(|d| d.id == id) {
            continue;
        }
        let kind = classify_bluetooth_device(raw_name, instance_id);
        found.push(BluetoothBatteryDevice::new(
            id,
            clean_bluetooth_name(raw_name),
            val,
            kind,
        ));
    }
    found
}

/// Releases the cache's `loading` flag on every exit path (including panics).
pub struct LoadingGuard<'a>(&'a Arc<Mutex<BluetoothBatteryCache>>);

impl Drop for LoadingGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.lock() {
            g.loading = false;
        }
    }
}

/// Non-blocking PnP Bluetooth battery refresh (kept for callers that have no native
/// provider). The result is applied with a generation guard and `loading` is always
/// released.
pub fn refresh_bluetooth_battery(cache: &Arc<Mutex<BluetoothBatteryCache>>, force: bool) {
    let generation = if let Ok(mut g) = cache.lock() {
        let stale = g.last_fetch.is_none_or(|t| t.elapsed().as_secs() >= 60);
        if !g.loading && (force || stale) {
            g.loading = true;
            Some(g.generation + 1)
        } else {
            None
        }
    } else {
        None
    };
    let Some(generation) = generation else {
        return;
    };
    let worker_cache = Arc::clone(cache);
    let spawned = std::thread::Builder::new()
        .name("opentaskbar-bt-bat".into())
        .spawn(move || {
            let _loading = LoadingGuard(&worker_cache);
            match query_bluetooth_battery_powershell() {
                Ok(found) => {
                    if let Ok(mut g) = worker_cache.lock() {
                        apply_bluetooth_snapshot(&mut g, generation, found);
                    }
                }
                Err(_) => {
                    // Keep the previous rows but stop presenting them as live, unless a newer
                    // refresh generation has already been applied.
                    if let Ok(mut g) = worker_cache.lock() {
                        apply_bluetooth_error(&mut g, generation);
                    }
                }
            }
        })
        .is_ok();
    if !spawned && let Ok(mut g) = cache.lock() {
        g.loading = false;
    }
}

// --- Storage ---

#[cfg(test)]
mod kind_override_tests {
    use super::*;

    #[test]
    fn parses_json_object_and_semicolon_string_overrides() {
        let json_val = serde_json::json!({
            "bt:AABBCCDDEEFF": "mouse",
            "My Audio": "headset",
            "Ignored": "auto"
        });
        let parsed = parse_bluetooth_kind_overrides(Some(&json_val));
        assert_eq!(
            parsed.get("bt:aabbccddeeff"),
            Some(&BluetoothDeviceKind::Mouse)
        );
        assert_eq!(
            parsed.get("my audio"),
            Some(&BluetoothDeviceKind::Headphones)
        );
        assert!(!parsed.contains_key("ignored"));

        let str_val = serde_json::json!("ROG Harpe=mouse;Arctis Nova=headset;BadEntry");
        let parsed_str = parse_bluetooth_kind_overrides(Some(&str_val));
        assert_eq!(
            parsed_str.get("rog harpe"),
            Some(&BluetoothDeviceKind::Mouse)
        );
        assert_eq!(
            parsed_str.get("arctis nova"),
            Some(&BluetoothDeviceKind::Headphones)
        );
        assert_eq!(parsed_str.len(), 2);
    }

    #[test]
    fn kind_override_resolution_and_cycle_order() {
        let dev = BluetoothBatteryDevice::new(
            "bt:AABBCCDDEEFF".to_owned(),
            "Mystery Device".to_owned(),
            64,
            BluetoothDeviceKind::Generic,
        );
        let overrides = parse_bluetooth_kind_overrides(Some(&serde_json::json!({
            "bt:aabbccddeeff": "headset"
        })));
        assert_eq!(
            resolve_bluetooth_device_kind(&dev, &overrides),
            BluetoothDeviceKind::Headphones
        );

        let name_overrides =
            parse_bluetooth_kind_overrides(Some(&serde_json::json!("Mystery Device=mouse")));
        assert_eq!(
            resolve_bluetooth_device_kind(&dev, &name_overrides),
            BluetoothDeviceKind::Mouse
        );

        // Cycle: Auto -> Mouse -> Headset -> Auto.
        assert_eq!(
            next_bluetooth_kind_override(None),
            Some(BluetoothDeviceKind::Mouse)
        );
        assert_eq!(
            next_bluetooth_kind_override(Some(BluetoothDeviceKind::Mouse)),
            Some(BluetoothDeviceKind::Headphones)
        );
        assert_eq!(
            next_bluetooth_kind_override(Some(BluetoothDeviceKind::Headphones)),
            None
        );
    }

    #[test]
    fn bluetooth_kind_label_never_exposes_debug_variant_names() {
        for kind in [
            BluetoothDeviceKind::Generic,
            BluetoothDeviceKind::Mouse,
            BluetoothDeviceKind::Keyboard,
            BluetoothDeviceKind::Headphones,
            BluetoothDeviceKind::Speaker,
            BluetoothDeviceKind::Gamepad,
            BluetoothDeviceKind::Watch,
            BluetoothDeviceKind::Phone,
        ] {
            let label = bluetooth_kind_label(kind);
            assert_ne!(label, "", "device kind {kind:?} must resolve a label");
            assert_ne!(label, "Generic");
            assert_ne!(label, "Headphones");
        }
        assert_eq!(
            bluetooth_kind_label(BluetoothDeviceKind::Generic),
            loc::t("WidgetDetailDevice")
        );
    }
}
