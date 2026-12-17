//! Team A flyout redesign: System Indicators (`stats`), Network Traffic (`netspeed`),
//! and Storage / Disk Cleanup (`storage`), built for 1:1 visual and interactive
//! parity with the reference HTML gallery using native Direct2D flyout blocks.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::*;
use opentaskbar_design::Rgb;
use opentaskbar_ui::flyout::{
    FlyoutBlock, FlyoutButton, FlyoutIcon, FlyoutSpec, LiveEvent, LiveOutcome, LiveUpdateHandle,
    MetricTab, ProcessTableRow, ProcessTableSort, TrafficColumn,
};
/// Shared logical width (DIP) matching the 3-column HTML design gallery card width.
pub const TEAM_A_FLYOUT_WIDTH_DIPS: f32 = 380.0;

// ---- Storage / Disk Cleanup click IDs ----
pub const STORAGE_TOGGLE_CLEANUP: u32 = 2;
pub const STORAGE_CYCLE_DRIVE: u32 = 3;
pub const STORAGE_REVIEW_CLEAN: u32 = 4;
pub const STORAGE_CANCEL_CONFIRM: u32 = 5;
pub const STORAGE_CONFIRM_CLEAN: u32 = 6;
pub const STORAGE_DONE: u32 = 7;
pub const STORAGE_DRIVE_BASE: u32 = 100;
pub const STORAGE_CHECK_BASE: u32 = 200;

/// Semantic tones aligned to the gallery CSS variables in dark mode and
/// WCAG-AA palette tokens in light mode.
/// Gallery tones come from the shared palette resolver so theme packs, editor
/// overrides and the Windows accent reach every panel.
pub(crate) use super::spec::{GalleryTones, gallery_tones};

/// Formats a decimal number with up to `max_decimals` fractional digits,
/// trimming trailing zeros and using the active culture's decimal separator.
fn format_trimmed_decimal(value: f64, max_decimals: usize) -> String {
    let raw = format!("{value:.max_decimals$}");
    let trimmed = if raw.contains('.') {
        raw.trim_end_matches('0').trim_end_matches('.')
    } else {
        raw.as_str()
    };
    let lang = loc::language().to_ascii_lowercase();
    if lang == "en-us" || lang == "en-gb" {
        trimmed.to_owned()
    } else {
        trimmed.replace('.', ",")
    }
}

/// Formats a storage gigabyte amount cleanly (`331 GB`, `599 GB`, or `1.2 TB`).
pub(crate) fn format_storage_gb(gb: f64) -> String {
    let gb = gb.max(0.0);
    if gb >= 972.8 {
        format!("{} TB", format_trimmed_decimal(gb / 1024.0, 1))
    } else if gb >= 10.0 {
        format!("{} GB", telemetry::culture_number(gb, 0))
    } else {
        format!("{} GB", format_trimmed_decimal(gb, 1))
    }
}

/// Formats reclaimable / cleanup byte amounts (`6.87 GB`, `340 MB`, `12 KB`).
pub(crate) fn format_cleanup_bytes(bytes: u64) -> String {
    const GB: f64 = 1_073_741_824.0;
    const MB: f64 = 1_048_576.0;
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{} GB", format_trimmed_decimal(b / GB, 2))
    } else if b >= MB {
        format!("{} MB", format_trimmed_decimal(b / MB, 0))
    } else if b >= KB {
        format!("{} KB", format_trimmed_decimal(b / KB, 0))
    } else {
        format!("{bytes} B")
    }
}

