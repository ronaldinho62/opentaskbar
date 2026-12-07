//! 100% Microsoft Store-safe native Win32 telemetry for the Mic Mute & Privacy Guard widget.
//!
//! - Global capture microphone state and 1-click mute/unmute via WASAPI Core Audio
//!   (`IMMDeviceEnumerator` -> `GetDefaultAudioEndpoint(eCapture, eConsole | eCommunications)` ->
//!   `IAudioEndpointVolume`).
//! - Live microphone & webcam active app monitor via read-only Windows Registry polling of
//!   `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone`
//!   and `...\webcam` (both packaged UWP/MSIX subkeys and `NonPackaged` Win32 subkeys).

use std::collections::HashMap;

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    ERole, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications, eConsole,
    eMultimedia,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_QWORD, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
    RegQueryValueExW,
};

use crate::telemetry::PKEY_DEVICE_FRIENDLY_NAME;
use crate::telemetry::audio::AudioComGuard;

const CONSENT_MIC_SUBKEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
const CONSENT_CAM_SUBKEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam";

/// Visual and functional mood of the Privacy Guard studio surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PrivacyMood {
    /// Capture microphone is hardware-muted and no camera is actively recording ("Safe").
    Muted,
    /// Microphone is unmuted with at least one active audio-capture app, OR a camera is live.
    LiveActive,
    /// Microphone is unmuted and idle (or no mic is attached) with no active recording apps.
    #[default]
    ReadyStandby,
}

/// One deduplicated application currently accessing the microphone and/or camera.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrivacyAppAccess {
    /// Human-readable application name (e.g., `"Discord"`, `"Microsoft Teams"`).
    pub name: String,
    /// Case-folded canonical deduplication key.
    pub key: String,
    /// True while this app holds an active ConsentStore microphone session.
    pub uses_mic: bool,
    /// True while this app holds an active ConsentStore webcam session.
    pub uses_cam: bool,
    /// Most recent `LastUsedTimeStart` FILETIME tick count (100 ns intervals).
    pub last_used_start: u64,
}

/// Point-in-time hardware microphone and ConsentStore privacy snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrivacySnapshot {
    /// `false` on machines with no active capture endpoint (`NoMic` state).
    pub mic_present: bool,
    /// True when the default capture endpoint is muted (false when `mic_present` is false).
    pub mic_muted: bool,
    /// Capture endpoint volume in `0..=100` (0 when `mic_present` is false).
    pub mic_volume: u32,
    /// Friendly name of the default capture device, when present.
    pub mic_device_name: Option<String>,
    /// Deduplicated apps currently holding microphone and/or webcam sessions.
    pub active_apps: Vec<PrivacyAppAccess>,
    /// Number of active apps holding microphone access.
    pub mic_active_count: usize,
    /// Number of active apps holding camera access.
    pub cam_active_count: usize,
    /// Resolved studio mood derived from mic mute state and active sessions.
    pub mood: PrivacyMood,
}

impl PrivacySnapshot {
    /// Recomputes active counts and [`PrivacyMood`] after an in-place mute toggle or update.
    pub fn recompute(&mut self) {
        self.mic_active_count = self.active_apps.iter().filter(|app| app.uses_mic).count();
        self.cam_active_count = self.active_apps.iter().filter(|app| app.uses_cam).count();
        self.mood = resolve_privacy_mood(
            self.mic_present,
            self.mic_muted,
            self.mic_active_count,
            self.cam_active_count,
        );
    }

    /// Returns the total number of distinct apps currently accessing mic or camera.
    pub fn active_count(&self) -> usize {
        self.active_apps.len()
    }
}

/// Resolves the studio mood from microphone presence, mute state, and active mic/cam counts.
///
/// - Any active camera session immediately triggers [`PrivacyMood::LiveActive`].
/// - An unmuted capture mic with at least one active mic app triggers [`PrivacyMood::LiveActive`].
/// - A muted capture mic (with no active camera) resolves to [`PrivacyMood::Muted`].
/// - Otherwise (unmuted idle mic, or no mic with camera off) resolves to
///   [`PrivacyMood::ReadyStandby`].
pub fn resolve_privacy_mood(
    mic_present: bool,
    mic_muted: bool,
    mic_active_count: usize,
    cam_active_count: usize,
) -> PrivacyMood {
    if cam_active_count > 0 || (mic_present && !mic_muted && mic_active_count > 0) {
        PrivacyMood::LiveActive
    } else if mic_present && mic_muted {
        PrivacyMood::Muted
    } else {
        PrivacyMood::ReadyStandby
    }
}

