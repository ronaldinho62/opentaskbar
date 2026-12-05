//! Which System Stats meters the chip shows and in what order. Settings
//! without these keys keep the original layout: CPU, its temperature
//! (following the CPU switch), memory, GPU, GPU temperature.

use opentaskbar_core::settings::{DockSettings, stats_meters};

use crate::widgets::{setting_bool, setting_value};

/// Widget setting with the meter order, as a list of [`StatsMeter`] ids.
pub const STATS_METER_ORDER_SETTING: &str = "StatsMeterOrder";
/// Widget setting for the CPU temperature meter; absent follows the CPU meter.
pub const STATS_CPU_TEMPERATURE_SETTING: &str = "StatsCpuTemperature";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsMeter {
    Cpu,
    CpuTemperature,
    Memory,
    Gpu,
    GpuTemperature,
}

impl StatsMeter {
    pub const DEFAULT_ORDER: [Self; 5] = [
        Self::Cpu,
        Self::CpuTemperature,
        Self::Memory,
        Self::Gpu,
        Self::GpuTemperature,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Cpu => "Cpu",
            Self::CpuTemperature => "CpuTemperature",
            Self::Memory => "Memory",
            Self::Gpu => "Gpu",
            Self::GpuTemperature => "GpuTemperature",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        Self::DEFAULT_ORDER
            .into_iter()
            .find(|meter| meter.id() == id)
    }

    /// The `StatsMeters` bit of the meters that have one.
    pub fn flag(self) -> Option<u32> {
        let flag = match self {
            Self::Cpu => stats_meters::CPU,
            Self::CpuTemperature => return None,
            Self::Memory => stats_meters::MEMORY,
            Self::Gpu => stats_meters::GPU,
            Self::GpuTemperature => stats_meters::GPU_TEMPERATURE,
        };
        Some(flag as u32)
    }

    pub fn enabled(self, settings: &DockSettings) -> bool {
        let cpu = settings.stats_meters & stats_meters::CPU as u32 != 0;
        match self.flag() {
            Some(flag) => settings.stats_meters & flag != 0,
            None => setting_bool(settings, STATS_CPU_TEMPERATURE_SETTING, cpu),
        }
    }
}

/// Every meter once, in the saved order; unknown or repeated ids are skipped
/// and meters missing from the list keep their default place at the end.
pub fn normalized_order<'a>(ids: impl IntoIterator<Item = &'a str>) -> [StatsMeter; 5] {
    let mut order = Vec::with_capacity(StatsMeter::DEFAULT_ORDER.len());
    for meter in ids
        .into_iter()
        .filter_map(StatsMeter::from_id)
        .chain(StatsMeter::DEFAULT_ORDER)
    {
        if !order.contains(&meter) {
            order.push(meter);
        }
    }
    let mut out = StatsMeter::DEFAULT_ORDER;
    out.copy_from_slice(&order);
    out
}

pub fn stats_meter_order(settings: &DockSettings) -> [StatsMeter; 5] {
    let saved = setting_value(settings, STATS_METER_ORDER_SETTING);
    let ids = saved
        .as_ref()
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str);
    normalized_order(ids)
}

/// `order` with `meter` swapped with its neighbour; unchanged at either end.
pub fn moved(mut order: [StatsMeter; 5], meter: StatsMeter, up: bool) -> [StatsMeter; 5] {
    if let Some(at) = order.iter().position(|&m| m == meter) {
        let target = if up { at.checked_sub(1) } else { Some(at + 1) };
        if let Some(target) = target.filter(|&target| target < order.len()) {
            order.swap(at, target);
        }
    }
    order
}

pub fn order_setting_value(order: &[StatsMeter; 5]) -> serde_json::Value {
    serde_json::Value::Array(
        order
            .iter()
            .map(|meter| serde_json::Value::from(meter.id()))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use StatsMeter::*;

    #[test]
    fn missing_or_empty_order_keeps_the_original_layout() {
        assert_eq!(normalized_order([]), StatsMeter::DEFAULT_ORDER);
        assert_eq!(
            stats_meter_order(&DockSettings::default()),
            StatsMeter::DEFAULT_ORDER
        );
    }

    #[test]
    fn saved_order_is_completed_and_cleaned() {
        assert_eq!(
            normalized_order(["Gpu", "Bogus", "Memory", "Gpu"]),
            [Gpu, Memory, Cpu, CpuTemperature, GpuTemperature]
        );
    }

    #[test]
    fn moving_swaps_with_the_neighbour_and_stops_at_the_ends() {
        let order = StatsMeter::DEFAULT_ORDER;
        assert_eq!(
            moved(order, Memory, true),
            [Cpu, Memory, CpuTemperature, Gpu, GpuTemperature]
        );
        assert_eq!(moved(order, Cpu, true), order);
        assert_eq!(moved(order, GpuTemperature, false), order);
    }

    #[test]
    fn order_round_trips_through_the_setting() {
        let order = [GpuTemperature, Gpu, Memory, CpuTemperature, Cpu];
        let mut settings = DockSettings::default();
        crate::widgets::set_setting(
            &mut settings,
            STATS_METER_ORDER_SETTING,
            order_setting_value(&order),
        );
        assert_eq!(stats_meter_order(&settings), order);
    }

    #[test]
    fn cpu_temperature_follows_the_cpu_meter_until_set() {
        let mut settings = DockSettings::default();
        assert!(CpuTemperature.enabled(&settings));
        settings.stats_meters &= !(stats_meters::CPU as u32);
        assert!(!CpuTemperature.enabled(&settings));
        crate::widgets::set_setting(
            &mut settings,
            STATS_CPU_TEMPERATURE_SETTING,
            serde_json::Value::Bool(true),
        );
        assert!(CpuTemperature.enabled(&settings));
        assert!(!Cpu.enabled(&settings));
    }
}