impl WidgetRuntime {
    /// Builds the redesigned Network Traffic (`#netspeed`) flyout matching the
    /// gallery 1:1: header, 2-column unboxed area-filled download/upload
    /// sparklines with session totals, and the active connection row.
    pub fn build_netspeed_gallery_spec(&self, is_dark: bool) -> FlyoutSpec {
        let tones = gallery_tones(is_dark);
        let net = &self.net;
        let down_series: Vec<f32> = if self.net_down_history.is_empty() {
            vec![net.rx_bps.unwrap_or(0) as f32; 2]
        } else {
            self.net_down_history.iter().map(|&v| v as f32).collect()
        };
        let up_series: Vec<f32> = if self.net_up_history.is_empty() {
            vec![net.tx_bps.unwrap_or(0) as f32; 2]
        } else {
            self.net_up_history.iter().map(|&v| v as f32).collect()
        };
        let traffic_rate = |rate| {
            let speed = network_speed_text(rate);
            if let Some(amount) = speed.strip_suffix("/s") {
                format!(
                    "{amount}/{}",
                    loc::t_fmt("StatsAxisSecondsShort", &[""]).trim()
                )
            } else {
                speed
            }
        };
        let received_total = network_total_text(net.session_rx, net.rx_bps.is_some());
        let sent_total = network_total_text(net.session_tx, net.tx_bps.is_some());
        let connection = if net.adapter_name.is_empty() {
            "—".to_owned()
        } else {
            net.adapter_name.clone()
        };
        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: TEAM_A_FLYOUT_WIDTH_DIPS,
            blocks: vec![
                FlyoutBlock::PanelHeader {
                    glyph: 0xE968,
                    glyph_color: tones.mint,
                    title: loc::t("NetworkUsageTitle"),
                    subtitle: None,
                    action_id: None,
                    action_glyph: None,
                    action_active: false,
                },
                FlyoutBlock::TrafficSplit {
                    left: TrafficColumn {
                        label: loc::t("NetworkDownload"),
                        speed: traffic_rate(net.rx_bps),
                        total: loc::t_fmt("NetworkReceivedTotal", &[&received_total]),
                        samples: down_series,
                        accent: tones.blue,
                    },
                    right: TrafficColumn {
                        label: loc::t("NetworkUpload"),
                        speed: traffic_rate(net.tx_bps),
                        total: loc::t_fmt("NetworkSentTotal", &[&sent_total]),
                        samples: up_series,
                        accent: tones.mint,
                    },
                },
                FlyoutBlock::Spacer(12.0),
                FlyoutBlock::StatRow {
                    label: loc::t("NetworkConnection"),
                    value: connection,
                },
            ],
        }
    }
}

// =========================================================================
// Storage / Disk Cleanup Flyout State Machine & Spec Builder
// =========================================================================

/// Current phase of the inline Disk Cleanup drawer inside the Storage flyout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageCleanupPhase {
    Collapsed,
    Scanning,
    Checklist,
    Confirm,
    Cleaning,
    Done {
        drive: char,
        freed_bytes: u64,
        skipped_files: u64,
    },
}

/// Interactive state for an open Storage / Disk Cleanup flyout.
#[derive(Clone, Debug)]
pub struct StorageFlyoutState {
    pub drives: Vec<telemetry::DriveSpace>,
    pub media_types: HashMap<char, String>,
    pub scans: HashMap<char, Vec<telemetry::CleanupCategory>>,
    pub selected_drive_idx: usize,
    pub checked: HashSet<telemetry::CleanupCategoryKind>,
    pub phase: StorageCleanupPhase,
    reviewed: Option<(char, Vec<telemetry::CleanupCategoryKind>, u64)>,
}

impl StorageFlyoutState {
    #[must_use]
    pub fn new(drives: Vec<telemetry::DriveSpace>) -> Self {
        Self {
            drives,
            media_types: HashMap::new(),
            scans: HashMap::new(),
            selected_drive_idx: 0,
            checked: HashSet::new(),
            phase: StorageCleanupPhase::Collapsed,
            reviewed: None,
        }
    }

    #[must_use]
    pub fn selected_drive(&self) -> Option<&telemetry::DriveSpace> {
        self.drives.get(self.selected_drive_idx)
    }

    #[must_use]
    pub fn selected_drive_letter(&self) -> Option<char> {
        self.selected_drive().map(|d| d.letter.to_ascii_uppercase())
    }

    #[must_use]
    pub fn active_categories(&self) -> &[telemetry::CleanupCategory] {
        self.selected_drive_letter()
            .and_then(|letter| self.scans.get(&letter))
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn selected_bytes(&self) -> u64 {
        self.active_categories()
            .iter()
            .filter(|cat| self.checked.contains(&cat.kind))
            .map(|cat| cat.bytes)
            .fold(0u64, u64::saturating_add)
    }

    #[must_use]
    pub fn selected_kinds(&self) -> Vec<telemetry::CleanupCategoryKind> {
        self.active_categories()
            .iter()
            .filter(|cat| self.checked.contains(&cat.kind))
            .map(|cat| cat.kind)
            .collect()
    }

    #[must_use]
    pub fn reclaimable_bytes_for(&self, letter: char) -> u64 {
        self.scans
            .get(&letter.to_ascii_uppercase())
            .map_or(0, |cats| {
                cats.iter().map(|c| c.bytes).fold(0u64, u64::saturating_add)
            })
    }
}

/// Side effect requested by [`apply_storage_click`] so the pure state machine
/// can be tested thoroughly without touching the filesystem or launching shells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageEffect {
    None,
    OpenDrive(char),
    ScanDrive(char),
    CleanDrive(char, Vec<telemetry::CleanupCategoryKind>),
}