/// ConsentStore session predicate: a subkey is actively using the sensor iff
/// `LastUsedTimeStart > 0` and `LastUsedTimeStop == 0`.
pub const fn is_consent_session_active(start: u64, stop: u64) -> bool {
    start > 0 && stop == 0
}

/// Raw active session entry read from a single ConsentStore sensor tree before deduplication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawConsentEntry {
    pub display_name: String,
    pub last_used_start: u64,
}

/// Merges active microphone and camera ConsentStore entries into deduplicated,
/// deterministically ordered [`PrivacyAppAccess`] rows.
///
/// Ordering priority:
/// 1. Apps using both mic and camera (`MIC + CAM`)
/// 2. Apps using camera (`CAM`)
/// 3. Apps using microphone (`MIC`)
/// 4. Most recent `last_used_start` descending
/// 5. Case-insensitive display name ascending
pub fn merge_privacy_accesses(
    mic_entries: &[RawConsentEntry],
    cam_entries: &[RawConsentEntry],
) -> Vec<PrivacyAppAccess> {
    let mut by_key: HashMap<String, PrivacyAppAccess> = HashMap::new();

    for entry in mic_entries {
        let name = entry.display_name.trim();
        if name.is_empty() {
            continue;
        }
        let key = canonical_app_dedup_key(name);
        by_key
            .entry(key.clone())
            .and_modify(|row| {
                row.uses_mic = true;
                row.last_used_start = row.last_used_start.max(entry.last_used_start);
            })
            .or_insert_with(|| PrivacyAppAccess {
                name: name.to_owned(),
                key,
                uses_mic: true,
                uses_cam: false,
                last_used_start: entry.last_used_start,
            });
    }

    for entry in cam_entries {
        let name = entry.display_name.trim();
        if name.is_empty() {
            continue;
        }
        let key = canonical_app_dedup_key(name);
        by_key
            .entry(key.clone())
            .and_modify(|row| {
                row.uses_cam = true;
                row.last_used_start = row.last_used_start.max(entry.last_used_start);
            })
            .or_insert_with(|| PrivacyAppAccess {
                name: name.to_owned(),
                key,
                uses_mic: false,
                uses_cam: true,
                last_used_start: entry.last_used_start,
            });
    }

    let mut rows: Vec<PrivacyAppAccess> = by_key.into_values().collect();
    rows.sort_by(|a, b| {
        let rank = |row: &PrivacyAppAccess| match (row.uses_mic, row.uses_cam) {
            (true, true) => 0u8,
            (false, true) => 1u8,
            (true, false) => 2u8,
            (false, false) => 3u8,
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| b.last_used_start.cmp(&a.last_used_start))
            .then_with(|| a.key.cmp(&b.key))
    });
    rows
}

fn canonical_app_dedup_key(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Cleans a `NonPackaged` ConsentStore subkey (which encodes `\` as `#`, e.g.
/// `C:#Program Files#...#Discord.exe`) into a clean human-readable app name.
pub fn clean_non_packaged_app_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let normalized = trimmed.replace('#', "\\");
    let segments: Vec<&str> = normalized
        .split(['\\', '/'])
        .map(str::trim)
        .filter(|seg| !seg.is_empty())
        .collect();
    let Some(&last) = segments.last() else {
        return String::new();
    };
    let stem = strip_executable_extension(last);
    if stem.is_empty() {
        return String::new();
    }
    if let Some(known) = known_executable_display_name(stem) {
        return known.to_owned();
    }
    // Generic host binaries like `electron.exe` or `javaw.exe` carry the real app name in
    // their parent folder (e.g. `C:\Users\...\MyApp\electron.exe`).
    if is_generic_host_stem(stem)
        && segments.len() >= 2
        && let Some(parent) = segments
            .iter()
            .rev()
            .skip(1)
            .find(|seg| !is_version_or_generic_folder(seg))
    {
        return prettify_identifier(parent);
    }
    prettify_identifier(stem)
}

/// Cleans a packaged UWP/MSIX ConsentStore subkey or AUMID (e.g.
/// `Microsoft.Teams_8wekyb3d8bbwe` or `5319275A.WhatsAppDesktop_cv1g1gvanyjgm`) into a clean
/// human-readable app name.
pub fn clean_packaged_app_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Strip AUMID `!App` suffix first, then trailing `_<publisher_hash>`.
    let without_aumid = trimmed.split('!').next().unwrap_or(trimmed).trim();
    let family_prefix = strip_publisher_suffix(without_aumid);
    if family_prefix.is_empty() {
        return String::new();
    }
    if let Some(known) = known_packaged_display_name(family_prefix) {
        return known.to_owned();
    }
    // `Microsoft.FooBar` keeps "Microsoft" when informative; numeric/vendor prefixes such as
    // `5319275A.WhatsAppDesktop` or `TelegramMessengerLLP.TelegramDesktop` resolve to the
    // trailing product segment.
    if let Some((vendor, rest)) = family_prefix.split_once('.') {
        let rest_clean = rest.trim();
        if !rest_clean.is_empty() {
            if vendor.eq_ignore_ascii_case("microsoft") {
                let pretty_rest = prettify_identifier(rest_clean);
                if pretty_rest.to_ascii_lowercase().starts_with("windows ") {
                    return pretty_rest;
                }
                return format!("Microsoft {pretty_rest}");
            }
            let product = family_prefix
                .rsplit('.')
                .find(|part| !part.trim().is_empty())
                .unwrap_or(rest_clean);
            return prettify_identifier(product);
        }
    }
    prettify_identifier(family_prefix)
}

