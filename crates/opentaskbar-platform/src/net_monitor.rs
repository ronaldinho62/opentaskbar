//! Per-process network traffic from an elevated helper.
//!
//! Windows reports which process sends and receives how many bytes only through
//! the Microsoft-Windows-Kernel-Network ETW provider, and only an administrator
//! may start that trace. The dock stays unelevated: an elevated copy of the
//! executable (`--net-monitor`, see [`helper`]) runs the trace and publishes
//! cumulative per-process byte counts in a small named shared-memory section
//! that the dock reads ([`SnapshotReader`]). [`setup`] installs that copy and
//! its on-demand scheduled task once, behind a single UAC prompt.

use std::sync::atomic::{AtomicU32, Ordering, fence};

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};

pub mod etw;
pub mod helper;
pub mod setup;

/// Shared section the helper publishes into (session-local namespace).
const MAPPING_NAME: &str = r"Local\OpenTaskbar.NetMonitor";
/// Manual-reset event the dock sets to stop the helper.
const STOP_EVENT_NAME: &str = r"Local\OpenTaskbar.NetMonitor.Stop";
/// Held by the running helper so a second launch exits at once.
const INSTANCE_MUTEX_NAME: &str = r"Local\OpenTaskbar.NetMonitor.Instance";

/// Full access for SYSTEM and administrators, read access (and, for the stop
/// event, `SYNCHRONIZE | EVENT_MODIFY_STATE`) for the interactive user, and a
/// medium integrity label so the unelevated dock may use what it is granted.
const SECTION_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GR;;;IU)S:(ML;;NW;;;ME)";
const STOP_EVENT_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x100002;;;IU)S:(ML;;NW;;;ME)";

const MAGIC: u32 = u32::from_le_bytes(*b"OTNM");
/// Bumped whenever the section layout changes.
const PROTOCOL: u32 = 1;
/// Processes published at most; the busiest are kept when there are more.
pub const MAX_PROCESSES: usize = 1024;
const HEADER_LEN: usize = 32;
const ENTRY_LEN: usize = 24;
const SEQ_OFFSET: usize = 8;
const SECTION_LEN: usize = HEADER_LEN + MAX_PROCESSES * ENTRY_LEN;

/// Cumulative bytes one process received and sent since the helper started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessTraffic {
    pub pid: u32,
    pub received: u64,
    pub sent: u64,
}

/// One consistent read of the section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// [`build_id`] of the helper that wrote it.
    pub build: u64,
    pub processes: Vec<ProcessTraffic>,
}

/// Identifies the executable build, so the dock notices a helper copy left over
/// from an older version and asks for it to be installed again.
pub fn build_id() -> u64 {
    // FNV-1a: stable across runs, unlike `DefaultHasher`.
    env!("CARGO_PKG_VERSION")
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Writes the header (except the sequence word) and entries into `buf`, which
/// must be [`SECTION_LEN`] bytes. The busiest processes win when there are
/// more than [`MAX_PROCESSES`].
fn encode(buf: &mut [u8], build: u64, processes: &[ProcessTraffic]) {
    let mut ordered: Vec<&ProcessTraffic> = processes.iter().collect();
    if ordered.len() > MAX_PROCESSES {
        ordered.sort_unstable_by_key(|p| std::cmp::Reverse(p.received.saturating_add(p.sent)));
        ordered.truncate(MAX_PROCESSES);
    }
    buf[0..4].copy_from_slice(&MAGIC.to_le_bytes());
    buf[4..8].copy_from_slice(&PROTOCOL.to_le_bytes());
    buf[12..16].copy_from_slice(&(ordered.len() as u32).to_le_bytes());
    buf[16..24].copy_from_slice(&build.to_le_bytes());
    for (index, process) in ordered.iter().enumerate() {
        let base = HEADER_LEN + index * ENTRY_LEN;
        buf[base..base + 4].copy_from_slice(&process.pid.to_le_bytes());
        buf[base + 8..base + 16].copy_from_slice(&process.received.to_le_bytes());
        buf[base + 16..base + 24].copy_from_slice(&process.sent.to_le_bytes());
    }
}

fn read_u32(buf: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
}

fn read_u64(buf: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(buf.get(at..at + 8)?.try_into().ok()?))
}