/// Applies one click to `state`, returning any requested asynchronous side effect.
pub fn apply_storage_click(state: &mut StorageFlyoutState, id: u32) -> StorageEffect {
    if id >= STORAGE_CHECK_BASE {
        if state.phase == StorageCleanupPhase::Checklist {
            let idx = (id - STORAGE_CHECK_BASE) as usize;
            if let Some(cat) = state.active_categories().get(idx).cloned()
                && !state.checked.remove(&cat.kind)
            {
                state.checked.insert(cat.kind);
            }
        }
        return StorageEffect::None;
    }
    if (STORAGE_DRIVE_BASE..STORAGE_CHECK_BASE).contains(&id) {
        let idx = (id - STORAGE_DRIVE_BASE) as usize;
        if let Some(drive) = state.drives.get(idx) {
            return StorageEffect::OpenDrive(drive.letter);
        }
        return StorageEffect::None;
    }
    match id {
        STORAGE_TOGGLE_CLEANUP => {
            if state.phase == StorageCleanupPhase::Collapsed {
                state.checked.clear();
                let Some(letter) = state.selected_drive_letter() else {
                    state.phase = StorageCleanupPhase::Checklist;
                    return StorageEffect::None;
                };
                if state.scans.contains_key(&letter) {
                    state.phase = StorageCleanupPhase::Checklist;
                    StorageEffect::None
                } else {
                    state.phase = StorageCleanupPhase::Scanning;
                    StorageEffect::ScanDrive(letter)
                }
            } else if state.phase != StorageCleanupPhase::Cleaning {
                state.checked.clear();
                state.reviewed = None;
                state.phase = StorageCleanupPhase::Collapsed;
                StorageEffect::None
            } else {
                StorageEffect::None
            }
        }
        STORAGE_CYCLE_DRIVE => {
            if state.drives.len() > 1
                && matches!(
                    state.phase,
                    StorageCleanupPhase::Checklist | StorageCleanupPhase::Scanning
                )
            {
                state.selected_drive_idx = (state.selected_drive_idx + 1) % state.drives.len();
                state.checked.clear();
                if let Some(letter) = state.selected_drive_letter() {
                    if state.scans.contains_key(&letter) {
                        state.phase = StorageCleanupPhase::Checklist;
                        return StorageEffect::None;
                    }
                    state.phase = StorageCleanupPhase::Scanning;
                    return StorageEffect::ScanDrive(letter);
                }
            }
            StorageEffect::None
        }
        STORAGE_REVIEW_CLEAN => {
            if state.phase == StorageCleanupPhase::Checklist
                && state.selected_bytes() > 0
                && let Some(letter) = state.selected_drive_letter()
            {
                state.reviewed = Some((letter, state.selected_kinds(), state.selected_bytes()));
                state.phase = StorageCleanupPhase::Confirm;
            }
            StorageEffect::None
        }
        STORAGE_CANCEL_CONFIRM => {
            if state.phase == StorageCleanupPhase::Confirm {
                state.reviewed = None;
                state.phase = StorageCleanupPhase::Checklist;
            }
            StorageEffect::None
        }
        STORAGE_CONFIRM_CLEAN => {
            if state.phase == StorageCleanupPhase::Confirm {
                state.phase = StorageCleanupPhase::Checklist;
                if let Some((letter, kinds, bytes)) = state.reviewed.take()
                    && state.selected_drive_letter() == Some(letter)
                    && letter.is_ascii_uppercase()
                    && !kinds.is_empty()
                    && kinds == state.selected_kinds()
                    && bytes == state.selected_bytes()
                {
                    state.phase = StorageCleanupPhase::Cleaning;
                    return StorageEffect::CleanDrive(letter, kinds);
                }
            }
            StorageEffect::None
        }
        STORAGE_DONE if matches!(state.phase, StorageCleanupPhase::Done { .. }) => {
            state.checked.clear();
            state.phase = StorageCleanupPhase::Collapsed;
            StorageEffect::None
        }
        _ => StorageEffect::None,
    }
}

