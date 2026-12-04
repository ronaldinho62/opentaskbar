//! Per-user Task Scheduler logon task for portable builds.
//!
//! Explorer starts `HKCU\...\Run` entries only after its own startup delay and
//! then one at a time, so the dock can appear tens of seconds after sign-in.
//! A logon-triggered task starts the process at sign-in instead. The Run key
//! stays the authoritative, Task Manager-visible registration and the fallback:
//! the task is created and removed with it, the task-launched process honours
//! the Run key's enabled state, and whichever launch comes second exits through
//! the single-instance mutex.

use std::thread;
use std::time::Duration;

use opentaskbar_core::log;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::TaskScheduler::{
    ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::BSTR;

use super::com::ComApartment;
use super::startup_registration;

/// Command-line flag the logon task passes so the process knows it may be
/// running before Explorer's taskbar exists.
pub const LOGON_ARG: &str = "--logon";

/// Stable task identifier in the Task Scheduler root folder (not display text).
const TASK_NAME: &str = "OpenTaskbar";
const ROOT_FOLDER: &str = "\\";
const ERROR_FILE_NOT_FOUND: i32 = 0x8007_0002_u32 as i32;

/// How often and how long a logon launch polls for Explorer's taskbar. If it
/// never becomes ready the process exits and the Run key starts it later.
const EXPLORER_POLL_INTERVAL: Duration = Duration::from_millis(100);
const EXPLORER_WAIT_ATTEMPTS: u32 = 1_200; // 120 s

fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Task definition: logon trigger for `user_id` only (no delay), the user's own
/// non-elevated interactive token, no execution time limit, normal priority
/// (the Task Scheduler default of 7 is below normal), and battery-independent.
fn task_xml(executable: &str, working_directory: &str, user_id: &str) -> String {
    let executable = escape_xml(executable);
    let working_directory = escape_xml(working_directory);
    let user_id = escape_xml(user_id);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user_id}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user_id}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>false</StartWhenAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <Enabled>true</Enabled>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{executable}"</Command>
      <Arguments>{LOGON_ARG}</Arguments>
      <WorkingDirectory>{working_directory}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn current_user_id() -> Option<String> {
    let user = std::env::var("USERNAME").ok().filter(|v| !v.is_empty())?;
    Some(match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => format!("{domain}\\{user}"),
        _ => user,
    })
}

fn root_folder() -> windows::core::Result<ITaskFolder> {
    // SAFETY: called with a COM apartment held by the caller; the service and
    // folder interfaces are reference-counted and released on drop.
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let local = VARIANT::default();
        service.Connect(&local, &local, &local, &local)?;
        service.GetFolder(&BSTR::from(ROOT_FOLDER))
    }
}

/// Creates or updates the logon task for `executable`. Failures are logged:
/// the Run key remains a working (slower) startup path.
pub fn register(executable: &str) {
    let Some(user_id) = current_user_id() else {
        log::warn("Logon task not registered: the current user name is unavailable.");
        return;
    };
    let working_directory = std::path::Path::new(executable)
        .parent()
        .map(|dir| dir.to_string_lossy().into_owned())
        .unwrap_or_default();
    let xml = task_xml(executable, &working_directory, &user_id);
    let Some(_com) = ComApartment::mta() else {
        log::warn("Logon task not registered: COM initialization failed.");
        return;
    };
    let empty = VARIANT::default();
    // SAFETY: COM apartment held above; all arguments are owned for the call.
    let result = root_folder().and_then(|folder| unsafe {
        folder.RegisterTask(
            &BSTR::from(TASK_NAME),
            &BSTR::from(xml),
            TASK_CREATE_OR_UPDATE.0,
            &empty,
            &empty,
            TASK_LOGON_INTERACTIVE_TOKEN,
            &empty,
        )
    });
    if let Err(error) = result {
        log::warn(format!("Logon task registration failed: {error}"));
    }
}

/// Removes the logon task; a task that does not exist is not an error.
pub fn delete() {
    let Some(_com) = ComApartment::mta() else {
        log::warn("Logon task not removed: COM initialization failed.");
        return;
    };
    // SAFETY: COM apartment held above; the name is owned for the call.
    let result =
        root_folder().and_then(|folder| unsafe { folder.DeleteTask(&BSTR::from(TASK_NAME), 0) });
    match result {
        Err(error) if error.code().0 != ERROR_FILE_NOT_FOUND => {
            log::warn(format!("Logon task removal failed: {error}"));
        }
        _ => {}
    }
}

/// Polls `is_ready` up to `attempts` times, calling `pause` between attempts.
fn wait_until(mut is_ready: impl FnMut() -> bool, attempts: u32, mut pause: impl FnMut()) -> bool {
    for attempt in 0..attempts {
        if attempt > 0 {
            pause();
        }
        if is_ready() {
            return true;
        }
    }
    false
}

/// Gate for a process started by the logon task. Returns false when it must
/// exit: startup was disabled (Settings or Task Manager), or Explorer's
/// taskbar never became ready, in which case the Run key launch takes over.
/// AppBar takeover and taskbar hiding need a responsive Explorer taskbar, so a
/// launch at sign-in waits for it before touching shell state.
pub fn should_continue_logon_launch() -> bool {
    if !startup_registration::read().0 {
        log::info("Logon task launch skipped: startup is disabled.");
        return false;
    }
    let ready = wait_until(
        opentaskbar_shell::appbar::is_explorer_taskbar_ready,
        EXPLORER_WAIT_ATTEMPTS,
        || thread::sleep(EXPLORER_POLL_INTERVAL),
    );
    if !ready {
        log::warn("Logon task launch skipped: Explorer's taskbar did not become ready.");
    }
    ready
}

#[cfg(test)]
mod tests;
