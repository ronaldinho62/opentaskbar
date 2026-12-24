//! Per-application CPU, GPU, memory and power usage for the System Stats process table.
//!
//! Processes come from one `NtQuerySystemInformation` call, which also covers system and
//! elevated processes that `OpenProcess` refuses. GPU load, GPU memory and CPU energy come from
//! one PDH query that only lives while the table is on screen.

use crate::telemetry::*;

/// One running process with its memory and cumulative CPU time.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessSample {
    pub pid: u32,
    /// Creation time; together with `pid` it identifies a process across pid reuse.
    pub created: u64,
    /// Image name without the `.exe` extension.
    pub name: String,
    /// Working set.
    pub bytes: u64,
    /// Cumulative kernel + user time in 100 ns units.
    pub cpu_time: u64,
}

// --- Process list ---

const SYSTEM_PROCESS_INFORMATION_CLASS: i32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32.cast_signed();
/// The kernel's compressed page store is memory management, not an application.
const MEMORY_COMPRESSION: &str = "Memory Compression";

// Field offsets of the native `SYSTEM_PROCESS_INFORMATION`; everything after the image name
// depends on the pointer size.
const ENTRY_NEXT: usize = 0;
const ENTRY_CREATED: usize = 32;
const ENTRY_USER_TIME: usize = 40;
const ENTRY_KERNEL_TIME: usize = 48;
const ENTRY_NAME_LEN: usize = 56;
#[cfg(target_pointer_width = "64")]
const ENTRY_NAME_PTR: usize = 64;
#[cfg(target_pointer_width = "64")]
const ENTRY_PID: usize = 80;
#[cfg(target_pointer_width = "64")]
const ENTRY_WORKING_SET: usize = 144;
#[cfg(target_pointer_width = "32")]
const ENTRY_NAME_PTR: usize = 60;
#[cfg(target_pointer_width = "32")]
const ENTRY_PID: usize = 68;
#[cfg(target_pointer_width = "32")]
const ENTRY_WORKING_SET: usize = 104;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(
        class: i32,
        information: *mut c_void,
        length: u32,
        return_length: *mut u32,
    ) -> i32;
}

/// Every running process except the idle process.
pub(crate) fn list_processes() -> Vec<ProcessSample> {
    let mut buffer = vec![0u64; 128 * 1024];
    // The list can grow between two calls, so retry with headroom a bounded number of times.
    for _ in 0..4 {
        let length = u32::try_from(size_of_val(buffer.as_slice())).unwrap_or(u32::MAX);
        let mut needed = 0u32;
        // SAFETY: `buffer` is a live, 8-byte aligned allocation of `length` bytes.
        let status = unsafe {
            NtQuerySystemInformation(
                SYSTEM_PROCESS_INFORMATION_CLASS,
                buffer.as_mut_ptr().cast(),
                length,
                &raw mut needed,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            buffer.resize((needed as usize + 256 * 1024).div_ceil(size_of::<u64>()), 0);
            continue;
        }
        if status < 0 {
            return Vec::new();
        }
        // SAFETY: plain integers viewed as the initialized bytes they consist of.
        let bytes = unsafe {
            std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), size_of_val(buffer.as_slice()))
        };
        return parse_process_list(bytes, buffer.as_ptr() as usize);
    }
    Vec::new()
}

/// Decodes a `SYSTEM_PROCESS_INFORMATION` list that was written at address `base`.
pub(crate) fn parse_process_list(bytes: &[u8], base: usize) -> Vec<ProcessSample> {
    let mut processes = Vec::with_capacity(256);
    let mut entry = 0usize;
    while let Some(process) = bytes.get(entry..) {
        let (Some(next), Some(pid)) = (
            read_u32(process, ENTRY_NEXT),
            read_usize(process, ENTRY_PID),
        ) else {
            break;
        };
        let pid = u32::try_from(pid).unwrap_or(0);
        if pid != 0
            && let Some(sample) = parse_process(bytes, base, process, pid)
            && !sample.name.is_empty()
            && sample.name != MEMORY_COMPRESSION
        {
            processes.push(sample);
        }
        if next == 0 {
            break;
        }
        entry += next as usize;
    }
    processes
}

fn parse_process(bytes: &[u8], base: usize, process: &[u8], pid: u32) -> Option<ProcessSample> {
    let name_len = usize::from(u16::from_le_bytes(
        process
            .get(ENTRY_NAME_LEN..ENTRY_NAME_LEN + 2)?
            .try_into()
            .ok()?,
    ));
    let name_at = read_usize(process, ENTRY_NAME_PTR)?.checked_sub(base)?;
    let name: Vec<u16> = bytes
        .get(name_at..name_at.checked_add(name_len)?)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .collect();
    Some(ProcessSample {
        pid,
        created: read_u64(process, ENTRY_CREATED)?,
        name: process_name_from_path(&String::from_utf16_lossy(&name)),
        bytes: read_usize(process, ENTRY_WORKING_SET)? as u64,
        cpu_time: read_u64(process, ENTRY_USER_TIME)?
            .saturating_add(read_u64(process, ENTRY_KERNEL_TIME)?),
    })
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn read_usize(bytes: &[u8], at: usize) -> Option<usize> {
    let field = bytes.get(at..at + size_of::<usize>())?;
    Some(usize::from_le_bytes(field.try_into().ok()?))
}

// --- GPU and energy counters ---

/// Load one process puts on one GPU engine.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineLoad {
    /// Adapter and engine, e.g. `0x00000000_0x00014594_phys_0_eng_0`.
    pub engine: String,
    /// Engine kind, e.g. `3D` or `VideoEncode`.
    pub kind: String,
    pub percent: f64,
}