/// Builds the Storage / Disk Cleanup (`#storage`) `FlyoutSpec` for any phase.
pub fn build_storage_gallery_spec(state: &StorageFlyoutState, is_dark: bool) -> FlyoutSpec {
    let tones = gallery_tones(is_dark);
    let mut blocks = vec![FlyoutBlock::PanelHeader {
        glyph: 0xE7B8,
        glyph_color: tones.mint,
        title: loc::t("StoragePanelTitle"),
        subtitle: None,
        action_id: None,
        action_glyph: None,
        action_active: false,
    }];

    if state.drives.is_empty() {
        blocks.push(FlyoutBlock::Note(loc::t("StorageNoFixedDrives")));
    } else {
        for (idx, d) in state.drives.iter().take(6).enumerate() {
            let letter = d.letter.to_ascii_uppercase();
            let total_gb = d.total_gb.max(0.0);
            let free_gb = d.free_gb.clamp(0.0, total_gb);
            let used_gb = (total_gb - free_gb).max(0.0);
            let reclaim_bytes = state.reclaimable_bytes_for(letter);
            let reclaim_gb = (reclaim_bytes as f64 / 1_073_741_824.0).min(used_gb);
            let denom = total_gb.max(1.0);
            let used_ratio = ((used_gb - reclaim_gb).max(0.0) / denom) as f32;
            let reclaimable_ratio = (reclaim_gb / denom) as f32;
            blocks.push(FlyoutBlock::DriveCapacity {
                id: Some(STORAGE_DRIVE_BASE + idx as u32),
                letter: format!("{letter}:"),
                media_type: state.media_types.get(&letter).cloned(),
                free_text: loc::t_fmt("StorageFreeSpace", &[&format_storage_gb(free_gb)]),
                used_ratio,
                reclaimable_ratio,
                used_tone: tones.mint,
                reclaimable_tone: tones.amber,
                used_total_text: format!(
                    "{} / {}",
                    format_storage_gb(used_gb),
                    format_storage_gb(total_gb)
                ),
                reclaimable_text: (reclaim_bytes > 0).then(|| {
                    loc::t_fmt(
                        "StorageCleanableSpace",
                        &[&format_cleanup_bytes(reclaim_bytes)],
                    )
                }),
            });
        }
        if state.drives.len() > 6 {
            blocks.push(FlyoutBlock::Note(format!("+{}", state.drives.len() - 6)));
        }
    }

    if !state.drives.is_empty() {
        blocks.push(FlyoutBlock::Spacer(1.0));
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(STORAGE_TOGGLE_CLEANUP, loc::t("StorageDiskCleanup"), false)
                .with_glyph(0xEA99)
                .with_tone(tones.mint)
                .with_full_width(true),
        ]));
    }

    if state.phase != StorageCleanupPhase::Collapsed {
        blocks.push(FlyoutBlock::Spacer(4.0));
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::Spacer(8.0));
        let drive_label = state
            .selected_drive_letter()
            .map_or_else(String::new, |ch| format!("{ch}:"));
        match &state.phase {
            StorageCleanupPhase::Collapsed => {}
            StorageCleanupPhase::Scanning => {
                blocks.push(FlyoutBlock::DriveSelectorRow {
                    label: loc::t("StorageFileTypes"),
                    selector_id: STORAGE_CYCLE_DRIVE,
                    drive_label,
                    multiple: state.drives.len() > 1,
                });
                blocks.push(FlyoutBlock::Note(loc::t("StorageScanning")));
            }
            StorageCleanupPhase::Checklist => {
                blocks.push(FlyoutBlock::DriveSelectorRow {
                    label: loc::t("StorageFileTypes"),
                    selector_id: STORAGE_CYCLE_DRIVE,
                    drive_label,
                    multiple: state.drives.len() > 1,
                });
                let categories = state.active_categories();
                if categories.is_empty() {
                    blocks.push(FlyoutBlock::Note(loc::t("StorageCleanupEmpty")));
                } else {
                    for (idx, cat) in categories.iter().enumerate() {
                        blocks.push(FlyoutBlock::CleanupCheckbox {
                            id: STORAGE_CHECK_BASE + idx as u32,
                            label: loc::t(cat.kind.label_key()),
                            size_text: format_cleanup_bytes(cat.bytes),
                            checked: state.checked.contains(&cat.kind),
                            accent: tones.mint,
                        });
                    }
                    let selected_bytes = state.selected_bytes();
                    let label = if selected_bytes > 0 {
                        loc::t_fmt(
                            "StorageCleanAmount",
                            &[&format_cleanup_bytes(selected_bytes)],
                        )
                    } else {
                        loc::t("StorageCleanSelected")
                    };
                    blocks.push(FlyoutBlock::Spacer(12.0));
                    blocks.push(FlyoutBlock::ButtonBar(vec![
                        FlyoutButton::new(STORAGE_REVIEW_CLEAN, label, true)
                            .with_tone(tones.blue)
                            .with_disabled(selected_bytes == 0)
                            .with_full_width(true),
                    ]));
                }
            }
            StorageCleanupPhase::Confirm => {
                let amount = format_cleanup_bytes(state.selected_bytes());
                let names: Vec<String> = state
                    .active_categories()
                    .iter()
                    .filter(|cat| state.checked.contains(&cat.kind))
                    .map(|cat| loc::t(cat.kind.label_key()))
                    .collect();
                blocks.push(FlyoutBlock::SectionHeading(loc::t_fmt(
                    "StorageConfirmTitle",
                    &[&amount, &drive_label],
                )));
                blocks.push(FlyoutBlock::Note(names.join(", ")));
                blocks.push(FlyoutBlock::Spacer(4.0));
                blocks.push(FlyoutBlock::ButtonBar(vec![
                    FlyoutButton::new(STORAGE_CANCEL_CONFIRM, loc::t("Cancel"), false),
                    FlyoutButton::new(STORAGE_CONFIRM_CLEAN, loc::t("StorageConfirmAction"), true)
                        .with_tone(tones.amber),
                ]));
            }
            StorageCleanupPhase::Cleaning => {
                blocks.push(FlyoutBlock::Note(loc::t("StorageCleaning")));
            }
            StorageCleanupPhase::Done {
                drive,
                freed_bytes,
                skipped_files,
            } => {
                let drive_str = format!("{drive}:");
                let freed_str = format_cleanup_bytes(*freed_bytes);
                blocks.push(FlyoutBlock::SectionHeading(loc::t_fmt(
                    "StorageFreedStatus",
                    &[&drive_str, &freed_str],
                )));
                if *skipped_files > 0 {
                    blocks.push(FlyoutBlock::Note(loc::t_fmt(
                        "StorageSkippedFilesNote",
                        &[&skipped_files.to_string()],
                    )));
                }
                blocks.push(FlyoutBlock::Spacer(4.0));
                blocks.push(FlyoutBlock::ButtonBar(vec![
                    FlyoutButton::new(STORAGE_DONE, loc::t("StorageDone"), true)
                        .with_tone(tones.blue)
                        .with_full_width(true),
                ]));
            }
        }
    }

    FlyoutSpec {
        atmosphere: None,
        title: String::new(),
        subtitle: None,
        width_dips: TEAM_A_FLYOUT_WIDTH_DIPS,
        blocks,
    }
}

