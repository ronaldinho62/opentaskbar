//! Deterministic release archives and checksum verification.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;

fn hash(mut reader: impl Read) -> Result<String, String> {
    let mut digest = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for byte in digest.finalize() {
        write!(&mut hex, "{byte:02x}").map_err(|error| error.to_string())?;
    }
    Ok(hex)
}

pub(super) fn file_hash(path: &Path) -> Result<String, String> {
    hash(File::open(path).map_err(|error| format!("{}: {error}", path.display()))?)
}

fn archive(path: &Path, entries: &[(&str, &Path)]) -> Result<(), String> {
    let mut writer = zip::ZipWriter::new(File::create(path).map_err(|e| e.to_string())?);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (name, source) in entries {
        writer
            .start_file(*name, options)
            .map_err(|e| e.to_string())?;
        let mut file = File::open(source).map_err(|e| e.to_string())?;
        io::copy(&mut file, &mut writer).map_err(|e| e.to_string())?;
    }
    writer.finish().map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(File::open(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    for (name, source) in entries {
        let entry = zip.by_name(name).map_err(|e| e.to_string())?;
        if hash(entry)? != file_hash(source)? {
            return Err(format!("ZIP integrity failure: {name}"));
        }
    }
    Ok(())
}

fn asset(path: &Path, arch: &str, kind: &str) -> Result<Value, String> {
    Ok(json!({
        "name": path.file_name().and_then(|name| name.to_str()).ok_or("invalid asset name")?,
        "architecture": arch,
        "kind": kind,
        "size": fs::metadata(path).map_err(|e| e.to_string())?.len(),
        "sha256": file_hash(path)?,
        "port": "rust"
    }))
}

fn download_table(tag: &str, version: &str) -> String {
    use std::fmt::Write as _;
    let base = format!("https://github.com/alztrk/opentaskbar/releases/download/{tag}");
    let link = |name: String| format!("[{name}]({base}/{name})");
    let mut table = String::from(
        "### Download\n\n\
         | Package | Windows 10/11 (64-bit) | Windows 10/11 (32-bit) |\n\
         | :--- | :--- | :--- |\n",
    );
    type NameFn = fn(&str) -> String;
    let rows: [(&str, NameFn); 3] = [
        ("Installer (MSI, recommended)", super::msi_name),
        ("Portable (EXE)", super::exe_name),
        ("Portable ZIP", super::zip_name),
    ];
    for (label, make) in rows {
        let _ = writeln!(
            table,
            "| {label} | {} | {} |",
            link(make("x64")),
            link(make("x86"))
        );
    }
    let _ = writeln!(
        table,
        "| Store package (MSIX) | {} | {} |",
        link(super::msix_name(version, "x64")),
        link(super::msix_name(version, "x86"))
    );
    table.push_str(
        "\nMost PCs use the 64-bit MSI installer. No administrator rights are \
         needed; you can pick any install folder.\n\n\
         Verify a download against [checksums.txt](https://github.com/alztrk/opentaskbar/releases/download/",
    );
    table.push_str(tag);
    table.push_str(
        "/checksums.txt) (SHA-256), e.g. `Get-FileHash .\\OpenTaskbar-x64.msi`. \
         Release artifacts carry SLSA provenance attestation.\n",
    );
    table
}

fn notes(text: &str, tag: &str, version: &str) -> String {
    for heading in [tag.trim_start_matches('v'), version, "Unreleased"] {
        let section = text
            .lines()
            .skip_while(|line| {
                line.strip_prefix("## ")
                    .and_then(|title| title.split_whitespace().next())
                    != Some(heading)
            })
            .skip(1)
            .take_while(|line| !line.starts_with("## "))
            .collect::<Vec<_>>()
            .join("\n");
        if !section.trim().is_empty() {
            return format!(
                "## OpenTaskbar {tag}\n\n{}\n### Changes\n\n{}\n",
                download_table(tag, version),
                section.trim()
            );
        }
    }
    format!(
        "## OpenTaskbar {tag}\n\n{}\n### Changes\n\nNo changelog entry found for this version; see the commit history.\n",
        download_table(tag, version)
    )
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

pub(super) fn package(args: &[String]) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "Usage: cargo xtask release package [--tag TAG] [--commit SHA] [--complete] [--prerelease] [--dry-run]"
        );
        return Ok(());
    }
    let tag = crate::option(args, "tag").ok_or("--tag is required")?;
    let (version, channel) = crate::version::parse_tag(&tag).ok_or("invalid release tag")?;
    let requested_commit = crate::option(args, "commit");
    if crate::flag(args, "dry-run") {
        println!("Package x64 and x86 executables, multilingual MSIs and Store MSIX for {tag}");
        return Ok(());
    }
    crate::locale::run().map_err(|errors| errors.join("\n"))?;
    crate::version::run(Some(&tag)).map_err(|errors| errors.join("\n"))?;
    let root = crate::repo_root();
    let commit = super::source_commit(&root)?;
    if requested_commit
        .as_ref()
        .is_some_and(|value| value != &commit)
    {
        return Err("--commit does not match the source checkout".to_owned());
    }
    let live = root.join("artifacts/release");
    let stage = super::workspace::Stage::new(&root.join("artifacts"), "release-stage")?;
    let output = stage.path();
    for (arch, machine) in [("x64", 0x8664), ("x86", 0x014c)] {
        let name = format!("OpenTaskbar-{arch}.exe");
        let payload = live.join(&name);
        super::validate(&payload, machine)?;
        fs::copy(&payload, output.join(name)).map_err(|error| error.to_string())?;
    }
    let mut assets = Vec::new();
    for arch in ["x64", "x86"] {
        // The staging EXE already carries its fixed public name.
        let exe = output.join(super::exe_name(arch));
        let zip = output.join(super::zip_name(arch));
        archive(
            &zip,
            &[
                ("OpenTaskBar.exe", &exe),
                ("README.md", &root.join("README.md")),
                ("LICENSE", &root.join("LICENSE")),
            ],
        )?;
        assets.push(asset(&exe, arch, "rust-executable")?);
        assets.push(asset(&zip, arch, "rust-archive")?);
        let msi = root.join("artifacts/msi-rust").join(super::msi_name(arch));
        if msi.is_file() {
            let destination = output.join(super::msi_name(arch));
            fs::copy(&msi, &destination).map_err(|e| e.to_string())?;
            assets.push(asset(&destination, arch, "rust-installer")?);
        }
    }
    // Include Store packages when produced by the same local pipeline.
    for arch in ["x64", "x86"] {
        let name = super::msix_name(version, arch);
        let source = root.join("artifacts/msix-rust").join(&name);
        if source.is_file() {
            let destination = output.join(name);
            fs::copy(&source, &destination).map_err(|error| error.to_string())?;
            assets.push(asset(&destination, arch, "rust-msix")?);
        }
    }
    // A full release must contain one portable EXE, ZIP, multilingual MSI and MSIX per arch.
    if crate::flag(args, "complete") {
        for arch in ["x64", "x86"] {
            for (kind, expected) in [
                ("rust-executable", 1),
                ("rust-archive", 1),
                ("rust-installer", 1),
                ("rust-msix", 1),
            ] {
                let count = assets
                    .iter()
                    .filter(|asset| {
                        asset["architecture"].as_str() == Some(arch)
                            && asset["kind"].as_str() == Some(kind)
                    })
                    .count();
                if count != expected {
                    return Err(format!("{arch}: expected {expected} {kind}, found {count}"));
                }
            }
        }
    }
    let mut checksums = BTreeMap::new();
    for asset in &assets {
        let name = asset["name"].as_str().ok_or("missing asset name")?;
        let digest = asset["sha256"].as_str().ok_or("missing asset hash")?;
        checksums.insert(name, digest);
    }
    use std::fmt::Write as _;
    let mut lines = String::new();
    for (name, digest) in &checksums {
        writeln!(&mut lines, "{digest} *{name}").map_err(|error| error.to_string())?;
    }
    write(&output.join("checksums.txt"), &lines)?;
    let has_msi = assets.iter().any(|asset| asset["kind"] == "rust-installer");
    let mut manifest = json!({
        "schemaVersion": 4, "tag": tag, "version": version,
        "channel": if crate::version::is_commit_suffix(channel) { "dev" } else { channel },
        "prerelease": channel != "stable" || crate::flag(args, "prerelease"), "commit": commit,
        "checksumsFile": "checksums.txt", "assets": assets,
        "technicalArtifacts": super::TECHNICAL_FILES,
        "technicalArtifactsNote": "Retained as a CI artifact (90-day retention), not published as release assets. The package-manager descriptors are deterministically regenerable from checksums.txt and the tag via `cargo xtask release manifests --tag <tag>`.",
        "rustPort": {
            "manifest": "Cargo.toml", "crateVersion": env!("CARGO_PKG_VERSION"),
            "locales": 15, "keyParity": true,
            "watchdog": { "embedded": true, "architectureValidatedBy": "crates/opentaskbar-shell/build.rs",
                "runtimeExtraction": "shared app-data directory for crash recovery" }
        },
        "verification": {
            "checksums": "checksums.txt (verified before attestation)",
            "slsa": "actions/attest@v4 Sigstore provenance; subjects from checksums.txt",
            "virusTotal": "optional report-only scan of release ZIPs (VIRUSTOTAL_API_KEY)"
        }
    });
    if has_msi {
        manifest["rustInstaller"] = json!({
            "format": "msi", "authoring": "packaging/msi/OpenTaskbar.wxs (WiX v5 .NET tool)",
            "scope": "per-user; no elevation required",
            "folderSelection": "WixUI_InstallDir Destination Folder with Browse",
            "defaultDirectory": "%LOCALAPPDATA%\\Programs\\OpenTaskbar",
            "startMenu": "Start Menu and desktop shortcuts; removable from Settings > Apps",
            "localization": "en-US MSI with 13 embedded language transforms (_Storages)",
            "upgrade": "AllowSameVersionUpgrades with afterInstallExecute removal and forced file replacement; custom install folder preserved"
        });
        manifest["verification"]["msi"] =
            json!("wix msi validate ICEs plus cargo xtask gate msi dialog/payload check");
    }
    write(
        &output.join("release-manifest.json"),
        &serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
    )?;
    let changelog =
        fs::read_to_string(root.join("CHANGELOG.md")).map_err(|error| error.to_string())?;
    write(
        &output.join("release-notes.md"),
        &notes(&changelog, &tag, version),
    )?;
    verify(output)?;
    if crate::flag(args, "complete") {
        super::descriptors::generate(output, &tag)?;
    }
    if super::source_commit(&root)? != commit {
        return Err("source changed during packaging".to_owned());
    }
    stage.promote(&live)
}