fn strip_executable_extension(name: &str) -> &str {
    for ext in [".exe", ".com", ".bat", ".cmd", ".dll"] {
        if name.len() > ext.len()
            && name.as_bytes()[name.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes())
        {
            return name[..name.len() - ext.len()].trim();
        }
    }
    name.trim()
}

fn strip_publisher_suffix(name: &str) -> &str {
    if let Some((head, tail)) = name.rsplit_once('_')
        && !head.is_empty()
        && tail.len() >= 8
        && tail.chars().all(|ch| ch.is_ascii_alphanumeric())
    {
        return head.trim();
    }
    name.trim()
}

fn is_generic_host_stem(stem: &str) -> bool {
    matches!(
        stem.to_ascii_lowercase().as_str(),
        "electron" | "javaw" | "java" | "python" | "pythonw" | "node" | "nw"
    )
}

fn is_version_or_generic_folder(seg: &str) -> bool {
    let lower = seg.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "bin"
            | "app"
            | "apps"
            | "current"
            | "latest"
            | "release"
            | "x64"
            | "x86"
            | "win64"
            | "win32"
            | "program files"
            | "program files (x86)"
            | "appdata"
            | "local"
            | "roaming"
            | "programs"
    ) || lower.starts_with("app-")
        || seg
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == 'v' || ch == 'V')
}

fn known_executable_display_name(stem: &str) -> Option<&'static str> {
    match stem.to_ascii_lowercase().as_str() {
        "discord" | "discordptb" | "discordcanary" => Some("Discord"),
        "ms-teams" | "msteams" | "teams" => Some("Microsoft Teams"),
        "zoom" | "cpthost" => Some("Zoom"),
        "slack" => Some("Slack"),
        "chrome" => Some("Google Chrome"),
        "msedge" => Some("Microsoft Edge"),
        "firefox" => Some("Firefox"),
        "brave" => Some("Brave"),
        "opera" | "opera_gx" => Some("Opera"),
        "vivaldi" => Some("Vivaldi"),
        "arc" => Some("Arc"),
        "obs64" | "obs32" | "obs" => Some("OBS Studio"),
        "streamlabs obs" | "streamlabs desktop" => Some("Streamlabs"),
        "nvidia broadcast" | "nvidia_broadcast" => Some("NVIDIA Broadcast"),
        "telegram" => Some("Telegram"),
        "whatsapp" => Some("WhatsApp"),
        "signal" => Some("Signal"),
        "skype" => Some("Skype"),
        "webex" | "ciscocollabhost" => Some("Webex"),
        "code" | "code - insiders" => Some("Visual Studio Code"),
        "audacity" => Some("Audacity"),
        "vlc" => Some("VLC"),
        "steam" | "steamwebhelper" => Some("Steam"),
        "voicemeeter" | "voicemeeterpro" | "voicemeeter8" => Some("VoiceMeeter"),
        "krisp" => Some("Krisp"),
        "loom" => Some("Loom"),
        "elgatocamerahub" | "camerahub" => Some("Elgato Camera Hub"),
        "wavelink" => Some("Elgato Wave Link"),
        _ => None,
    }
}

