//! MSI installer gate: WiX ICE validation, dialog/payload contract and an
//! optional silent install into a custom folder (formerly
//! `scripts/check-rust-msi.ps1`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::repo_path;

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        if let Err(error) = fs::create_dir_all(&path) {
            eprintln!("warning: could not create {}: {error}", path.display());
        }
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn find_wix(root: &Path, explicit: Option<String>, version: &str) -> Result<PathBuf, String> {
    if let Some(value) = explicit {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(path);
        }
        return Err(format!("WiX tool is missing: {}", path.display()));
    }
    let local = root.join(format!("artifacts/tools/wix-{version}/wix.exe"));
    if local.is_file() {
        return Ok(local);
    }
    if Command::new("wix.exe")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        return Ok(PathBuf::from("wix.exe"));
    }
    let global = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".dotnet/tools/wix.exe");
    if global.is_file() {
        return Ok(global);
    }
    Err(format!(
        "WiX v{version} is required to verify the MSI (run cargo xtask release msi --tag TAG --install-tool first)."
    ))
}

fn run_checked(program: &Path, args: &[String], what: &str) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("Cannot run {what}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let details = if stderr.trim().is_empty() {
        stdout.trim().to_owned()
    } else {
        stderr.trim().to_owned()
    };
    Err(format!("{what} failed ({}): {details}", output.status))
}

fn push_msiexec_property(command: &mut Command, name: &str, value: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.raw_arg(format!("{name}=\"{}\"", value.display()));
    }
    #[cfg(not(windows))]
    {
        command.arg(format!("{name}={}", value.display()));
    }
}

fn push_msiexec_transform(command: &mut Command, transform: &str) {
    if transform.starts_with(':') {
        command.arg(format!("TRANSFORMS={transform}"));
    } else {
        push_msiexec_property(command, "TRANSFORMS", Path::new(transform));
    }
}

fn run_smoke_install(
    msi: &Path,
    install_dir: &Path,
    transform: Option<&str>,
) -> Result<(), String> {
    if install_dir.exists() {
        fs::remove_dir_all(install_dir)
            .map_err(|error| format!("Cannot clean {}: {error}", install_dir.display()))?;
    }
    fs::create_dir_all(install_dir)
        .map_err(|error| format!("Cannot create {}: {error}", install_dir.display()))?;
    // Windows Installer rejects ".." segments, `\\?\` prefixes, and escaped
    // quotes (`\"...\"`) that `Command::arg` produces when callers embed quotes.
    let msi_canonical = dunce::canonicalize(msi)
        .map_err(|error| format!("Cannot resolve {}: {error}", msi.display()))?;
    let canonical = dunce::canonicalize(install_dir)
        .map_err(|error| format!("Cannot resolve {}: {error}", install_dir.display()))?;
    let transform_arg = transform
        .map(|value| {
            if value.starts_with(':') {
                Ok(value.to_owned())
            } else {
                dunce::canonicalize(Path::new(value))
                    .map(|path| path.to_string_lossy().into_owned())
                    .map_err(|error| format!("Cannot resolve {value}: {error}"))
            }
        })
        .transpose()?;

    let mut install_cmd = Command::new("msiexec.exe");
    install_cmd.arg("/i").arg(&msi_canonical);
    if let Some(value) = &transform_arg {
        push_msiexec_transform(&mut install_cmd, value);
    }
    install_cmd.args(["/qn", "/norestart"]);
    push_msiexec_property(&mut install_cmd, "INSTALLFOLDER", &canonical);
    let install = install_cmd
        .status()
        .map_err(|error| format!("Cannot run msiexec install: {error}"))?;
    if !install.success() {
        return Err(format!("Silent MSI install failed with status {install}."));
    }
    if !install_dir.join("OpenTaskbar.exe").is_file() {
        return Err(format!(
            "MSI did not install OpenTaskbar.exe into the custom folder {}.",
            install_dir.display()
        ));
    }

    let mut uninstall_cmd = Command::new("msiexec.exe");
    uninstall_cmd.arg("/x").arg(&msi_canonical);
    if let Some(value) = &transform_arg {
        push_msiexec_transform(&mut uninstall_cmd, value);
    }
    uninstall_cmd.args(["/qn", "/norestart"]);
    let uninstall = uninstall_cmd
        .status()
        .map_err(|error| format!("Cannot run msiexec uninstall: {error}"))?;
    if !uninstall.success() {
        return Err(format!(
            "Silent MSI uninstall failed with status {uninstall}."
        ));
    }
    if install_dir.exists() {
        return Err(format!(
            "MSI left the custom install folder behind after uninstall: {}",
            install_dir.display()
        ));
    }
    Ok(())
}