/// One reading of the per-process GPU counters and the hardware power meters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UsageCounters {
    /// GPU utilization by process ID, see [`gpu_per_process`].
    pub gpu_percent: HashMap<u32, f32>,
    pub engines: HashMap<u32, Vec<EngineLoad>>,
    /// Bytes of graphics memory resident on the adapter, keyed by pid.
    pub gpu_memory: HashMap<u32, f64>,
    /// Power drawn by the CPU cores in watts, when Windows exposes the energy meter.
    pub cpu_watts: Option<f64>,
    /// NVIDIA board power in watts and the adapter LUIDs it belongs to.
    pub gpu_power: Option<(f64, Vec<String>)>,
}

impl UsageCounters {
    pub fn gpu_bytes(&self, pids: &[u32]) -> f64 {
        pids.iter().filter_map(|pid| self.gpu_memory.get(pid)).sum()
    }

    /// Estimated board power an application causes. The meter covers the whole board, so it is
    /// split by shader load; video and copy engines draw little and are left out. Below full
    /// load the unused share stays with the idle board instead of the few active applications.
    pub fn gpu_watts(&self, pids: &[u32]) -> f64 {
        let Some((watts, adapters)) = &self.gpu_power else {
            return 0.0;
        };
        let shader_load = |loads: &mut dyn Iterator<Item = &EngineLoad>| -> f64 {
            loads
                .filter(|load| {
                    is_shader_engine(&load.kind)
                        && adapters.iter().any(|luid| load.engine.starts_with(luid))
                })
                .map(|load| load.percent)
                .sum()
        };
        let total = shader_load(&mut self.engines.values().flatten()).max(100.0);
        watts * shader_load(&mut self.loads(pids)) / total
    }

    fn loads<'a>(&'a self, pids: &'a [u32]) -> impl Iterator<Item = &'a EngineLoad> {
        pids.iter()
            .filter_map(|pid| self.engines.get(pid))
            .flatten()
    }
}

fn is_shader_engine(kind: &str) -> bool {
    let kind = kind.to_ascii_lowercase();
    ["3d", "compute", "cuda", "graphics"]
        .iter()
        .any(|name| kind.contains(name))
}

/// Splits `pid_1234_luid_0x…_0x…_phys_0[_eng_0_engtype_3D]` into the pid and the rest after
/// `luid_`.
pub(crate) fn split_gpu_instance(instance: &str) -> Option<(u32, &str)> {
    let (pid, rest) = instance.strip_prefix("pid_")?.split_once("_luid_")?;
    Some((pid.parse().ok()?, rest))
}

/// CPU core power in watts from the energy meter's `(instance, milliwatts)` readings: the
/// per-core meters, else the core domain, else the whole package.
pub(crate) fn cpu_core_watts(readings: &[(String, f64)]) -> Option<f64> {
    ["_core", "_pp0", "_pkg"].iter().find_map(|domain| {
        let milliwatts: f64 = readings
            .iter()
            .filter(|(instance, _)| instance.to_ascii_lowercase().ends_with(domain))
            .map(|(_, value)| value)
            .sum();
        (milliwatts > 0.0).then_some(milliwatts / 1000.0)
    })
}

/// The PDH query behind [`UsageCounters`]. Rates need two collections, so it stays open
/// between sweeps.
struct UsageQuery {
    query: isize,
    engines: isize,
    /// Dedicated usage counts surfaces shared with the compositor once per process; local usage
    /// does not, but includes system memory on integrated GPUs. The smaller one is right on both.
    dedicated: isize,
    local: isize,
    energy: isize,
    buffer: Vec<u64>,
}

