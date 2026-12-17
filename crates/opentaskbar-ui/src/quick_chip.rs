//! Quick Settings dock chip items and geometry (fork-only chip with selectable controls).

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