pub fn run(
    msi_path: Option<String>,
    architecture: Option<String>,
    wix_path: Option<String>,
    wix_version: Option<String>,
    transform: Option<String>,
    smoke_install: bool,
) -> Result<String, Vec<String>> {
    let Some(value) = msi_path else {
        return Err(vec!["Missing --msi-path PATH.".to_owned()]);
    };
    let msi = repo_path(&value);
    if !msi.is_file() {
        return Err(vec![format!("MSI package is missing: {}", msi.display())]);
    }
    let architecture = architecture.unwrap_or_else(|| "x64".to_owned());
    if !matches!(architecture.as_str(), "x64" | "x86") {
        return Err(vec![format!(
            "Unsupported architecture {architecture}; expected x64 or x86."
        )]);
    }
    let wix_version = wix_version.unwrap_or_else(|| "5.0.2".to_owned());
    let root = crate::repo_root();
    let wix = match find_wix(&root, wix_path, &wix_version) {
        Ok(wix) => wix,
        Err(error) => return Err(vec![error]),
    };

    // ICE91 warns about per-user folders in dual-purpose packages and ICE61
    // about same-version upgrades; both are intentional here.
    let msi_text = msi.to_string_lossy();
    let validate_args = vec![
        "msi".to_owned(),
        "validate".to_owned(),
        msi_text.into_owned(),
        "-sice".to_owned(),
        "61".to_owned(),
        "-sice".to_owned(),
        "91".to_owned(),
    ];
    if let Err(error) = run_checked(&wix, &validate_args, "MSI ICE validation") {
        return Err(vec![error]);
    }

    let work = TempDir::new("opentaskbar-msi-check");
    let decompiled = work.0.join("package.wxs");
    let intermediate = work.0.join("intermediate");
    let msi_text = msi.to_string_lossy();
    let decompile_args = vec![
        "msi".to_owned(),
        "decompile".to_owned(),
        msi_text.into_owned(),
        "-out".to_owned(),
        decompiled.to_string_lossy().into_owned(),
        "-intermediateFolder".to_owned(),
        intermediate.to_string_lossy().into_owned(),
    ];
    if let Err(error) = run_checked(&wix, &decompile_args, "MSI decompile") {
        return Err(vec![error]);
    }
    let source = match fs::read_to_string(&decompiled) {
        Ok(source) => source,
        Err(error) => {
            return Err(vec![format!(
                "Cannot read decompiled MSI {}: {error}",
                decompiled.display()
            )]);
        }
    };
    let required = [
        ("InstallDirDlg", "Destination Folder dialog"),
        ("WIXUI_INSTALLDIR", "install directory property"),
        ("Scope=\"perUser\"", "per-user install scope"),
        ("Name=\"OpenTaskbar.exe\"", "OpenTaskbar.exe payload"),
        (
            "ExeCommand=\"--uninstall-cleanup\"",
            "uninstall cleanup custom action",
        ),
    ];
    let product_name = format!("Name=\"OpenTaskbar ({architecture})\"");
    let missing: Vec<&str> = required
        .iter()
        .filter(|(token, _)| !source.contains(token))
        .map(|(_, meaning)| *meaning)
        .chain((!source.contains(&product_name)).then_some("x64/x86 product name as a fallback"))
        .collect();
    if !missing.is_empty() {
        return Err(vec![format!(
            "MSI {} is missing: {}.",
            msi.display(),
            missing.join(", ")
        )]);
    }

    #[cfg(windows)]
    {
        let (template, storages) =
            crate::release::installer::msi_db::inspect_embedded_transforms(&msi)
                .map_err(|error| vec![error])?;
        let (_, langs) = template
            .split_once(';')
            .ok_or_else(|| vec![format!("Malformed MSI PID_TEMPLATE: {template:?}")])?;
        let lang_list: Vec<&str> = langs
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .collect();
        if lang_list.len() != 14 {
            return Err(vec![format!(
                "MSI {} PID_TEMPLATE lists {} languages ({template}); expected 14.",
                msi.display(),
                lang_list.len()
            )]);
        }
        for lcid in &lang_list[1..] {
            if !storages.iter().any(|name| name == lcid) {
                return Err(vec![format!(
                    "MSI {} is missing embedded language transform storage :{lcid}.",
                    msi.display()
                )]);
            }
        }
    }

    if smoke_install {
        let resolved_transform = match transform {
            Some(value) if value.starts_with(':') => Some(value),
            Some(value) => {
                let path = repo_path(&value);
                if !path.is_file() {
                    return Err(vec![format!(
                        "Language transform is missing: {}",
                        path.display()
                    )]);
                }
                Some(path.to_string_lossy().into_owned())
            }
            None => None,
        };
        let install_dir = root.join(format!("artifacts/tmp/msi-smoke-{architecture}"));
        if let Err(error) = run_smoke_install(&msi, &install_dir, resolved_transform.as_deref()) {
            return Err(vec![error]);
        }
    }

    let mut message = format!(
        "MSI check passed for {}: ICE validation, 13 embedded language transforms, Destination Folder dialog, per-user scope and {} payload present.",
        msi.file_name().unwrap_or_default().to_string_lossy(),
        architecture
    );
    if smoke_install {
        message.push_str(" Silent custom-folder install/uninstall passed.");
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    const WXS: &str = include_str!("../../../packaging/msi/OpenTaskbar.wxs");

    #[test]
    fn wxs_comments_are_well_formed_xml() {
        // `--` inside an XML comment makes the whole WiX source unparsable.
        let mut rest = WXS;
        while let Some(start) = rest.find("<!--") {
            let after = &rest[start + 4..];
            let end = after.find("-->").expect("unterminated XML comment");
            assert!(
                !after[..end].contains("--"),
                "XML comment contains `--`: {}",
                &after[..end.min(80)]
            );
            rest = &after[end + 3..];
        }
    }

    #[test]
    fn wxs_uses_a_trademark_neutral_description() {
        assert!(!WXS.contains("macOS"));
        assert_eq!(
            WXS.matches("Description=\"A customizable dock and taskbar for Windows.\"")
                .count(),
            2
        );
    }

    #[test]
    fn wxs_runs_uninstall_cleanup_only_on_a_real_uninstall() {
        let action = WXS
            .split("<CustomAction Id=\"OpenTaskbarUninstallCleanup\"")
            .nth(1)
            .and_then(|rest| rest.split("/>").next())
            .expect("uninstall cleanup custom action");
        for attribute in [
            "FileRef=\"OpenTaskbarExe\"",
            "ExeCommand=\"--uninstall-cleanup\"",
            "Execute=\"deferred\"",
            "Impersonate=\"yes\"",
            "Return=\"ignore\"",
        ] {
            assert!(action.contains(attribute), "missing {attribute}");
        }
        let custom = WXS
            .split("<Custom Action=\"OpenTaskbarUninstallCleanup\"")
            .nth(1)
            .and_then(|rest| rest.split("/>").next())
            .expect("uninstall cleanup is sequenced");
        assert!(custom.contains("Before=\"RemoveFiles\""));
        assert!(custom.contains("REMOVE~=&quot;ALL&quot; AND NOT UPGRADINGPRODUCTCODE"));
    }

    #[test]
    fn uninstall_cleanup_argument_matches_the_app() {
        let app = include_str!("../../../crates/opentaskbar-app/src/uninstall_cleanup.rs");
        assert!(app.contains("UNINSTALL_CLEANUP_ARG: &str = \"--uninstall-cleanup\""));
    }
}