fn parse_checksums(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut seen = BTreeMap::new();
    for line in text.lines() {
        let (digest, name) = line.split_once(" *").ok_or("malformed checksum row")?;
        if digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
            || name.is_empty()
            || name.contains(['/', '\\', ':'])
            || matches!(name, "." | "..")
            || seen.insert(name.to_owned(), digest.to_owned()).is_some()
        {
            return Err(format!("invalid or duplicate checksum entry: {name}"));
        }
    }
    if seen.is_empty() {
        return Err("no checksums found".to_owned());
    }
    Ok(seen)
}

/// Validates `checksums.txt` on its own, without the asset files or
/// `release-manifest.json`. This is the regeneration path for the
/// package-manager descriptors after the CI technical artifact expires:
/// a published `checksums.txt` plus the tag fully determines them.
pub(super) fn verify_checksums_only(output: &Path) -> Result<(), String> {
    let text = fs::read_to_string(output.join("checksums.txt")).map_err(|e| e.to_string())?;
    parse_checksums(&text)?;
    Ok(())
}

pub(super) fn verify(output: &Path) -> Result<(), String> {
    let text = fs::read_to_string(output.join("checksums.txt")).map_err(|e| e.to_string())?;
    let seen = parse_checksums(&text)?;
    for (name, digest) in &seen {
        if file_hash(&output.join(name))? != *digest {
            return Err(format!("checksum mismatch: {name}"));
        }
    }
    let manifest_text = fs::read_to_string(output.join("release-manifest.json"))
        .map_err(|error| error.to_string())?;
    let manifest: Value =
        serde_json::from_str(&manifest_text).map_err(|error| error.to_string())?;
    let entries = manifest["assets"]
        .as_array()
        .ok_or("missing manifest assets")?;
    let mut inventory = BTreeMap::new();
    for entry in entries {
        let name = entry["name"].as_str().ok_or("missing asset name")?;
        let digest = entry["sha256"].as_str().ok_or("missing asset hash")?;
        if seen.get(name).map(String::as_str) != Some(digest)
            || inventory
                .insert(name.to_owned(), digest.to_owned())
                .is_some()
        {
            return Err(format!("manifest/checksum mismatch: {name}"));
        }
        if entry["size"].as_u64()
            != Some(
                fs::metadata(output.join(name))
                    .map_err(|e| e.to_string())?
                    .len(),
            )
        {
            return Err(format!("manifest size mismatch: {name}"));
        }
    }
    if inventory != seen {
        return Err("manifest and checksum inventories differ".to_owned());
    }
    println!("Verified {} release assets", seen.len());
    Ok(())
}