/// Parses a section image; `None` for a foreign, newer or truncated layout.
fn decode(buf: &[u8]) -> Option<Snapshot> {
    if read_u32(buf, 0)? != MAGIC || read_u32(buf, 4)? != PROTOCOL {
        return None;
    }
    let count = read_u32(buf, 12)? as usize;
    if count > MAX_PROCESSES {
        return None;
    }
    let processes = (0..count)
        .map(|index| {
            let base = HEADER_LEN + index * ENTRY_LEN;
            Some(ProcessTraffic {
                pid: read_u32(buf, base)?,
                received: read_u64(buf, base + 8)?,
                sent: read_u64(buf, base + 16)?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Snapshot {
        build: read_u64(buf, 16)?,
        processes,
    })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Security descriptor parsed from SDDL, freed on drop.
struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

impl SecurityDescriptor {
    fn from_sddl(sddl: &str) -> Option<Self> {
        let sddl = wide(sddl);
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: null-terminated SDDL; the descriptor is LocalFree'd in Drop.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &raw mut descriptor,
                std::ptr::null_mut(),
            )
        };
        (ok != 0 && !descriptor.is_null()).then_some(Self(descriptor))
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe { LocalFree(self.0 as HLOCAL) };
    }
}

/// Owned kernel handle closed on drop.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a valid handle owned by this wrapper, closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Mapped view of the section, unmapped before its mapping handle closes.
struct View {
    address: MEMORY_MAPPED_VIEW_ADDRESS,
    _mapping: Handle,
}

impl View {
    fn map(mapping: HANDLE, access: u32) -> Option<Self> {
        let mapping = Handle(mapping);
        // SAFETY: `mapping` is a live section of at least SECTION_LEN bytes.
        let address = unsafe { MapViewOfFile(mapping.0, access, 0, 0, SECTION_LEN) };
        (!address.Value.is_null()).then_some(Self {
            address,
            _mapping: mapping,
        })
    }

    fn base(&self) -> *mut u8 {
        self.address.Value.cast()
    }

    /// The sequence word: odd while the helper is writing.
    fn seq(&self) -> &AtomicU32 {
        // SAFETY: the view is SECTION_LEN bytes, page aligned, so the 4-byte
        // word at SEQ_OFFSET is in bounds and aligned; it lives as long as `self`.
        unsafe { &*self.base().add(SEQ_OFFSET).cast::<AtomicU32>() }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: the address came from MapViewOfFile and is unmapped once.
        unsafe { UnmapViewOfFile(self.address) };
    }
}

/// Helper side: creates the section and publishes snapshots into it.
pub(crate) struct SnapshotWriter {
    view: View,
    scratch: Vec<u8>,
}

impl SnapshotWriter {
    pub(crate) fn create() -> Option<Self> {
        let descriptor = SecurityDescriptor::from_sddl(SECTION_SDDL)?;
        let attributes = descriptor.attributes();
        let name = wide(MAPPING_NAME);
        // SAFETY: pagefile-backed section with a valid name and descriptor.
        let mapping = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                &raw const attributes,
                PAGE_READWRITE,
                0,
                SECTION_LEN as u32,
                name.as_ptr(),
            )
        };
        if mapping.is_null() {
            return None;
        }
        Some(Self {
            view: View::map(mapping, FILE_MAP_WRITE)?,
            scratch: vec![0; SECTION_LEN],
        })
    }

    /// Seqlock write: the sequence word is odd while the body changes, so a
    /// reader never accepts a torn image.
    pub(crate) fn publish(&mut self, processes: &[ProcessTraffic]) {
        self.scratch.fill(0);
        encode(&mut self.scratch, build_id(), processes);
        let seq = self.view.seq();
        let start = seq.load(Ordering::Relaxed) | 1;
        seq.store(start, Ordering::Relaxed);
        fence(Ordering::Release);
        let base = self.view.base();
        // SAFETY: both ranges lie inside the SECTION_LEN-byte view and skip the
        // sequence word, which is only touched atomically.
        unsafe {
            std::ptr::copy_nonoverlapping(self.scratch.as_ptr(), base, SEQ_OFFSET);
            std::ptr::copy_nonoverlapping(
                self.scratch.as_ptr().add(SEQ_OFFSET + 4),
                base.add(SEQ_OFFSET + 4),
                SECTION_LEN - SEQ_OFFSET - 4,
            );
        }
        seq.store(start.wrapping_add(1), Ordering::Release);
    }
}

/// Dock side: reads the section the helper publishes.
pub struct SnapshotReader {
    view: View,
    scratch: Vec<u8>,
}

impl SnapshotReader {
    /// `None` while no helper is running.
    pub fn open() -> Option<Self> {
        let name = wide(MAPPING_NAME);
        // SAFETY: null-terminated name; the handle is owned by the view.
        let mapping = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) };
        if mapping.is_null() {
            return None;
        }
        Some(Self {
            view: View::map(mapping, FILE_MAP_READ)?,
            scratch: vec![0; SECTION_LEN],
        })
    }

    /// Latest complete snapshot; `None` when the helper kept writing through
    /// every attempt or the layout is not one this build understands.
    pub fn read(&mut self) -> Option<Snapshot> {
        let seq = self.view.seq();
        for _ in 0..4 {
            let before = seq.load(Ordering::Acquire);
            if before & 1 == 1 {
                std::thread::yield_now();
                continue;
            }
            // SAFETY: the view is SECTION_LEN readable bytes; a concurrent
            // write is detected by the sequence check below.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    self.view.base(),
                    self.scratch.as_mut_ptr(),
                    SECTION_LEN,
                );
            }
            fence(Ordering::Acquire);
            if seq.load(Ordering::Relaxed) == before {
                return decode(&self.scratch);
            }
        }
        None
    }
}

#[cfg(test)]
#[path = "../tests/unit/net_monitor_tests.rs"]
mod tests;