/// Spawns a non-blocking background worker to detect physical media types (`NVMe SSD`,
/// `SSD`, `HDD`) for fixed drives without touching filesystem entries.
pub fn spawn_drive_media_probe(
    shared: Arc<Mutex<StorageFlyoutState>>,
    letters: Vec<char>,
    notify: LiveUpdateHandle,
) {
    let _ = std::thread::Builder::new()
        .name("otb-drive-media".to_owned())
        .spawn(move || {
            let mut detected = HashMap::new();
            for letter in letters {
                if notify.is_closed() {
                    return;
                }
                if let Some(kind) = telemetry::detect_drive_media_type(letter) {
                    detected.insert(letter.to_ascii_uppercase(), kind.to_owned());
                }
            }
            if !detected.is_empty()
                && let Ok(mut guard) = shared.lock()
            {
                guard.media_types.extend(detected);
                drop(guard);
                notify.notify();
            }
        });
}

/// Spawns a non-blocking on-demand scan of safe reclaimable categories for `letter`.
pub fn spawn_drive_cleanup_scan(
    shared: Arc<Mutex<StorageFlyoutState>>,
    letter: char,
    notify: LiveUpdateHandle,
) {
    let _ = std::thread::Builder::new()
        .name("otb-storage-scan".to_owned())
        .spawn(move || {
            let scan = telemetry::scan_drive_cleanup(letter);
            if notify.is_closed() {
                return;
            }
            if let Ok(mut guard) = shared.lock() {
                guard.scans.insert(scan.drive, scan.categories);
                if guard.phase == StorageCleanupPhase::Scanning
                    && guard.selected_drive_letter() == Some(scan.drive)
                {
                    guard.phase = StorageCleanupPhase::Checklist;
                }
                drop(guard);
                notify.notify();
            }
        });
}

