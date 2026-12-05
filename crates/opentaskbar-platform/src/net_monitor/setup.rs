//! One-time elevated installation of the network monitor and the unelevated
//! controls the dock uses to start and stop it.
//!
//! Installing copies the running executable into Program Files, where only
//! administrators may change it, and registers a per-user on-demand task that
//! runs that copy with the highest privileges. The dock can then start the
//! helper without a UAC prompt, while no unelevated process can swap the file
//! the task runs. Installing and removing go through one UAC prompt each.

use std::path::{Path, PathBuf};
use std::time::Duration;

use opentaskbar_core::log;
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    EVENT_MODIFY_STATE, GetExitCodeProcess, INFINITE, OpenEventW, OpenMutexW,
    SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

use super::helper::HELPER_ARG;
use super::{Handle, INSTANCE_MUTEX_NAME, STOP_EVENT_NAME, wide};
use crate::com::ComApartment;
use crate::logon_task::{
    current_user_id, delete_task, escape_xml, register_task_xml, root_folder, run_task,
    task_exists, user_task_name,
};

/// Command-line flag of the elevated install/uninstall process.
pub const SETUP_ARG: &str = "--net-monitor-setup";

/// Stable task identifier (not display text), suffixed per user.
const TASK_BASE_NAME: &str = "OpenTaskbar-NetMonitor";
const INSTALL_DIR_NAME: &str = "OpenTaskbar NetMonitor";
const HELPER_FILE_NAME: &str = "OpenTaskbar-NetMonitor.exe";
/// How long installing waits for a running helper to release its file.
const HELPER_EXIT_WAIT: Duration = Duration::from_secs(5);

/// What the elevated setup process does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupAction {
    Install,
    Uninstall,
}

impl SetupAction {
    fn arg(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Uninstall => "uninstall",
        }
    }

    /// Parses the argument following [`SETUP_ARG`].
    pub fn from_arg(arg: &str) -> Option<Self> {
        match arg {
            "install" => Some(Self::Install),
            "uninstall" => Some(Self::Uninstall),
            _ => None,
        }
    }
}

fn install_dir() -> Option<PathBuf> {
    // The native Program Files folder, also from a 32-bit build on 64-bit Windows.
    ["ProgramW6432", "ProgramFiles"]
        .iter()
        .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
        .map(|root| PathBuf::from(root).join(INSTALL_DIR_NAME))
}

fn task_name() -> String {
    user_task_name(TASK_BASE_NAME)
}

/// On-demand task (no trigger) running `executable` elevated in the user's
/// interactive session, without a time limit and regardless of battery state.
fn task_xml(executable: &str, user_id: &str) -> String {
    let executable = escape_xml(executable);
    let user_id = escape_xml(user_id);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Principals>
    <Principal id="Author">
      <UserId>{user_id}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <Enabled>true</Enabled>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{executable}"</Command>
      <Arguments>{HELPER_ARG}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

/// Whether a network monitor helper runs in this session.
pub fn is_running() -> bool {
    let name = wide(INSTANCE_MUTEX_NAME);
    // SAFETY: null-terminated name; the handle is closed at once.
    let mutex = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if mutex.is_null() {
        return false;
    }
    drop(Handle(mutex));
    true
}

/// Asks a running helper to exit. Returns false when none was running.
pub fn stop() -> bool {
    let name = wide(STOP_EVENT_NAME);
    // SAFETY: null-terminated name; the handle is closed at once.
    let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
    if event.is_null() {
        return false;
    }
    let event = Handle(event);
    // SAFETY: live event handle opened with EVENT_MODIFY_STATE.
    unsafe { SetEvent(event.0) != 0 }
}

fn stop_and_wait() {
    if !stop() {
        return;
    }
    let deadline = std::time::Instant::now() + HELPER_EXIT_WAIT;
    while is_running() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn install(dir: &Path) -> Result<(), String> {
    let source = std::env::current_exe().map_err(|error| error.to_string())?;
    let target = dir.join(HELPER_FILE_NAME);
    stop_and_wait();
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    std::fs::copy(&source, &target).map_err(|error| error.to_string())?;
    let user_id = current_user_id().ok_or("the current user name is unavailable")?;
    let xml = task_xml(&target.to_string_lossy(), &user_id);
    let _com = ComApartment::mta().ok_or("COM initialization failed")?;
    root_folder()
        .and_then(|folder| register_task_xml(&folder, &task_name(), &xml))
        .map_err(|error| error.to_string())
}

fn uninstall(dir: &Path) -> Result<(), String> {
    stop_and_wait();
    let _com = ComApartment::mta().ok_or("COM initialization failed")?;
    delete_task(&task_name()).map_err(|error| error.to_string())?;
    match std::fs::remove_dir_all(dir) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// Body of the elevated `--net-monitor-setup <action>` process; returns its
/// exit code.
pub fn run_elevated(action: SetupAction) -> i32 {
    let Some(dir) = install_dir() else {
        log::warn("Network monitor setup: Program Files is unknown.");
        return 1;
    };
    let result = match action {
        SetupAction::Install => install(&dir),
        SetupAction::Uninstall => uninstall(&dir),
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            log::warn(format!("Network monitor {}: {error}", action.arg()));
            1
        }
    }
}

/// Whether the helper task and its executable are installed for this user.
pub fn is_installed() -> bool {
    let file_present = install_dir().is_some_and(|dir| dir.join(HELPER_FILE_NAME).is_file());
    file_present && ComApartment::mta().is_some_and(|_com| task_exists(&task_name()))
}

/// Starts the installed helper through its task, without a prompt. A helper
/// that already runs keeps running.
pub fn start() -> bool {
    let Some(_com) = ComApartment::mta() else {
        return false;
    };
    match run_task(&task_name()) {
        Ok(()) => true,
        Err(error) => {
            log::warn(format!("Network monitor did not start: {error}"));
            false
        }
    }
}

/// Runs `--net-monitor-setup <action>` elevated and waits for it. Blocks for
/// as long as the UAC prompt is open, so call it off the UI thread. Returns
/// false when the prompt is declined or the setup fails.
pub fn request(action: SetupAction) -> bool {
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    // ShellExecuteEx may hand the verb to shell extensions, which expect COM.
    let _com = ComApartment::sta();
    let file = wide(&executable.to_string_lossy());
    let verb = wide("runas");
    let parameters = wide(&format!("{SETUP_ARG} {}", action.arg()));
    // SAFETY: an all-zero SHELLEXECUTEINFOW is valid before the fields below are set.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = parameters.as_ptr();
    info.nShow = SW_HIDE;
    // SAFETY: the strings outlive the call; hProcess is closed below.
    if unsafe { ShellExecuteExW(&raw mut info) } == 0 || info.hProcess.is_null() {
        return false;
    }
    // SAFETY: hProcess is the setup process opened by ShellExecuteExW.
    unsafe {
        let finished = WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0;
        let mut code = 1u32;
        let read = GetExitCodeProcess(info.hProcess, &raw mut code) != 0;
        CloseHandle(info.hProcess);
        finished && read && code == 0
    }
}

#[cfg(test)]
#[path = "../../tests/unit/net_monitor_setup_tests.rs"]
mod tests;
