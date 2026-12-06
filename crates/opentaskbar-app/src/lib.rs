//! OpenTaskBar (Rust Hybrid: DirectComposition Dock + GPUI Settings) library.
//!
//! Modes:
//! - `--extract-icons`: short-lived icon extractor worker (zero log/mutex/UI).
//! - `--settings`: on-demand GPUI Settings window (frees 100% RAM/VRAM on close).
//! - `--restore`: restores Explorer's taskbar from the recovery journal and exits.
//! - `--net-monitor`: elevated per-process network traffic helper (see
//!   `opentaskbar_platform::net_monitor`); `--net-monitor-setup install|uninstall`
//!   installs or removes it.
//! - `--uninstall-cleanup`: closes a running dock, restores the taskbar and removes
//!   the per-user startup entries (invoked by the MSI on uninstall).
//! - default: acquires single-instance lock, loads settings, and runs the native dock.
//!
//! All data locations go through the `opentaskbar_core::paths` contract; the
//! settings/cfg workstream's shared `%LOCALAPPDATA%\OpenTaskbar` layout is now
//! compiled into this crate.
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::duplicated_attributes)]
// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::undocumented_unsafe_blocks)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::bool_to_int_with_if)]
// Best-effort flyout reposition and theme-pack installation: a failed attempt
// must never abort startup.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Two `syn` majors come from third-party build/proc-macro dependencies; the
// workspace dependency versions are outside this crate's control.
#![allow(clippy::multiple_crate_versions)]
// App library hosts pure policy/parser helpers exercised by unit tests and `verification_suite`.
#![allow(dead_code)]
// Tests exercise failure paths by design: `unwrap`/`expect`/`panic!` keep assertions
// terse, and `let _ = ...` is best-effort cleanup of temp files/directories.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

// Bundled resource paths, anchored to the crate manifest instead of a chain of
// `../..`. The TypeScript-style `@/` equivalent for this repository; paths are
// relative to `resources/` at the repository root:
//   crate::resource!("themes/nord") -> &'static str            (runtime paths)
//   include_bytes!(concat!(crate::resource!("fonts/Inter-Bold.ttf")))
// `include_bytes!` cannot expand a wrapping `macro_rules!` directly, but it
// does accept a `concat!` whose argument is this macro.
#[cfg(windows)]
macro_rules! resource {
    ($path:literal) => {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/", $path)
    };
}
#[cfg(windows)]
pub(crate) use resource;

#[cfg(windows)]
mod design;
#[cfg(windows)]
mod dock;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod taskbar_consent;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod uninstall_cleanup;
#[cfg(windows)]
mod widgets;
#[cfg(windows)]
mod window_picker;

/// Narrow integration-test surface used by `crates/opentaskbar-app/tests/`.
///
/// Keeps `opentaskbar_app`'s public API minimal (`run()` plus this hidden
/// facade) without making internal application modules broadly `pub`.
#[cfg(windows)]
#[doc(hidden)]
pub mod testing {
    pub use crate::design::active_palette;
    pub use crate::design::spatial_glass::SpatialGlassConfig;
    pub use crate::design::theme::{
        self, ThemeManager, apply_pack_tokens_to_palette, apply_token_overrides,
        has_active_theme_customization, sync_from_settings, theme_surface_tint,
    };
    pub use crate::design::tokens::TokenMap;
    pub use crate::design::widget_pack::WidgetPackManifest;
    pub use crate::dock::dynamic_island::{
        group_content_width, island_detail_layout, island_header_layout, island_side_cluster_dips,
        island_width_for_content, pack_strip_pages, strip_max_width_dips,
    };
    pub use crate::dock::{
        compute_target_fps, effective_dock_background, target_fps_for_hz, widget_shrink_factors,
    };
    pub use crate::platform::hud_monitor::HudMonitor;
    pub use crate::platform::icon_cache::WORKER_ARG as ICON_CACHE_WORKER_ARG;
    pub use crate::platform::notification_listener::{
        MAX_BODY_CHARS, MAX_NOTIFICATIONS, NotificationMirror,
    };
    pub use crate::platform::theme_packs::{
        self, ThemePack, ThemePackManifest, preview_swatches, save_custom_theme, widgets_override,
    };
    pub use crate::ui::components::UiTheme;
    pub use crate::widgets::lyrics::{LyricsCache, MAX_CACHED_TRACKS, SyncedLyrics};
    pub use crate::widgets::registry::BUILTINS as WIDGET_BUILTINS;
    pub use crate::widgets::{WidgetRuntime, catalog_widgets, resolved_ai_usage_ring};