/// Spawns a non-blocking confirmed cleanup worker for the selected categories on `letter`.
pub fn spawn_drive_cleanup_execute(
    shared: Arc<Mutex<StorageFlyoutState>>,
    letter: char,
    kinds: Vec<telemetry::CleanupCategoryKind>,
    notify: LiveUpdateHandle,
) {
    let _ = std::thread::Builder::new()
        .name("otb-storage-clean".to_owned())
        .spawn(move || {
            let result = telemetry::clean_drive_categories(letter, &kinds);
            let fresh_drives = telemetry::sample_drives();
            let fresh_scan = telemetry::scan_drive_cleanup(letter);
            if let Ok(mut guard) = shared.lock() {
                if !fresh_drives.is_empty() {
                    guard.drives = fresh_drives;
                }
                guard.scans.insert(fresh_scan.drive, fresh_scan.categories);
                guard.checked.clear();
                guard.phase = StorageCleanupPhase::Done {
                    drive: letter.to_ascii_uppercase(),
                    freed_bytes: result.freed_bytes,
                    skipped_files: result.skipped_files,
                };
                drop(guard);
                notify.notify();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn netspeed_gallery_spec_contains_header_traffic_split_and_connection() {
        let mut runtime = WidgetRuntime::default();
        runtime.net.rx_bps = Some(347);
        runtime.net.tx_bps = Some(146);
        runtime.net.session_rx = Some(545 * 1024);
        runtime.net.session_tx = Some(6_186_598);
        runtime.net.adapter_name = "Ethernet 2".to_owned();
        let spec = runtime.build_netspeed_gallery_spec(true);
        assert_eq!(spec.width_dips, TEAM_A_FLYOUT_WIDTH_DIPS);
        assert_eq!(spec.blocks.len(), 4);
        assert!(matches!(spec.blocks[0], FlyoutBlock::PanelHeader { .. }));
        assert!(matches!(spec.blocks[1], FlyoutBlock::TrafficSplit { .. }));
        assert!(matches!(spec.blocks[2], FlyoutBlock::Spacer(_)));
        assert!(matches!(
            &spec.blocks[3],
            FlyoutBlock::StatRow { value, .. } if value == "Ethernet 2"
        ));
    }

    #[test]
    fn storage_cleanup_state_machine_requires_explicit_confirmation() {
        let drives = vec![
            telemetry::DriveSpace {
                letter: 'C',
                free_gb: 331.0,
                total_gb: 930.0,
            },
            telemetry::DriveSpace {
                letter: 'D',
                free_gb: 152.0,
                total_gb: 477.0,
            },
        ];
        let mut state = StorageFlyoutState::new(drives);
        assert_eq!(state.phase, StorageCleanupPhase::Collapsed);

        // Clicking cleanup on unscanned drive starts scan (never auto-scans on open).
        assert_eq!(
            apply_storage_click(&mut state, STORAGE_TOGGLE_CLEANUP),
            StorageEffect::ScanDrive('C')
        );
        assert_eq!(state.phase, StorageCleanupPhase::Scanning);

        // Simulate completed scan without touching real disk.
        state.scans.insert(
            'C',
            vec![
                telemetry::CleanupCategory {
                    kind: telemetry::CleanupCategoryKind::TempFiles,
                    bytes: 3_489_660_928,
                    file_count: 140,
                },
                telemetry::CleanupCategory {
                    kind: telemetry::CleanupCategoryKind::RecycleBin,
                    bytes: 1_567_663_063,
                    file_count: 28,
                },
            ],
        );
        state.phase = StorageCleanupPhase::Checklist;

        // Review clean does nothing while 0 boxes are checked.
        assert_eq!(
            apply_storage_click(&mut state, STORAGE_REVIEW_CLEAN),
            StorageEffect::None
        );
        assert_eq!(state.phase, StorageCleanupPhase::Checklist);

        // Check first category -> Review enters Confirm (no deletion yet!).
        assert_eq!(
            apply_storage_click(&mut state, STORAGE_CHECK_BASE),
            StorageEffect::None
        );
        assert_eq!(
            apply_storage_click(&mut state, STORAGE_REVIEW_CLEAN),
            StorageEffect::None
        );
        assert_eq!(state.phase, StorageCleanupPhase::Confirm);

        // Cancel returns to Checklist preserving selection.
        assert_eq!(
            apply_storage_click(&mut state, STORAGE_CANCEL_CONFIRM),
            StorageEffect::None
        );
        assert_eq!(state.phase, StorageCleanupPhase::Checklist);
        assert!(
            state
                .checked
                .contains(&telemetry::CleanupCategoryKind::TempFiles)
        );

        // Re-enter Confirm and explicitly confirm -> returns CleanDrive effect.
        assert_eq!(
            apply_storage_click(&mut state, STORAGE_CONFIRM_CLEAN),
            StorageEffect::None
        );
        let _ = apply_storage_click(&mut state, STORAGE_REVIEW_CLEAN);
        let mut switched = state.clone();
        switched.selected_drive_idx = 1;
        switched.scans.insert('D', state.scans[&'C'].clone());
        assert_eq!(
            apply_storage_click(&mut switched, STORAGE_CONFIRM_CLEAN),
            StorageEffect::None
        );
        let mut changed = state.clone();
        changed
            .checked
            .insert(telemetry::CleanupCategoryKind::RecycleBin);
        assert_eq!(
            apply_storage_click(&mut changed, STORAGE_CONFIRM_CLEAN),
            StorageEffect::None
        );
        assert_eq!(
            apply_storage_click(&mut state, STORAGE_CONFIRM_CLEAN),
            StorageEffect::CleanDrive('C', vec![telemetry::CleanupCategoryKind::TempFiles])
        );
        assert_eq!(state.phase, StorageCleanupPhase::Cleaning);
        assert_eq!(
            apply_storage_click(&mut state, STORAGE_CONFIRM_CLEAN),
            StorageEffect::None
        );

        // Clicking a drive row emits OpenDrive without modifying cleanup state.
        assert_eq!(
            apply_storage_click(&mut state, STORAGE_DRIVE_BASE + 1),
            StorageEffect::OpenDrive('D')
        );
    }

    /// Native offscreen PNG dump harness for Team A (`stats`, `netspeed`, `storage`)
    /// using Turkish comparable fixtures matching the gallery HTML at equal width (380 DIP).
    /// Performs zero real filesystem deletions.
    #[test]
    #[ignore = "offscreen review PNG dump; mutates global locale — run explicitly with --ignored and OPENTASKBAR_TEAM_A_PNG_DIR"]
    fn dump_team_a_flyout_review_pngs() {
        let Some(out_dir) = std::env::var_os("OPENTASKBAR_TEAM_A_PNG_DIR") else {
            return;
        };
        let out_dir = std::path::PathBuf::from(out_dir);
        let prev_lang = loc::language().to_owned();
        loc::set_language("tr-TR");

        let settings = DockSettings::default();
        let mut runtime = WidgetRuntime {
            cpu_pct: 14,
            gpu_pct: 4,
            ram_pct: 52,
            gpu_samples: 6,
            gpu_misses: 0,
            gpu_temp_c: Some(55),
            gpu_engine_name: "3D".to_owned(),
            ..Default::default()
        };
        let cpu_src = [
            19, 22, 16, 14, 18, 28, 44, 31, 20, 17, 19, 24, 16, 21, 29, 26, 43, 68, 45, 33, 22, 26,
            19, 24, 16, 15, 21, 28, 19, 14, 12,
        ];
        let gpu_src = [
            4, 4, 6, 8, 5, 3, 4, 4, 6, 12, 32, 29, 25, 30, 36, 34, 45, 43, 42, 33, 10, 8, 7, 5, 6,
            4, 3, 4, 5, 4, 3,
        ];
        let ram_src = [
            52, 52, 51, 52, 56, 56, 56, 55, 56, 55, 54, 54, 55, 55, 55, 56, 58, 61, 64, 65, 65, 66,
            66, 65, 64, 64, 63, 63, 62, 63, 63,
        ];
        runtime.cpu_pct = cpu_src[30];
        runtime.gpu_pct = gpu_src[30];
        runtime.ram_pct = ram_src[30];
        for i in 0..cpu_src.len() {
            runtime.stats.cpu_history.push(cpu_src[i] as f32 / 100.0);
            runtime.stats.gpu_history.push(gpu_src[i] as f32 / 100.0);
            runtime.stats.ram_history.push(ram_src[i] as f32 / 100.0);
        }
        let stats = runtime.build_stats_spec(&settings, true);
        let _ = opentaskbar_ui::flyout::render_spec_to_png_file(
            &stats,
            true,
            1.0,
            None,
            &out_dir.join("stats.png"),
        );

        // Network traffic fixture.
        runtime.net.rx_bps = Some(347);
        runtime.net.tx_bps = Some(146);
        runtime.net.session_rx = Some(545 * 1024);
        runtime.net.session_tx = Some(6_186_598);
        runtime.net.adapter_name = "Ethernet 2".to_owned();
        runtime.net_down_history = [8, 42, 59, 5, 16, 5, 15, 6, 6, 5].into_iter().collect();
        runtime.net_up_history = [7, 42, 59, 5, 5, 5, 5, 5, 5, 5].into_iter().collect();
        let net_spec = runtime.build_netspeed_gallery_spec(true);
        let _ = opentaskbar_ui::flyout::render_spec_to_png_file(
            &net_spec,
            true,
            1.0,
            None,
            &out_dir.join("netspeed.png"),
        );

        // Storage fixtures (collapsed, checklist, confirm, done) — zero disk writes/deletes.
        let mut storage = StorageFlyoutState::new(vec![
            telemetry::DriveSpace {
                letter: 'C',
                free_gb: 331.0,
                total_gb: 930.0,
            },
            telemetry::DriveSpace {
                letter: 'D',
                free_gb: 152.0,
                total_gb: 477.0,
            },
        ]);
        storage.media_types.insert('C', "NVMe SSD".to_owned());
        storage.media_types.insert('D', "SSD".to_owned());
        storage.scans.insert(
            'C',
            vec![
                telemetry::CleanupCategory {
                    kind: telemetry::CleanupCategoryKind::TempFiles,
                    bytes: 3_489_660_928,
                    file_count: 142,
                },
                telemetry::CleanupCategory {
                    kind: telemetry::CleanupCategoryKind::CrashDumps,
                    bytes: 1_954_210_000,
                    file_count: 12,
                },
                telemetry::CleanupCategory {
                    kind: telemetry::CleanupCategoryKind::ThumbnailCache,
                    bytes: 356_515_840,
                    file_count: 18,
                },
                telemetry::CleanupCategory {
                    kind: telemetry::CleanupCategoryKind::RecycleBin,
                    bytes: 1_567_663_063,
                    file_count: 24,
                },
            ],
        );
        storage.scans.insert(
            'D',
            vec![
                telemetry::CleanupCategory {
                    kind: telemetry::CleanupCategoryKind::TempFiles,
                    bytes: 786_432_000,
                    file_count: 45,
                },
                telemetry::CleanupCategory {
                    kind: telemetry::CleanupCategoryKind::RecycleBin,
                    bytes: 2_254_857_830,
                    file_count: 19,
                },
            ],
        );
        let _ = opentaskbar_ui::flyout::render_spec_to_png_file(
            &build_storage_gallery_spec(&storage, true),
            true,
            1.0,
            None,
            &out_dir.join("storage-collapsed.png"),
        );

        storage.phase = StorageCleanupPhase::Checklist;
        storage
            .checked
            .insert(telemetry::CleanupCategoryKind::TempFiles);
        storage
            .checked
            .insert(telemetry::CleanupCategoryKind::RecycleBin);
        let _ = opentaskbar_ui::flyout::render_spec_to_png_file(
            &build_storage_gallery_spec(&storage, true),
            true,
            1.0,
            None,
            &out_dir.join("storage-cleanup-list.png"),
        );

        storage.phase = StorageCleanupPhase::Confirm;
        let _ = opentaskbar_ui::flyout::render_spec_to_png_file(
            &build_storage_gallery_spec(&storage, true),
            true,
            1.0,
            None,
            &out_dir.join("storage-cleanup-confirm.png"),
        );

        storage.drives[0].free_gb += 4.71;
        if let Some(cats) = storage.scans.get_mut(&'C') {
            cats.retain(|c| {
                !matches!(
                    c.kind,
                    telemetry::CleanupCategoryKind::TempFiles
                        | telemetry::CleanupCategoryKind::RecycleBin
                )
            });
        }
        storage.checked.clear();
        storage.phase = StorageCleanupPhase::Done {
            drive: 'C',
            freed_bytes: 5_057_323_991,
            skipped_files: 0,
        };
        let _ = opentaskbar_ui::flyout::render_spec_to_png_file(
            &build_storage_gallery_spec(&storage, true),
            true,
            1.0,
            None,
            &out_dir.join("storage-cleanup-done.png"),
        );

        loc::set_language(&prev_lang);
    }
}