impl UsageQuery {
    /// Opens the query and collects its baseline.
    fn open() -> Option<Self> {
        let mut query = 0isize;
        // SAFETY: `query` is a live out pointer; a null source selects live counters.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &raw mut query) } != 0 || query == 0 {
            return None;
        }
        // A counter missing on this system keeps handle 0 and reads as empty.
        let add = |path: &str| {
            let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
            let mut counter = 0isize;
            // SAFETY: `query` is open and `path` is NUL-terminated.
            let status =
                unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &raw mut counter) };
            if status == 0 { counter } else { 0 }
        };
        let opened = Self {
            query,
            engines: add(GPU_ENGINE_PATH),
            dedicated: add(r"\GPU Process Memory(*)\Dedicated Usage"),
            local: add(r"\GPU Process Memory(*)\Local Usage"),
            energy: add(r"\Energy Meter(*)\Power"),
            buffer: vec![0u64; 4096],
        };
        // SAFETY: `query` is open.
        unsafe { PdhCollectQueryData(query) };
        Some(opened)
    }

    fn read(&mut self) -> UsageCounters {
        // SAFETY: the query stays open until drop.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return UsageCounters::default();
        }
        let items = self.values(self.engines);
        let gpu_percent = gpu_per_process(&items);
        let mut engines: HashMap<u32, Vec<EngineLoad>> = HashMap::new();
        for (instance, percent) in items {
            if let Some((pid, rest)) = split_gpu_instance(&instance)
                && let Some((engine, kind)) = rest.rsplit_once("_engtype_")
            {
                engines.entry(pid).or_default().push(EngineLoad {
                    engine: engine.to_owned(),
                    kind: kind.to_owned(),
                    percent,
                });
            }
        }
        let local: HashMap<String, f64> = self.values(self.local).into_iter().collect();
        let mut gpu_memory: HashMap<u32, f64> = HashMap::new();
        for (instance, dedicated) in self.values(self.dedicated) {
            if let Some((pid, _)) = split_gpu_instance(&instance) {
                let resident = local
                    .get(&instance)
                    .map_or(0.0, |local| local.min(dedicated));
                *gpu_memory.entry(pid).or_default() += resident;
            }
        }
        UsageCounters {
            gpu_percent,
            engines,
            gpu_memory,
            cpu_watts: cpu_core_watts(&self.values(self.energy)),
            gpu_power: sample_nvml_power().map(|watts| (watts, nvidia_adapter_luids())),
        }
    }

    /// Positive values of a wildcard counter with their instance names.
    fn values(&mut self, counter: isize) -> Vec<(String, f64)> {
        if counter == 0 {
            return Vec::new();
        }
        // SAFETY: `counter` belongs to this open query; item names point into `buffer`, which
        // is not touched before they are copied.
        unsafe {
            pdh_counter_items(counter, &mut self.buffer)
                .iter()
                .filter(|item| {
                    item.value.status <= 1 && item.value.value.is_finite() && item.value.value > 0.0
                })
                .map(|item| (pdh_wide_string(item.name), item.value.value))
                .collect()
        }
    }
}

impl Drop for UsageQuery {
    fn drop(&mut self) {
        // SAFETY: `query` came from `PdhOpenQueryW` and is closed exactly once here.
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Copies a PDH-owned NUL-terminated wide string (`szName`) into a Rust `String`.
unsafe fn pdh_wide_string(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: PDH supplies a valid NUL-terminated wide string for each formatted item.
    unsafe {
        let mut len = 0usize;
        while len < 1024 && *text.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
    }
}

/// Formatted values of every instance of a wildcard `counter`; empty when it has no data.
///
/// # Safety
/// `counter` must belong to an open query. Item names point into `buffer`.
unsafe fn pdh_counter_items(counter: isize, buffer: &mut Vec<u64>) -> &[PdhFmtItemW] {
    let mut count = 0u32;
    let mut read = |buffer: &mut Vec<u64>| {
        let mut size = size_of_val(buffer.as_slice()) as u32;
        // SAFETY: `buffer` is live, 8-byte aligned and `size` bytes long.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &raw mut size,
                &raw mut count,
                buffer.as_mut_ptr().cast(),
            )
        };
        (status, size)
    };
    let (mut status, size) = read(buffer);
    if status == PDH_MORE_DATA && size > 0 {
        buffer.resize((size as usize).div_ceil(size_of::<u64>()), 0);
        (status, _) = read(buffer);
    }
    if status != 0 {
        return &[];
    }
    let capacity = size_of_val(buffer.as_slice()) / size_of::<PdhFmtItemW>();
    // SAFETY: PDH wrote `count` items at the start of `buffer`.
    unsafe {
        std::slice::from_raw_parts(
            buffer.as_ptr().cast::<PdhFmtItemW>(),
            (count as usize).min(capacity),
        )
    }
}

/// Keeps the counters open between sweeps, because rates compare consecutive readings.
#[derive(Default)]
pub struct UsageSampler {
    counters: Option<UsageQuery>,
}

impl UsageSampler {
    /// Current readings; the first call waits briefly for a baseline. `None` when this system
    /// has no GPU engine counter.
    pub fn read(&mut self) -> Option<UsageCounters> {
        if self.counters.is_none() {
            self.counters = UsageQuery::open();
            std::thread::sleep(GPU_PRIME_INTERVAL);
        }
        self.counters
            .as_mut()
            .filter(|query| query.engines != 0)
            .map(UsageQuery::read)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/process_usage_tests.rs"]
mod tests;
