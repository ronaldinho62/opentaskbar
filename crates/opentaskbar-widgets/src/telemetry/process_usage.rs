//! Per-application CPU, GPU, memory and power usage for the System Stats process lists.
//!
//! Processes come from one `NtQuerySystemInformation` call, which also covers system and
//! elevated processes that `OpenProcess` refuses. GPU load, GPU memory and CPU energy come from
//! one PDH query that only lives while a process list is on screen.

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

/// One application: every process sharing an executable name.
#[derive(Clone, Debug, PartialEq)]
pub struct AppUsage {
    pub name: String,
    pub pids: Vec<u32>,
    pub value: f64,
}

/// Groups `processes` by name and returns the `limit` applications with the highest `value`
/// that reach `minimum`, highest first.
pub fn rank_apps(
    processes: &[ProcessSample],
    limit: usize,
    minimum: f64,
    value: impl Fn(&[&ProcessSample]) -> f64,
) -> Vec<AppUsage> {
    let mut apps: HashMap<&str, Vec<&ProcessSample>> = HashMap::new();
    for process in processes {
        apps.entry(&process.name).or_default().push(process);
    }
    let mut ranked: Vec<AppUsage> = apps
        .into_iter()
        .map(|(name, members)| AppUsage {
            name: name.to_owned(),
            pids: members.iter().map(|process| process.pid).collect(),
            value: value(&members),
        })
        .filter(|app| app.value.is_finite() && app.value >= minimum)
        .collect();
    ranked.sort_by(|a, b| {
        b.value
            .total_cmp(&a.value)
            .then_with(|| a.name.cmp(&b.name))
    });
    ranked.truncate(limit);
    ranked
}

/// Cumulative CPU time per `(pid, creation time)`.
type CpuTimes = HashMap<(u32, u64), u64>;

/// CPU time every process used since `previous`, keyed by pid. A process started in between
/// counts in full; one that exited is simply gone.
pub(crate) fn cpu_time_since(
    previous: &CpuTimes,
    processes: &[ProcessSample],
) -> HashMap<u32, u64> {
    processes
        .iter()
        .map(|process| {
            let before = previous
                .get(&(process.pid, process.created))
                .copied()
                .unwrap_or(0);
            (process.pid, process.cpu_time.saturating_sub(before))
        })
        .collect()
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
pub fn sample_processes() -> Vec<ProcessSample> {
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
    pub engines: HashMap<u32, Vec<EngineLoad>>,
    /// Bytes of graphics memory resident on the adapter, keyed by pid.
    pub gpu_memory: HashMap<u32, f64>,
    /// Power drawn by the CPU cores in watts, when Windows exposes the energy meter.
    pub cpu_watts: Option<f64>,
    /// NVIDIA board power in watts and the adapter LUIDs it belongs to.
    pub gpu_power: Option<(f64, Vec<String>)>,
}

impl UsageCounters {
    /// GPU load of an application as Task Manager reports it: its busiest engine.
    pub fn gpu_percent(&self, pids: &[u32]) -> f64 {
        let mut by_engine: HashMap<&str, f64> = HashMap::new();
        for load in self.loads(pids) {
            *by_engine.entry(&load.engine).or_default() += load.percent;
        }
        by_engine.into_values().fold(0.0, f64::max).min(100.0)
    }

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
        let mut engines: HashMap<u32, Vec<EngineLoad>> = HashMap::new();
        for (instance, percent) in self.values(self.engines) {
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

// --- Sweeps ---

/// The process list of one sweep with the CPU time used since the previous one.
pub struct ProcessSweep {
    pub processes: Vec<ProcessSample>,
    /// `None` on the first sweep, which has nothing to compare with.
    pub cpu: Option<CpuUsage>,
}

/// CPU time used between two sweeps.
pub struct CpuUsage {
    pub time: HashMap<u32, u64>,
    /// Time all logical CPUs together offered.
    pub capacity: f64,
}

impl CpuUsage {
    pub fn percent(&self, pids: &[u32]) -> f64 {
        let used: u64 = pids.iter().filter_map(|pid| self.time.get(pid)).sum();
        (used as f64 / self.capacity * 100.0).clamp(0.0, 100.0)
    }

    /// Estimated share of `core_watts`, split by CPU time.
    pub fn watts(&self, pids: &[u32], core_watts: f64) -> f64 {
        let total: u64 = self.time.values().sum();
        let used: u64 = pids.iter().filter_map(|pid| self.time.get(pid)).sum();
        if total == 0 {
            0.0
        } else {
            core_watts * used as f64 / total as f64
        }
    }
}

/// Keeps what consecutive sweeps compare against.
#[derive(Default)]
pub struct UsageSampler {
    baseline: Option<(Instant, CpuTimes)>,
    counters: Option<UsageQuery>,
}

impl UsageSampler {
    pub fn sweep(&mut self) -> ProcessSweep {
        let processes = sample_processes();
        let now = Instant::now();
        let times = processes
            .iter()
            .map(|process| ((process.pid, process.created), process.cpu_time))
            .collect();
        let cpu = self.baseline.replace((now, times)).and_then(|(at, times)| {
            let elapsed = now.saturating_duration_since(at).as_nanos() as f64 / 100.0;
            let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
            (elapsed > 0.0).then(|| CpuUsage {
                time: cpu_time_since(&times, &processes),
                capacity: elapsed * cpus as f64,
            })
        });
        ProcessSweep { processes, cpu }
    }

    /// Opens the GPU and energy counters. `true` when they are new and need a moment before
    /// [`Self::read_counters`] has a rate to report.
    pub fn open_counters(&mut self) -> bool {
        if self.counters.is_some() {
            return false;
        }
        self.counters = UsageQuery::open();
        self.counters.is_some()
    }

    pub fn close_counters(&mut self) {
        self.counters = None;
    }

    /// Current readings; empty when this system has none of the counters.
    pub fn read_counters(&mut self) -> UsageCounters {
        self.counters
            .as_mut()
            .map_or_else(UsageCounters::default, UsageQuery::read)
    }
}
