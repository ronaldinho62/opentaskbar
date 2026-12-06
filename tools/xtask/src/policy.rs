//! Repository policy gate: asset parity and a few source-level invariants that
//! are cheaper to enforce here than in Rust lints.

use std::fs;
use std::path::{Path, PathBuf};

use crate::repo_root;

fn is_unit_test_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "tests.rs" || name.ends_with("_tests.rs"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") && !is_unit_test_file(&path) {
            out.push(path);
        }
    }
}

fn has_plain_println(line: &str) -> bool {
    let mut offset = 0;
    while let Some(index) = line[offset..].find("println!(") {
        let position = offset + index;
        // `eprintln!` ends with the same substring but is an intentional diagnostic.
        if position == 0 || line.as_bytes()[position - 1] != b'e' {
            return true;
        }
        offset = position + 1;
    }
    false
}

fn read(root: &Path, relative: &str) -> Result<String, Vec<String>> {
    fs::read_to_string(root.join(relative))
        .map_err(|error| vec![format!("Cannot read {relative}: {error}")])
}

/// Every ISO code in the catalogue must have a bundled flag file and an embedded asset entry.
fn check_flags(root: &Path, errors: &mut Vec<String>) -> Result<(), Vec<String>> {
    let catalogue = read(root, "crates/opentaskbar-platform/src/country_city.rs")?;
    let assets = read(root, "crates/opentaskbar-app/src/design/fonts.rs")?;
    let mut count = 0usize;
    for line in catalogue.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("(\"") else {
            continue;
        };
        let Some(code) = rest.split('"').next() else {
            continue;
        };
        if code.len() != 2 || !code.bytes().all(|byte| byte.is_ascii_uppercase()) {
            continue;
        }
        count += 1;
        let file = root
            .join("resources/assets/flags")
            .join(format!("{code}.png"));
        if !file.is_file() {
            errors.push(format!("Missing bundled flag: {}", file.display()));
        }
        if !assets.contains(&format!("\"flags/{code}.png\"")) {
            errors.push(format!("Missing embedded asset key: flags/{code}.png"));
        }
    }
    if count < 240 {
        errors.push(format!(
            "Expected the full ISO catalogue, found {count} codes"
        ));
    }
    Ok(())
}

/// Production code logs through `opentaskbar_core::log`; `println!` is only valid
/// for cargo directives in build scripts. Paths come from the shared `paths` contract.
fn check_source_rules(root: &Path, errors: &mut Vec<String>) {
    let mut files = Vec::new();
    for crate_name in [
        "opentaskbar-core",
        "opentaskbar-shell",
        "opentaskbar-platform",
        "opentaskbar-widgets",
        "opentaskbar-app",
    ] {
        rust_files(
            &root.join("crates").join(crate_name).join("src"),
            &mut files,
        );
    }
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let display = file.display();
        if file.file_name().is_some_and(|name| name == "build.rs") {
            continue;
        }
        let normalized = file.to_string_lossy().replace('\\', "/");
        let is_gpui_ui = normalized.contains("/crates/opentaskbar-app/src/ui/");
        let is_focus_module =
            normalized.ends_with("/crates/opentaskbar-app/src/ui/components/focus.rs");
        let is_ui_components = normalized.contains("/crates/opentaskbar-app/src/ui/components/");
        for (index, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            if has_plain_println(trimmed) && !trimmed.contains("cargo:") {
                errors.push(format!(
                    "{display}:{}: use opentaskbar_core::log, not println!",
                    index + 1
                ));
            }
            if trimmed.contains("std::env::current_dir(") || trimmed.contains("env::current_dir(") {
                errors.push(format!(
                    "{display}:{}: use the shared paths contract, not current_dir()",
                    index + 1
                ));
            }
            if is_gpui_ui
                && !is_focus_module
                && (trimmed.contains(".focus(|")
                    || trimmed.contains(".focus({")
                    || trimmed.contains(".focus(move"))
            {
                errors.push(format!(
                    "{display}:{}: use apply_focus_ring() from ui/components/focus.rs instead of raw .focus() styling",
                    index + 1
                ));
            }
            if is_ui_components && !is_focus_module && trimmed.contains("window.blur(") {
                errors.push(format!(
                    "{display}:{}: use FocusPolicy::FocusVisible instead of ad-hoc window.blur() focus suppression",
                    index + 1
                ));
            }
        }
    }
}

/// Shell-interception primitives that Microsoft Store builds must not contain.
const STORE_FORBIDDEN_TRAY_APIS: [&str; 6] = [
    "ChangeWindowMessageFilterEx",
    "RegisterClassExW",
    "CreateWindowExW",
    "WM_COPYDATA",
    "HWND_BROADCAST",
    "ReadProcessMemory",
];

/// The `Shell_TrayWnd` observer stays in `live_tray/spy.rs`, which only
/// community builds compile; the modules Store builds keep must stay free of it.
fn check_store_tray_isolation(root: &Path, errors: &mut Vec<String>) -> Result<(), Vec<String>> {
    const LIVE_TRAY: &str = "crates/opentaskbar-platform/src/live_tray.rs";
    const EXPLORER_TRAY: &str = "crates/opentaskbar-platform/src/explorer_tray.rs";
    let live_tray = read(root, LIVE_TRAY)?;
    if !live_tray
        .replace("\r\n", "\n")
        .contains("#[cfg(not(feature = \"store\"))]\nmod spy;")
    {
        errors.push(format!(
            "{LIVE_TRAY}: `mod spy;` must be gated by #[cfg(not(feature = \"store\"))]"
        ));
    }
    for (relative, text) in [
        (LIVE_TRAY, live_tray),
        (EXPLORER_TRAY, read(root, EXPLORER_TRAY)?),
    ] {
        for (index, line) in text.lines().enumerate() {
            if line.trim().starts_with("//") {
                continue;
            }
            if let Some(api) = STORE_FORBIDDEN_TRAY_APIS
                .iter()
                .find(|api| line.contains(*api))
            {
                errors.push(format!(
                    "{relative}:{}: `{api}` belongs in the community-only live_tray/spy.rs",
                    index + 1
                ));
            }
        }
    }
    Ok(())
}

pub fn run() -> Result<String, Vec<String>> {
    let root = repo_root();
    let mut errors = Vec::new();
    check_flags(&root, &mut errors)?;
    check_source_rules(&root, &mut errors);
    check_store_tray_isolation(&root, &mut errors)?;
    if errors.is_empty() {
        Ok(
            "Policy gate OK: flag assets, logging, path contract and Store tray isolation"
                .to_owned(),
        )
    } else {
        Err(errors)
    }
}
