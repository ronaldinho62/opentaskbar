//! Diagnostic trail for shell launches (`ShellExecute*` and URI activation).
//!
//! Each launch logs what was opened, the calling stack (module-relative
//! addresses, resolvable offline with the build's PDB), how long the user has
//! been idle, the cursor position, the foreground window and the last UI event
//! that can start a launch. An unexpected launch, such as Settings opening on
//! an idle PC, can then be traced to its caller from the log alone.

use std::sync::Mutex;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HMODULE, HWND, POINT};
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId,
};

const MAX_FRAMES: usize = 32;

struct Trigger {
    at: Instant,
    description: String,
}

static LAST_TRIGGER: Mutex<Option<Trigger>> = Mutex::new(None);

/// Remembers the latest UI event that can start a launch (a click, hotkey or
/// flyout action) so the next launch record names what preceded it.
pub fn note_trigger(description: impl Into<String>) {
    if let Ok(mut slot) = LAST_TRIGGER.lock() {
        *slot = Some(Trigger {
            at: Instant::now(),
            description: description.into(),
        });
    }
}

/// Caller and input context of a launch, captured on the requesting thread
/// before the work moves to a launch worker whose own stack says nothing.
pub struct LaunchOrigin {
    context: String,
}

impl LaunchOrigin {
    #[must_use]
    pub fn capture() -> Self {
        let trigger = LAST_TRIGGER
            .lock()
            .ok()
            .and_then(|slot| {
                slot.as_ref().map(|trigger| {
                    trigger_text(&trigger.description, trigger.at.elapsed().as_millis())
                })
            })
            .unwrap_or_else(|| "none".to_owned());
        let thread = std::thread::current();
        let (x, y) = cursor_position();
        Self {
            context: format!(
                "thread={:?} idle_ms={} cursor={x},{y} foreground={} trigger={trigger} stack=[{}]",
                thread.name().unwrap_or("?"),
                idle_ms().map_or_else(|| "?".to_owned(), |ms| ms.to_string()),
                foreground_window(),
                stack_frames().join(" "),
            ),
        }
    }

    /// Logs the launch of `target` through `api` with the captured context.
    pub fn record(&self, api: &str, target: &str) {
        crate::log::info(format!(
            "LAUNCH api={api} target={target:?} {}",
            self.context
        ));
    }
}

/// Captures the current context and logs one launch of `target` through `api`.
pub fn record(api: &str, target: &str) {
    LaunchOrigin::capture().record(api, target);
}

fn trigger_text(description: &str, age_ms: u128) -> String {
    format!("{description:?} {age_ms}ms ago")
}

/// `module+0xoffset` when the address lies in a loaded module, else the raw address.
fn format_frame(module: Option<(&str, usize)>, address: usize) -> String {
    match module {
        Some((name, base)) => format!("{name}+0x{:x}", address.wrapping_sub(base)),
        None => format!("0x{address:x}"),
    }
}

/// Milliseconds since the last keyboard or mouse input in this session.
fn idle_ms() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info` is a properly sized LASTINPUTINFO owned by this frame.
    let ok = unsafe { GetLastInputInfo(&raw mut info) } != 0;
    // SAFETY: GetTickCount has no preconditions.
    ok.then(|| unsafe { GetTickCount() }.wrapping_sub(info.dwTime))
}

fn cursor_position() -> (i32, i32) {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: `point` is a valid out-parameter; on failure it stays at the origin.
    unsafe { GetCursorPos(&raw mut point) };
    (point.x, point.y)
}

fn foreground_window() -> String {
    // SAFETY: read-only query of the foreground window.
    let hwnd: HWND = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return "none".to_owned();
    }
    let mut pid = 0u32;
    let mut class = [0u16; 128];
    // SAFETY: `hwnd` came from the system; both out-buffers are owned and sized.
    let len = unsafe {
        GetWindowThreadProcessId(hwnd, &raw mut pid);
        GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32)
    };
    let class = String::from_utf16_lossy(&class[..usize::try_from(len).unwrap_or(0)]);
    format!("pid:{pid}/class:{class:?}")
}

fn stack_frames() -> Vec<String> {
    let mut frames = [std::ptr::null_mut(); MAX_FRAMES];
    // SAFETY: the buffer holds MAX_FRAMES pointers; skipping 1 drops this function.
    let count = unsafe {
        RtlCaptureStackBackTrace(
            1,
            MAX_FRAMES as u32,
            frames.as_mut_ptr(),
            std::ptr::null_mut(),
        )
    };
    frames[..usize::from(count)]
        .iter()
        .map(|&frame| {
            let address = frame as usize;
            let module = module_of(address);
            format_frame(
                module.as_ref().map(|(name, base)| (name.as_str(), *base)),
                address,
            )
        })
        .collect()
}

fn module_of(address: usize) -> Option<(String, usize)> {
    let mut module: HMODULE = std::ptr::null_mut();
    // SAFETY: FROM_ADDRESS treats the pointer as an address inside a module;
    // UNCHANGED_REFCOUNT takes no reference, so nothing needs releasing.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            address as *const u16,
            &raw mut module,
        )
    } != 0;
    if !found {
        return None;
    }
    let mut path = [0u16; 260];
    // SAFETY: `module` is a loaded module handle and `path` is an owned buffer.
    let len = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
    let path = String::from_utf16_lossy(&path[..len.min(path.len())]);
    let name = path.rsplit('\\').next().unwrap_or(&path).to_owned();
    Some((name, module as usize))
}

#[cfg(test)]
#[path = "../tests/unit/launch_trace_tests.rs"]
mod tests;
