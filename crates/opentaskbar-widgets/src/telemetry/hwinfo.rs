//! CPU temperature from HWiNFO's sensor shared memory.
//!
//! Windows exposes no portable CPU temperature API, so the value is only shown when HWiNFO is
//! running with "Shared Memory Support" enabled. Without it the reading is simply absent.

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile,
    VirtualQuery,
};

const SHARED_MEMORY_NAME: &str = "Global\\HWiNFO_SENS_SM2";
/// `HWiS`; HWiNFO rewrites it to `DEAD` when shared memory is switched off.
const SIGNATURE_ACTIVE: u32 = u32::from_le_bytes(*b"HWiS");
const SENSOR_TYPE_TEMPERATURE: u32 = 1;

// Packed `HWiNFO_SENSORS_SHARED_MEM2` header and reading-element field offsets.
const HEADER_LEN: usize = 44;
const READINGS_OFFSET_FIELD: usize = 32;
const READING_SIZE_FIELD: usize = 36;
const READING_COUNT_FIELD: usize = 40;
const READING_LABEL: usize = 12;
const LABEL_LEN: usize = 128;
const READING_UNIT: usize = 268;
const UNIT_LEN: usize = 16;
const READING_VALUE: usize = 284;
const READING_MIN_LEN: usize = READING_VALUE + 8;

/// Package-level CPU sensors in preference order: AMD control temperature first, then Intel.
const CPU_LABELS: [&[u8]; 4] = [
    b"CPU (Tctl/Tdie)",
    b"CPU (Tctl)",
    b"CPU (Tdie)",
    b"CPU Package",
];

/// Current CPU package temperature in °C, or `None` when HWiNFO is not sharing sensor data.
pub fn sample_cpu_temperature() -> Option<f32> {
    let name: Vec<u16> = SHARED_MEMORY_NAME.encode_utf16().chain([0]).collect();
    // SAFETY: `name` is a live NUL-terminated UTF-16 string; the handle is closed below.
    let mapping = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) };
    if mapping.is_null() {
        return None;
    }
    // SAFETY: `mapping` is a valid section handle opened for read access; size 0 maps it whole.
    let view = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0) };
    // SAFETY: the view keeps the section alive, so the handle is no longer needed.
    unsafe { CloseHandle(mapping) };
    if view.Value.is_null() {
        return None;
    }
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: `view` is a mapped address and `info` is a live struct of the passed size.
    let queried = unsafe {
        VirtualQuery(
            view.Value,
            &raw mut info,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    let celsius = (queried != 0).then(|| {
        // SAFETY: `VirtualQuery` reports `RegionSize` readable bytes starting at the view base,
        // and the view stays mapped until `UnmapViewOfFile` below.
        let bytes = unsafe { std::slice::from_raw_parts(view.Value.cast::<u8>(), info.RegionSize) };
        parse_cpu_temperature(bytes)
    });
    // SAFETY: `view` was returned by `MapViewOfFile` and the slice above is no longer used.
    unsafe { UnmapViewOfFile(view) };
    celsius.flatten()
}

/// Finds the preferred CPU temperature reading in a HWiNFO shared-memory snapshot.
pub(crate) fn parse_cpu_temperature(bytes: &[u8]) -> Option<f32> {
    if bytes.len() < HEADER_LEN || read_u32(bytes, 0)? != SIGNATURE_ACTIVE {
        return None;
    }
    let offset = read_u32(bytes, READINGS_OFFSET_FIELD)? as usize;
    let size = read_u32(bytes, READING_SIZE_FIELD)? as usize;
    let count = read_u32(bytes, READING_COUNT_FIELD)? as usize;
    if size < READING_MIN_LEN {
        return None;
    }
    let readings: Vec<&[u8]> = (0..count)
        .map_while(|index| bytes.get(offset + index * size..offset + (index + 1) * size))
        .filter(|reading| read_u32(reading, 0) == Some(SENSOR_TYPE_TEMPERATURE))
        .collect();
    CPU_LABELS.iter().find_map(|label| {
        readings
            .iter()
            .find(|reading| c_str(&reading[READING_LABEL..READING_LABEL + LABEL_LEN]) == *label)
            .and_then(|reading| reading_celsius(reading))
    })
}

fn reading_celsius(reading: &[u8]) -> Option<f32> {
    let raw = f64::from_le_bytes(
        reading
            .get(READING_VALUE..READING_MIN_LEN)?
            .try_into()
            .ok()?,
    );
    let fahrenheit = c_str(&reading[READING_UNIT..READING_UNIT + UNIT_LEN]).ends_with(b"F");
    let celsius = if fahrenheit {
        (raw - 32.0) * 5.0 / 9.0
    } else {
        raw
    };
    (celsius.is_finite() && celsius > 0.0 && celsius < 150.0).then_some(celsius as f32)
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn c_str(bytes: &[u8]) -> &[u8] {
    bytes.split(|&b| b == 0).next().unwrap_or_default()
}