pub(super) fn verify_command(args: &[String]) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("Usage: cargo xtask release verify [--tag TAG] [--commit SHA] [--complete]");
        return Ok(());
    }
    let output = crate::repo_root().join("artifacts/release");
    verify(&output)?;
    let manifest: Value = serde_json::from_slice(
        &fs::read(output.join("release-manifest.json")).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    for (option, field) in [("tag", "tag"), ("commit", "commit")] {
        if let Some(value) = crate::option(args, option)
            && manifest[field].as_str() != Some(value.as_str())
        {
            return Err(format!("release manifest {field} mismatch"));
        }
    }
    if crate::flag(args, "complete") {
        let tag = manifest["tag"].as_str().ok_or("missing manifest tag")?;
        let (version, _) = crate::version::parse_tag(tag).ok_or("invalid manifest tag")?;
        // Internal (CI) inventory: the 8 public packages plus, below, the
        // technical files. The public release upload is the same 8 packages
        // plus checksums.txt (9 assets); see release.yml.
        let mut expected = std::collections::BTreeSet::new();
        for arch in ["x64", "x86"] {
            expected.insert(super::exe_name(arch));
            expected.insert(super::zip_name(arch));
            expected.insert(super::msi_name(arch));
            expected.insert(super::msix_name(version, arch));
        }
        let entries = manifest["assets"]
            .as_array()
            .ok_or("missing manifest assets")?;
        let actual = entries
            .iter()
            .map(|entry| {
                entry["name"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or("missing asset name")
            })
            .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
        if actual != expected {
            return Err("release asset inventory is incomplete or unexpected".to_owned());
        }
        super::descriptors::verify_expected(&output, tag)?;
        crate::manifests::run(Some(tag.to_owned()), None).map_err(|errors| errors.join("\n"))?;
        let changelog = fs::read_to_string(crate::repo_root().join("CHANGELOG.md"))
            .map_err(|error| error.to_string())?;
        let actual_notes = fs::read_to_string(output.join("release-notes.md"))
            .map_err(|error| error.to_string())?;
        if actual_notes != notes(&changelog, tag, version) {
            return Err("release notes differ from the source changelog".to_owned());
        }
        for name in super::TECHNICAL_FILES {
            expected.insert(name.to_owned());
        }
        for name in ["checksums.txt", "release-notes.md"] {
            expected.insert(name.to_owned());
        }
        for entry in fs::read_dir(&output).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_file()
                || !expected.remove(&name)
            {
                return Err(format!("unexpected release output: {name}"));
            }
        }
        if !expected.is_empty() {
            return Err(format!("missing release outputs: {expected:?}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sha256() {
        assert_eq!(
            hash(&b"abc"[..]).as_deref(),
            Ok("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }

    #[test]
    fn notes_include_download_table_with_full_urls() {
        let rendered = notes("## 1.0.0\n\nFix\n", "v1.0.0-stable", "1.0.0");
        let base = "https://github.com/alztrk/opentaskbar/releases/download/v1.0.0-stable";
        for name in [
            "OpenTaskbar-x64.msi",
            "OpenTaskbar-x86.msi",
            "OpenTaskbar-x64.exe",
            "OpenTaskbar-x86-portable.zip",
            "OpenTaskbar_1.0.0.0_x64.msix",
            "checksums.txt",
        ] {
            assert!(
                rendered.contains(&format!("{base}/{name}")),
                "missing {name}"
            );
        }
        assert!(rendered.contains("recommended"));
        assert!(rendered.contains("### Changes\n\nFix"));
        // No package-manager or Store-listing links while those channels are
        // not yet reachable.
        assert!(!rendered.contains("winget install"));
        assert!(!rendered.contains("scoop install"));
        assert!(!rendered.contains("apps.microsoft.com"));
    }

    #[test]
    fn empty_changelog_section_falls_back() {
        assert!(
            notes("## 1.0.0\n\n## Unreleased\nFix\n", "v1.0.0-stable", "1.0.0").contains("Fix")
        );
    }

    #[test]
    fn deterministic_zip_and_entry_integrity() {
        let stage = super::super::workspace::Stage::new(&std::env::temp_dir(), "zip-test")
            .expect("temporary test directory");
        let path = stage.path();
        let input = path.join("input.txt");
        fs::write(&input, "release payload").expect("fixture");
        let first = path.join("first.zip");
        let second = path.join("second.zip");
        archive(&first, &[("payload.txt", &input)]).expect("first archive");
        archive(&second, &[("payload.txt", &input)]).expect("second archive");
        assert_eq!(file_hash(&first), file_hash(&second));
    }

    #[test]
    fn rejects_tampered_and_duplicate_checksum_inventory() {
        let stage = super::super::workspace::Stage::new(&std::env::temp_dir(), "inventory-test")
            .expect("temporary test directory");
        let path = stage.path();
        let file = path.join("payload.exe");
        fs::write(&file, b"payload").expect("fixture");
        let entry = asset(&file, "x64", "rust-executable").expect("asset");
        let digest = file_hash(&file).expect("hash");
        let row = format!("{digest} *payload.exe\n");
        write(&path.join("checksums.txt"), &row).expect("checksum");
        write(
            &path.join("release-manifest.json"),
            &json!({"assets": [entry]}).to_string(),
        )
        .expect("manifest");
        assert!(verify(path).is_ok());
        write(&path.join("checksums.txt"), &row.repeat(2)).expect("duplicate");
        assert!(verify(path).is_err());
        write(&path.join("checksums.txt"), &row).expect("restore checksum");
        fs::write(&file, b"modified").expect("tamper fixture");
        assert!(verify(path).is_err());
    }
}