fn known_packaged_display_name(prefix: &str) -> Option<&'static str> {
    let lower = prefix.to_ascii_lowercase();
    if lower == "msteams" || lower == "microsoft.teams" || lower.starts_with("microsoft.teams.") {
        return Some("Microsoft Teams");
    }
    if lower == "microsoft.windowscamera" {
        return Some("Windows Camera");
    }
    if lower == "microsoft.windowssoundrecorder" {
        return Some("Sound Recorder");
    }
    if lower == "microsoft.skypeapp" {
        return Some("Skype");
    }
    if lower == "microsoft.xboxgamingoverlay" || lower == "microsoft.gamingapp" {
        return Some("Xbox Game Bar");
    }
    if lower == "microsoft.screensketch" {
        return Some("Snipping Tool");
    }
    if lower == "microsoft.microsoftedge.stable" || lower == "microsoft.microsoftedge" {
        return Some("Microsoft Edge");
    }
    if lower.contains("whatsapp") {
        return Some("WhatsApp");
    }
    if lower.contains("telegram") {
        return Some("Telegram");
    }
    if lower.contains("discord") {
        return Some("Discord");
    }
    if lower.contains("zoomvideocommunications") {
        return Some("Zoom");
    }
    None
}

fn prettify_identifier(raw: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = raw.trim().chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if matches!(ch, '_' | '-' | '.' | ' ') {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        let prev = idx.checked_sub(1).and_then(|i| chars.get(i).copied());
        let next = chars.get(idx + 1).copied();
        let camel_boundary = prev.is_some_and(char::is_lowercase) && ch.is_uppercase();
        let acronym_end = prev.is_some_and(char::is_uppercase)
            && ch.is_uppercase()
            && next.is_some_and(char::is_lowercase);
        if (camel_boundary || acronym_end) && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        current.push(ch);
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
        .into_iter()
        .map(|word| {
            if word.len() >= 2 && word.chars().all(|c| c.is_uppercase() || c.is_ascii_digit()) {
                word
            } else {
                let mut iter = word.chars();
                match iter.next() {
                    Some(first) => {
                        let mut out = first.to_uppercase().to_string();
                        out.push_str(iter.as_str());
                        out
                    }
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn encode_utf16_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_reg_qword(hkey: HKEY, value_name: &str) -> Option<u64> {
    let wide_name = encode_utf16_nul(value_name);
    let mut value_type: u32 = 0;
    let mut data: u64 = 0;
    let mut data_len = std::mem::size_of::<u64>() as u32;
    // SAFETY: `hkey` is a valid open registry key owned by the caller; `wide_name` is
    // NUL-terminated UTF-16; `data` is an 8-byte aligned buffer matching `data_len`.
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            wide_name.as_ptr(),
            std::ptr::null_mut(),
            &raw mut value_type,
            (&raw mut data).cast::<u8>(),
            &raw mut data_len,
        )
    };
    if status == ERROR_SUCCESS && value_type == REG_QWORD && data_len == 8 {
        Some(data)
    } else {
        None
    }
}

fn open_hkcu_read(subkey: &str) -> Option<HKEY> {
    let wide = encode_utf16_nul(subkey);
    let mut handle: HKEY = std::ptr::null_mut();
    // SAFETY: `HKEY_CURRENT_USER` is a predefined root handle; `wide` is NUL-terminated;
    // `KEY_READ` opens the key strictly read-only.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide.as_ptr(),
            0,
            KEY_READ,
            &raw mut handle,
        )
    };
    if status == ERROR_SUCCESS && !handle.is_null() {
        Some(handle)
    } else {
        None
    }
}

fn open_child_read(parent: HKEY, child_wide: &[u16]) -> Option<HKEY> {
    let mut handle: HKEY = std::ptr::null_mut();
    // SAFETY: `parent` is a valid open registry key; `child_wide` is NUL-terminated UTF-16;
    // `KEY_READ` opens the child key strictly read-only.
    let status =
        unsafe { RegOpenKeyExW(parent, child_wide.as_ptr(), 0, KEY_READ, &raw mut handle) };
    if status == ERROR_SUCCESS && !handle.is_null() {
        Some(handle)
    } else {
        None
    }
}

fn enumerate_subkeys(parent: HKEY) -> Vec<String> {
    let mut names = Vec::new();
    let mut index: u32 = 0;
    let mut buf = vec![0u16; 512];
    loop {
        let mut len = buf.len() as u32;
        // SAFETY: `parent` is a valid open registry key; `buf` has capacity `len` u16 elements.
        let status = unsafe {
            RegEnumKeyExW(
                parent,
                index,
                buf.as_mut_ptr(),
                &raw mut len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status == ERROR_MORE_DATA && buf.len() < 4096 {
            buf.resize(buf.len() * 2, 0);
            continue;
        }
        if status == ERROR_SUCCESS {
            let valid_len = (len as usize).min(buf.len());
            names.push(String::from_utf16_lossy(&buf[..valid_len]));
        } else {
            break;
        }
        index = index.saturating_add(1);
        if index >= 512 {
            break;
        }
    }
    names
}

fn poll_consent_store_sensor(subkey_path: &str) -> Vec<RawConsentEntry> {
    let Some(root) = open_hkcu_read(subkey_path) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for child_name in enumerate_subkeys(root) {
        let child_wide = encode_utf16_nul(&child_name);
        let Some(child_key) = open_child_read(root, &child_wide) else {
            continue;
        };
        if child_name.eq_ignore_ascii_case("NonPackaged") {
            for np_name in enumerate_subkeys(child_key) {
                let np_wide = encode_utf16_nul(&np_name);
                let Some(np_key) = open_child_read(child_key, &np_wide) else {
                    continue;
                };
                let start = read_reg_qword(np_key, "LastUsedTimeStart").unwrap_or(0);
                let stop = read_reg_qword(np_key, "LastUsedTimeStop").unwrap_or(0);
                // SAFETY: `np_key` was successfully opened by `open_child_read`.
                unsafe {
                    let _closed = RegCloseKey(np_key);
                }
                if is_consent_session_active(start, stop) {
                    let display_name = clean_non_packaged_app_name(&np_name);
                    if !display_name.is_empty() {
                        entries.push(RawConsentEntry {
                            display_name,
                            last_used_start: start,
                        });
                    }
                }
            }
        } else {
            let start = read_reg_qword(child_key, "LastUsedTimeStart").unwrap_or(0);
            let stop = read_reg_qword(child_key, "LastUsedTimeStop").unwrap_or(0);
            if is_consent_session_active(start, stop) {
                let display_name = clean_packaged_app_name(&child_name);
                if !display_name.is_empty() {
                    entries.push(RawConsentEntry {
                        display_name,
                        last_used_start: start,
                    });
                }
            }
        }
        // SAFETY: `child_key` was successfully opened by `open_child_read`.
        unsafe {
            let _closed = RegCloseKey(child_key);
        }
    }
    // SAFETY: `root` was successfully opened by `open_hkcu_read`.
    unsafe {
        let _closed = RegCloseKey(root);
    }
    entries
}

fn capture_endpoint_for_role(
    enumerator: &IMMDeviceEnumerator,
    role: ERole,
) -> Option<(IAudioEndpointVolume, Option<String>)> {
    // SAFETY: `enumerator` is a live COM `IMMDeviceEnumerator` on a COM-initialized thread.
    unsafe {
        let dev = enumerator.GetDefaultAudioEndpoint(eCapture, role).ok()?;
        let ep: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
        let friendly = dev.OpenPropertyStore(STGM_READ).ok().and_then(|store| {
            let prop = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME).ok()?;
            let text = prop.to_string();
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        Some((ep, friendly))
    }
}

fn read_capture_mic_state() -> Option<(u32, bool, Option<String>)> {
    let _com = AudioComGuard::new();
    // SAFETY: COM is initialized on this thread by `AudioComGuard`.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
    let (ep, name) = capture_endpoint_for_role(&enumerator, eConsole)
        .or_else(|| capture_endpoint_for_role(&enumerator, eCommunications))
        .or_else(|| capture_endpoint_for_role(&enumerator, eMultimedia))?;
    // SAFETY: `ep` is a valid `IAudioEndpointVolume` activated above.
    unsafe {
        let vol = ep
            .GetMasterVolumeLevelScalar()
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let muted = ep.GetMute().is_ok_and(windows::core::BOOL::as_bool);
        Some(((vol * 100.0).round() as u32, muted, name))
    }
}

/// Toggles hardware mute on the default Windows capture microphone(s) (`eConsole` and
/// `eCommunications`) via WASAPI Core Audio.
///
/// Returns `Some((volume_pct, new_muted))` when a capture device is present, or `None` on
/// machines without a capture microphone (graceful `NoMic` handling without errors).
pub fn toggle_privacy_mic_mute() -> Option<(u32, bool)> {
    let _com = AudioComGuard::new();
    // SAFETY: COM is initialized on this thread by `AudioComGuard`.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
    let console = capture_endpoint_for_role(&enumerator, eConsole).map(|(ep, _)| ep);
    let comms = capture_endpoint_for_role(&enumerator, eCommunications).map(|(ep, _)| ep);
    let primary = console.as_ref().or(comms.as_ref())?;
    // SAFETY: `primary`, `console`, and `comms` are valid `IAudioEndpointVolume` interfaces.
    unsafe {
        let current_muted = primary.GetMute().is_ok_and(windows::core::BOOL::as_bool);
        let target_muted = !current_muted;
        if let Some(ep) = &console {
            let _res = ep.SetMute(target_muted, std::ptr::null());
        }
        if let Some(ep) = &comms {
            let _res = ep.SetMute(target_muted, std::ptr::null());
        }
        let vol = primary
            .GetMasterVolumeLevelScalar()
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let muted = primary
            .GetMute()
            .map_or(target_muted, windows::core::BOOL::as_bool);
        Some(((vol * 100.0).round() as u32, muted))
    }
}

/// Polls WASAPI capture microphone state and read-only ConsentStore microphone/webcam access.
///
/// Zero child processes are spawned and all registry access uses `KEY_READ` under `HKCU`.
pub fn poll_privacy_snapshot() -> PrivacySnapshot {
    let (mic_present, mic_volume, mic_muted, mic_device_name) = match read_capture_mic_state() {
        Some((vol, muted, name)) => (true, vol, muted, name),
        None => (false, 0, false, None),
    };
    let mic_entries = poll_consent_store_sensor(CONSENT_MIC_SUBKEY);
    let cam_entries = poll_consent_store_sensor(CONSENT_CAM_SUBKEY);
    let active_apps = merge_privacy_accesses(&mic_entries, &cam_entries);
    let mut snapshot = PrivacySnapshot {
        mic_present,
        mic_muted,
        mic_volume,
        mic_device_name,
        active_apps,
        mic_active_count: 0,
        cam_active_count: 0,
        mood: PrivacyMood::ReadyStandby,
    };
    snapshot.recompute();
    snapshot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_session_active_requires_positive_start_and_zero_stop() {
        assert!(!is_consent_session_active(0, 0));
        assert!(!is_consent_session_active(0, 133_500_000_000_000_000));
        assert!(!is_consent_session_active(
            133_500_000_000_000_000,
            133_500_000_100_000_000
        ));
        assert!(is_consent_session_active(133_500_000_000_000_000, 0));
        assert!(is_consent_session_active(1, 0));
    }

    #[test]
    fn clean_non_packaged_strips_hash_paths_and_formats_known_and_custom_apps() {
        assert_eq!(
            clean_non_packaged_app_name(
                "C:#Users#Alice#AppData#Local#Discord#app-1.0.9165#Discord.exe"
            ),
            "Discord"
        );
        assert_eq!(
            clean_non_packaged_app_name("C:#Program Files#obs-studio#bin#64bit#obs64.exe"),
            "OBS Studio"
        );
        assert_eq!(
            clean_non_packaged_app_name("C:#Program Files#Google#Chrome#Application#chrome.exe"),
            "Google Chrome"
        );
        assert_eq!(
            clean_non_packaged_app_name("C:#Program Files#WindowsApps#ms-teams.exe"),
            "Microsoft Teams"
        );
        assert_eq!(
            clean_non_packaged_app_name("C:#Tools#MyVoiceStudio#voice_recorder.exe"),
            "Voice Recorder"
        );
        assert_eq!(
            clean_non_packaged_app_name("C:#Tools#StudioDeck#app-2.1#electron.exe"),
            "Studio Deck"
        );
        assert_eq!(clean_non_packaged_app_name("   "), "");
    }

    #[test]
    fn clean_packaged_strips_publisher_hash_and_aumid() {
        assert_eq!(
            clean_packaged_app_name("Microsoft.Teams_8wekyb3d8bbwe"),
            "Microsoft Teams"
        );
        assert_eq!(
            clean_packaged_app_name("MSTeams_8wekyb3d8bbwe!MSTeams"),
            "Microsoft Teams"
        );
        assert_eq!(
            clean_packaged_app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe"),
            "Windows Camera"
        );
        assert_eq!(
            clean_packaged_app_name("5319275A.WhatsAppDesktop_cv1g1gvanyjgm"),
            "WhatsApp"
        );
        assert_eq!(
            clean_packaged_app_name("TelegramMessengerLLP.TelegramDesktop_t4vj0pshhgkwm"),
            "Telegram"
        );
        assert_eq!(
            clean_packaged_app_name("AcmeCorp.StudioRecorder_1234abcd5678"),
            "Studio Recorder"
        );
        assert_eq!(
            clean_packaged_app_name("Microsoft.Clipchamp_8wekyb3d8bbwe"),
            "Microsoft Clipchamp"
        );
        assert_eq!(clean_packaged_app_name(""), "");
    }

    #[test]
    fn merge_deduplicates_dual_mic_and_camera_apps_and_orders_priority() {
        let mic = vec![
            RawConsentEntry {
                display_name: "Discord".to_owned(),
                last_used_start: 100,
            },
            RawConsentEntry {
                display_name: "OBS Studio".to_owned(),
                last_used_start: 200,
            },
        ];
        let cam = vec![
            RawConsentEntry {
                display_name: "discord".to_owned(),
                last_used_start: 150,
            },
            RawConsentEntry {
                display_name: "Windows Camera".to_owned(),
                last_used_start: 90,
            },
        ];
        let merged = merge_privacy_accesses(&mic, &cam);
        assert_eq!(merged.len(), 3);
        // 1st: MIC + CAM
        assert_eq!(merged[0].name, "Discord");
        assert!(merged[0].uses_mic && merged[0].uses_cam);
        assert_eq!(merged[0].last_used_start, 150);
        // 2nd: CAM only
        assert_eq!(merged[1].name, "Windows Camera");
        assert!(!merged[1].uses_mic && merged[1].uses_cam);
        // 3rd: MIC only
        assert_eq!(merged[2].name, "OBS Studio");
        assert!(merged[2].uses_mic && !merged[2].uses_cam);
    }

    #[test]
    fn resolve_privacy_mood_covers_all_hardware_and_sensor_states() {
        // Muted mic, camera idle -> Muted (Acoustic Lock)
        assert_eq!(resolve_privacy_mood(true, true, 0, 0), PrivacyMood::Muted);
        // Muted mic, app still open on mic, camera idle -> Muted (hardware mic is killed!)
        assert_eq!(resolve_privacy_mood(true, true, 2, 0), PrivacyMood::Muted);
        // Muted mic, but camera is actively recording -> LiveActive (ON-AIR!)
        assert_eq!(
            resolve_privacy_mood(true, true, 0, 1),
            PrivacyMood::LiveActive
        );
        // Unmuted mic, app using mic -> LiveActive (ON-AIR!)
        assert_eq!(
            resolve_privacy_mood(true, false, 1, 0),
            PrivacyMood::LiveActive
        );
        // Unmuted mic, idle -> ReadyStandby
        assert_eq!(
            resolve_privacy_mood(true, false, 0, 0),
            PrivacyMood::ReadyStandby
        );
        // No mic attached, camera idle -> ReadyStandby (graceful NoMic)
        assert_eq!(
            resolve_privacy_mood(false, false, 0, 0),
            PrivacyMood::ReadyStandby
        );
        // No mic attached, camera active -> LiveActive
        assert_eq!(
            resolve_privacy_mood(false, false, 0, 1),
            PrivacyMood::LiveActive
        );
    }

    #[test]
    fn snapshot_recompute_updates_counts_and_mood() {
        let mut snap = PrivacySnapshot {
            mic_present: true,
            mic_muted: false,
            mic_volume: 82,
            mic_device_name: Some("Studio Mic".to_owned()),
            active_apps: vec![PrivacyAppAccess {
                name: "Discord".to_owned(),
                key: "discord".to_owned(),
                uses_mic: true,
                uses_cam: false,
                last_used_start: 42,
            }],
            ..Default::default()
        };
        snap.recompute();
        assert_eq!(snap.mic_active_count, 1);
        assert_eq!(snap.cam_active_count, 0);
        assert_eq!(snap.mood, PrivacyMood::LiveActive);

        snap.mic_muted = true;
        snap.recompute();
        assert_eq!(snap.mood, PrivacyMood::Muted);
    }
}