    pub fn developer_setting_target_ids() -> Vec<&'static str> {
        crate::widgets::telemetry::DeveloperWidget::ALL
            .into_iter()
            .filter_map(crate::widgets::telemetry::DeveloperWidget::secret_key)
            .chain(crate::ui::settings::DEVELOPER_ACCOUNT_FIELDS)
            .collect()
    }

    pub struct SearchCatalogItem {
        pub row_id: String,
        pub title: String,
        pub section: String,
        pub keywords: &'static str,
    }

    pub struct SettingsSearchCatalog(Vec<crate::ui::settings_search::SettingsSearchEntry>);

    impl SettingsSearchCatalog {
        pub fn load() -> Self {
            Self(crate::ui::settings_search::catalog())
        }

        pub fn items(&self) -> Vec<SearchCatalogItem> {
            self.0
                .iter()
                .map(|entry| SearchCatalogItem {
                    row_id: entry.row_id.clone(),
                    title: entry.title.clone(),
                    section: entry.section.clone(),
                    keywords: entry.keywords,
                })
                .collect()
        }

        pub fn search_len(&self, query: &str) -> usize {
            crate::ui::settings_search::search(&self.0, query).len()
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn compute_popover_placement(
        trigger_top: f32,
        trigger_right: f32,
        trigger_h: f32,
        menu_w: f32,
        menu_h: f32,
        vp_w: f32,
        vp_h: f32,
        gap: f32,
        margin: f32,
        top_clearance: f32,
    ) -> (f32, f32, bool) {
        crate::ui::components::compute_popover_placement(
            trigger_top,
            trigger_right,
            trigger_h,
            menu_w,
            menu_h,
            vp_w,
            vp_h,
            gap,
            margin,
            top_clearance,
        )
    }

    pub const fn themes_resource_dir() -> &'static str {
        crate::resource!("themes")
    }

    pub fn refresh_widget_poll_snapshot(runtime: &mut WidgetRuntime) {
        runtime.poll_snapshot.refresh();
    }

    pub fn widget_lazy_subsystems_allocated(runtime: &WidgetRuntime) -> usize {
        runtime.lazy_subsystems_allocated()
    }
}

