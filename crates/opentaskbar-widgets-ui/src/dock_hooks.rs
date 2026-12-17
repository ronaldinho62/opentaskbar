//! Fork: dock services the fork widget modules (OBS, Releases, Kick drops,
//! Twitch drops) reach from background threads that hold no `WidgetRuntime`.
//! The app installs them once at startup; before that they do nothing.

use std::sync::OnceLock;

pub struct DockHooks {
    /// Wakes the dock windows after fresh widget data lands.
    pub notify_data_ready: fn(),
    /// Clicks a Qt app's tray icon so the app shows its hidden main window.
    pub activate_tray_icon: fn(u32) -> bool,
}

static HOOKS: OnceLock<DockHooks> = OnceLock::new();

/// Installs the hooks; later calls keep the first set.
pub fn install(hooks: DockHooks) {
    let _ = HOOKS.set(hooks);
}

pub fn notify_data_ready() {
    if let Some(hooks) = HOOKS.get() {
        (hooks.notify_data_ready)();
    }
}

pub fn activate_tray_icon(pid: u32) -> bool {
    HOOKS
        .get()
        .is_some_and(|hooks| (hooks.activate_tray_icon)(pid))
}

pub fn open_folder_in_explorer(path: &str) {
    opentaskbar_platform::pins::launch_with_args("explorer.exe".to_owned(), format!("\"{path}\""));
}
