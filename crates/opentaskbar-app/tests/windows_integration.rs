//! Real-binary & Windows startup contract integration tests for `OpenTaskBar`.
//!
//! Runs as an isolated integration test executable against the compiled
//! `opentaskbar_app` library and `OpenTaskBar` binary (`CARGO_BIN_EXE_OpenTaskBar`).
// Integration tests exercise failure paths by design: `unwrap`/`expect`/`panic!`
// keep assertions terse, and `let _ = ...` is best-effort cleanup.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::let_underscore_must_use,
        clippy::let_underscore_untyped
    )
)]
// Two `syn` majors come from third-party build/proc-macro dependencies; the
// workspace dependency versions are outside this crate's control.
#![allow(clippy::multiple_crate_versions)]

use std::path::Path;

#[test]
fn startup_paths_live_in_the_shared_localappdata_folder() {
    use opentaskbar_core::paths;

    let root = paths::shared_app_data_dir();
    assert_eq!(root.file_name().unwrap(), "OpenTaskbar");
    assert_eq!(paths::settings_path(), root.join("settings.json"));
    assert_eq!(
        paths::rust_log_path(),
        root.join("log.txt"),
        "Rust log must use the shared log.txt path"
    );
    assert_eq!(paths::theme_root(), root.join("Themes"));
    assert_eq!(
        paths::theme_root().file_name().unwrap(),
        Path::new("Themes").file_name().unwrap(),
        "uppercase T is required for reference theme-pack parity"
    );
}

#[test]
fn palette_listener_is_not_discarded_in_apply_startup_context() {
    let src = include_str!("../src/lib.rs");
    let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
    let discarded = ["let _ = ", "design::windows_palette::install_listener()"].concat();
    assert!(
        !prod.contains(&discarded),
        "apply_startup_context must not discard the PaletteListener guard"
    );
    assert!(
        prod.contains("-> design::windows_palette::PaletteListener"),
        "apply_startup_context must return PaletteListener"
    );
}

#[test]
fn main_exits_cleanly_after_teardown() {
    let src = include_str!("../src/lib.rs");
    let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
    assert!(
        prod.contains("platform::start_menu_state::uninstall_hook()"),
        "main must uninstall the start menu hook on exit"
    );
    assert!(
        prod.contains("platform::taskbar_pin_monitor::stop_watch()"),
        "main must stop the taskbar pin monitor on exit"
    );
    assert!(
        prod.contains("std::process::exit("),
        "main must terminate cleanly with std::process::exit after teardown"
    );
}

#[cfg(windows)]
#[test]
fn open_taskbar_binary_extract_icons_worker_exits_cleanly_on_eof() {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let output = Command::new(env!("CARGO_BIN_EXE_OpenTaskBar"))
        .arg(opentaskbar_app::testing::ICON_CACHE_WORKER_ARG)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .expect("spawn OpenTaskBar --extract-icons");

    assert!(
        output.status.success(),
        "OpenTaskBar --extract-icons must exit cleanly on EOF: status={:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "EOF without requests must produce no stdout bytes, got {:?}",
        output.stdout
    );
}

#[cfg(windows)]
#[test]
fn open_taskbar_binary_extract_icons_worker_handles_empty_spec_request() {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut child = Command::new(env!("CARGO_BIN_EXE_OpenTaskBar"))
        .arg(opentaskbar_app::testing::ICON_CACHE_WORKER_ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .expect("spawn OpenTaskBar --extract-icons");

    {
        let mut stdin = child.stdin.take().expect("worker stdin pipe");
        stdin
            .write_all(b"\n")
            .expect("write empty request line to worker stdin");
    }

    let output = child
        .wait_with_output()
        .expect("wait for OpenTaskBar --extract-icons");
    assert!(
        output.status.success(),
        "OpenTaskBar --extract-icons must succeed after empty spec: status={:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        vec![0u8],
        "empty icon spec request must return a single 0-byte miss marker"
    );
}

#[cfg(windows)]
#[test]
fn open_taskbar_binary_jump_list_worker_handles_invalid_request_without_startup() {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let output = Command::new(env!("CARGO_BIN_EXE_OpenTaskBar"))
        .arg("--read-jumplist")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .expect("spawn OpenTaskBar --read-jumplist");

    assert!(
        output.status.success(),
        "invalid worker input must exit cleanly: status={:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"null");
}

#[cfg(windows)]
#[test]
fn jump_list_broker_worker_round_trips_without_shell_identity() {
    let exe = Path::new(env!("CARGO_BIN_EXE_OpenTaskBar"));
    let response = opentaskbar_app::testing::run_jump_list_worker_for_test(exe, 0, "")
        .expect("worker process starts, responds and is reaped");
    assert_eq!(response, b"null");
}