#[cfg(windows)]
fn enable_dpi_awareness() {
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Cheap, non-blocking shell-change callback for the WinEvent watcher.
#[cfg(windows)]
fn on_shell_change() {
    opentaskbar_core::log::event("ShellChanged", &[]);
}

/// Wires the native Search and Control Center flyouts to the same per-monitor
/// dock anchors as Start. The dock posts `WM_APP_SHELL_FLYOUT` from every open
/// path; this handler resolves the anchor on the UI thread and hands the actual
/// move to `reposition_flyout`, which runs it on a background worker.
///
/// Start is deliberately excluded: its verified-open hook stays in
/// `platform::start_menu_state::on_opened`, and each `FlyoutKind` owns its own
/// generation, so scheduling Search/CC never bumps (or is bumped by) Start.
/// `hwnd == 0` means the flyout HWND is not known yet; the worker discovers it.
#[cfg(windows)]
pub(crate) fn on_shell_flyout_opened(
    kind: opentaskbar_shell::flyout_reposition::FlyoutKind,
    hwnd: usize,
) {
    use opentaskbar_shell::flyout_reposition::{Anchor, FlyoutKind, reposition_flyout};

    if kind == FlyoutKind::Start {
        return;
    }
    let (left, top, right, bottom) = dock::shell_button_anchor_for(hwnd, kind);
    let anchor = Anchor {
        left,
        top,
        right,
        bottom,
    };
    let _ = reposition_flyout(kind, anchor, hwnd);
}

/// Single switch for native Start-flyout repositioning. PascalCase is the
/// legacy settings key; the snake_case key is canonical. When neither key is
/// set, portable builds default to on while packaged (MSIX / Store) builds
/// default to off, so a Store install never moves the Windows shell flyout
/// hosts without an explicit opt-in.
#[cfg(windows)]
pub(crate) fn native_flyout_reposition_enabled(
    settings: &opentaskbar_core::settings::DockSettings,
) -> bool {
    native_flyout_reposition_enabled_for(
        settings,
        opentaskbar_platform::app_identity::is_packaged(),
    )
}

/// Pure form of [`native_flyout_reposition_enabled`] for an explicit package state.
#[cfg(windows)]
pub(crate) fn native_flyout_reposition_enabled_for(
    settings: &opentaskbar_core::settings::DockSettings,
    packaged: bool,
) -> bool {
    settings
        .extra
        .get("native_flyout_reposition")
        .or_else(|| settings.extra.get("NativeFlyoutReposition"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(!packaged)
}

/// Applies the same value to both shell writers so a disabled setting cannot
/// leave the window-writer active while the reposition thread is stopped.
#[cfg(windows)]
pub(crate) fn apply_native_flyout_reposition(settings: &opentaskbar_core::settings::DockSettings) {
    let enabled = native_flyout_reposition_enabled(settings);
    opentaskbar_shell::flyout_writer::set_enabled(Some(enabled));
    opentaskbar_shell::flyout_reposition::set_enabled(Some(enabled));
}

/// Shared startup wiring for the Settings process and the dock process.
#[cfg(windows)]
#[must_use]
fn apply_startup_context(
    settings: &opentaskbar_core::settings::DockSettings,
) -> design::windows_palette::PaletteListener {
    let _ = platform::theme_packs::install_bundled();
    crate::design::theme::sync_from_settings(settings);
    design::windows_palette::install_listener()
}

/// Runs the elevated network monitor helper or its setup when `args` ask for
/// either; returns the process exit code, or `None` for every other mode.
#[cfg(windows)]
fn run_net_monitor_mode(args: &[String]) -> Option<i32> {
    use opentaskbar_platform::net_monitor::{helper, setup};
    let mode = args
        .iter()
        .position(|a| a == helper::HELPER_ARG || a == setup::SETUP_ARG)?;
    opentaskbar_core::log::init(opentaskbar_core::paths::rust_log_path());
    if args[mode] == helper::HELPER_ARG {
        return Some(helper::run());
    }
    let action = args
        .get(mode + 1)
        .and_then(|arg| setup::SetupAction::from_arg(arg));
    Some(action.map_or(2, setup::run_elevated))
}

/// Entry point invoked by the thin `OpenTaskBar` binary wrapper.
pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    #[cfg(windows)]
    {
        platform::render_mode::apply_cli_args(&args);
        if let Some(arg) = args
            .iter()
            .find(|a| a.starts_with("--update") || a.starts_with("action=update"))
            && platform::toast::handle_activation_argument(arg)
        {
            return;
        }
        if args.iter().any(|a| a == platform::icon_cache::WORKER_ARG) {
            platform::icon_cache::run_worker();
            return;
        }
        if args.iter().any(|a| a == "--restore") {
            opentaskbar_shell::taskbar::restore_from_journal();
            return;
        }
        if let Some(code) = run_net_monitor_mode(&args) {
            std::process::exit(code);
        }
        if args
            .iter()
            .any(|a| a == uninstall_cleanup::UNINSTALL_CLEANUP_ARG)
        {
            uninstall_cleanup::run();
            return;
        }
        enable_dpi_awareness();
        if args
            .iter()
            .any(|a| a == ui::settings::SETTINGS_ARG || a == "--settings-widget")
        {
            opentaskbar_core::log::init(opentaskbar_core::paths::rust_log_path());
            std::panic::set_hook(Box::new(|info| {
                opentaskbar_core::log::error(format!("SETTINGS PANIC: {info}"));
            }));
            let settings =
                opentaskbar_core::settings::load_from(&opentaskbar_core::paths::settings_path());
            opentaskbar_core::i18n::init(Some(&settings.language));
            design::fonts::apply_settings(&settings);
            let _palette_listener = apply_startup_context(&settings);
            ui::settings::run_settings_window();
            return;
        }
    }

    opentaskbar_core::log::init(opentaskbar_core::paths::rust_log_path());

    // Never restore Explorer from the hook: it can run on worker threads (no COM apartment) while the
    // dock is still alive, which unregisters a live AppBar and clears the recovery journal. The main
    // thread handles restoration after `dock::run` unwinds; other threads are left to the watchdog.
    std::panic::set_hook(Box::new(|info| {
        opentaskbar_core::log::error(format!("PANIC: {info}"));
    }));

    #[cfg(windows)]
    {
        let Some(_lock) = opentaskbar_core::single_instance::SingleInstance::acquire(
            opentaskbar_core::single_instance::MUTEX_NAME,
        ) else {
            opentaskbar_core::log::info("Another OpenTaskBar instance is already running.");
            return;
        };

        // A logon-task launch can precede Explorer's taskbar; it must not take
        // over shell state until Explorer answers, and it yields to the Run
        // key when startup is disabled or Explorer never becomes ready. Checked
        // after the single-instance mutex so a redundant logon launch exits
        // immediately instead of probing for up to two minutes.
        if args.iter().any(|a| a == platform::logon_task::LOGON_ARG)
            && !platform::logon_task::should_continue_logon_launch()
        {
            return;
        }

        if opentaskbar_shell::journal::has_pending() {
            opentaskbar_shell::taskbar::restore_from_journal();
        }

        let loaded = opentaskbar_core::settings::load_with_recovery(
            &opentaskbar_core::paths::settings_path(),
        );
        let mut settings = loaded.settings;
        opentaskbar_core::i18n::init(Some(&settings.language));
        design::fonts::apply_settings(&settings);
        let _palette_listener = apply_startup_context(&settings);
        // Ask before the Windows taskbar is ever hidden (fresh installs only),
        // and before the watchdog is armed so a slow answer cannot look like a
        // hung dock.
        taskbar_consent::resolve_at_startup(&mut settings);
        platform::startup_registration::sync_on_startup(false, false);
        opentaskbar_shell::watchdog::arm();
        apply_native_flyout_reposition(&settings);
        // UNCLOAKED Start flyout: pin it above the dock Start button. If the
        // reposition thread cannot anchor it, `evaluate_auto_hide` hides the dock.
        platform::start_menu_state::on_opened(|hwnd, dock_hwnd| {
            // Invalidate the previous anchor first, even when no dock anchor is
            // available yet, so cached anchored state never hides a fresh menu.
            opentaskbar_shell::flyout_reposition::mark_opened();
            // Multi-monitor: prefer the dock that was actually clicked. Its
            // press-time button rect (published by `toggle_start_menu`) wins
            // over a monitor guess from the Start window.
            let (left, top, right, bottom) = dock::start_button_anchor_for_dock(hwnd, dock_hwnd);
            if right <= left || bottom <= top {
                return false;
            }
            let anchor = opentaskbar_shell::flyout_reposition::Anchor {
                left,
                top,
                right,
                bottom,
            };
            opentaskbar_shell::flyout_reposition::reposition_start(anchor, hwnd)
        });
        // Wake hidden docks the instant Start opens/closes (WS-D): registered
        // before installing the WinEvent hooks so no initial transition is lost,
        // and covers elevated fullscreen apps whose UIPI block stops the LL hook.
        platform::start_menu_state::on_state_changed(dock::notify_start_menu_state_changed);
        platform::start_menu_state::install_hook();
        platform::taskbar_pin_monitor::start_watch();
        // Only start the WinRT radio poll loop when the Quick Settings widget can
        // read it; `radio::set_monitor_enabled` toggles it on settings reload.
        if settings.is_widget_enabled("quicksettings") {
            platform::radio::install_state_monitor();
        }
        opentaskbar_shell::session::install_shell_hooks(on_shell_change);
        // Non-blocking background update watcher: checks on startup and periodically,
        // applying silently via the native updater when AutoUpdate is enabled or
        // showing an Action Center toast otherwise.
        platform::update::start_background_watcher();
        opentaskbar_core::log::info("Starting OpenTaskBar hybrid dock.");
        let panicked = std::panic::catch_unwind(|| dock::run(settings)).is_err();
        // `end_replacement` restores the native taskbar first and only then
        // publishes the verified clean-exit signal to the watchdog.
        opentaskbar_shell::taskbar::end_replacement();
        if panicked {
            opentaskbar_core::log::error(
                "Dock panicked on the UI thread; restoring taskbar from journal.",
            );
            opentaskbar_shell::taskbar::restore_from_journal();
        }
        platform::start_menu_state::uninstall_hook();
        platform::taskbar_pin_monitor::stop_watch();
        drop(_palette_listener);
        drop(_lock);
        std::process::exit(if panicked { 1 } else { 0 });
    }
}

#[cfg(all(test, windows))]
mod native_flyout_default_tests {
    use super::native_flyout_reposition_enabled_for;
    use opentaskbar_core::settings::DockSettings;

    #[test]
    fn packaged_builds_default_native_flyout_reposition_off() {
        let settings = DockSettings::default();
        assert!(!native_flyout_reposition_enabled_for(&settings, true));
        assert!(native_flyout_reposition_enabled_for(&settings, false));
    }

    #[test]
    fn explicit_native_flyout_reposition_choice_wins_over_the_default() {
        for key in ["native_flyout_reposition", "NativeFlyoutReposition"] {
            let mut settings = DockSettings::default();
            settings.extra.insert(key.to_owned(), true.into());
            assert!(native_flyout_reposition_enabled_for(&settings, true));
            settings.extra.insert(key.to_owned(), false.into());
            assert!(!native_flyout_reposition_enabled_for(&settings, false));
        }
    }
}
