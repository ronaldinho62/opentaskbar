// Build-time failures are intentional configuration/toolchain errors: abort the
// build with a clear message instead of shipping a wrong-architecture binary.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::env;
use std::path::PathBuf;

// `cc` is used in non-Store builds to compile the embedded native updater.
#[cfg(feature = "store")]
use cc as _;

#[cfg(not(feature = "store"))]
mod updater {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    const IMAGE_FILE_MACHINE_I386: u16 = 0x014C;
    const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;

    mod native {
        include!("../../tools/build-support/native_exe.rs");
    }

    fn pe_machine(path: &Path) -> Option<u16> {
        let bytes = fs::read(path).ok()?;
        if bytes.len() < 0x40 || &bytes[..2] != b"MZ" {
            return None;
        }
        let offset = u32::from_le_bytes(bytes[0x3C..0x40].try_into().ok()?) as usize;
        let pe_end = offset.checked_add(4)?;
        let machine_end = offset.checked_add(6)?;
        if machine_end > bytes.len() || &bytes[offset..pe_end] != b"PE\0\0" {
            return None;
        }
        Some(u16::from_le_bytes(
            bytes[pe_end..machine_end].try_into().ok()?,
        ))
    }

    pub fn build_native_updater() {
        let target = env::var("TARGET").expect("TARGET");
        let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        let expected_machine = match target_arch.as_str() {
            "x86_64" => IMAGE_FILE_MACHINE_AMD64,
            "x86" => IMAGE_FILE_MACHINE_I386,
            other => panic!("No native updater build rule for target architecture `{other}`"),
        };

        let manifest_dir =
            PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
        let source = std::path::absolute(manifest_dir.join("../../tools/updater/updater.c"))
            .expect("Bad updater source path");
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

        // A wrong-architecture helper must fail the build instead of shipping a
        // binary that cannot update an installation of the same architecture.
        let updater = native::try_build(&native::Spec {
            name: "OpenTaskbarUpdater",
            source: &source,
            out_dir: &out_dir,
            target: &target,
            libs: &["user32", "shell32", "bcrypt"],
        })
        .unwrap_or_else(|err| panic!("{err}"));

        let actual = pe_machine(&updater).unwrap_or(0);
        assert!(
            actual == expected_machine,
            "updater PE machine mismatch: expected 0x{expected_machine:04X}, got 0x{actual:04X}"
        );

        println!(
            "cargo:rustc-env=OT_UPDATER_EXE={}",
            updater.to_string_lossy()
        );
        println!("cargo:rerun-if-changed={}", source.to_string_lossy());
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=OPENTASKBAR_RELEASE_TAG");
    let tag = env::var("OPENTASKBAR_RELEASE_TAG")
        .unwrap_or_else(|_| format!("v{}", env!("CARGO_PKG_VERSION")));
    let version = tag.strip_prefix('v').unwrap_or(&tag);
    println!("cargo:rustc-env=OT_RELEASE_VERSION={version}");
    println!("cargo:rustc-env=OT_DISPLAY_VERSION=v{version}");
    println!("cargo:rerun-if-changed=resources/opentaskbar.exe.manifest");
    println!("cargo:rerun-if-changed=resources/OpenTaskBar.ico");

    if env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // Generate the resource script so VERSIONINFO always matches the
        // workspace version (Properties > Details showed blank/gray fields
        // without it, issues #411/#416).
        let manifest_dir =
            PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
        let numeric: Vec<u32> = version
            .trim_start_matches('v')
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect::<String>()
            .split('.')
            .filter_map(|part| part.parse().ok())
            .collect();
        let (major, minor, patch) = (
            numeric.first().copied().unwrap_or(0),
            numeric.get(1).copied().unwrap_or(0),
            numeric.get(2).copied().unwrap_or(0),
        );
        let file_version = format!("{major}.{minor}.{patch}.0");
        let resources = manifest_dir.join("resources");
        let rc = format!(
            "#define RT_MANIFEST 24\n\
             1 ICON \"{icon}\"\n\
             1 RT_MANIFEST \"{manifest}\"\n\
             1 VERSIONINFO\n\
             FILEVERSION {major},{minor},{patch},0\n\
             PRODUCTVERSION {major},{minor},{patch},0\n\
             FILEOS 0x40004\n\
             FILETYPE 0x1\n\
             FILESUBTYPE 0x0\n\
             BEGIN\n\
             \x20BLOCK \"StringFileInfo\"\n\
             \x20BEGIN\n\
             \x20 BLOCK \"040904B0\"\n\
             \x20 BEGIN\n\
             \x20  VALUE \"CompanyName\", \"OpenTaskbar contributors\"\n\
             \x20  VALUE \"FileDescription\", \"OpenTaskbar\"\n\
             \x20  VALUE \"FileVersion\", \"{file_version}\"\n\
             \x20  VALUE \"InternalName\", \"OpenTaskbar\"\n\
             \x20  VALUE \"LegalCopyright\", \"Copyright (c) 2026 OpenTaskbar contributors\"\n\
             \x20  VALUE \"OriginalFilename\", \"OpenTaskbar.exe\"\n\
             \x20  VALUE \"ProductName\", \"OpenTaskbar\"\n\
             \x20  VALUE \"ProductVersion\", \"{file_version}\"\n\
             \x20 END\n\
             \x20END\n\
             \x20BLOCK \"VarFileInfo\"\n\
             \x20BEGIN\n\
             \x20 VALUE \"Translation\", 0x409, 1200\n\
             \x20END\n\
             END\n",
            icon = resources
                .join("OpenTaskBar.ico")
                .to_string_lossy()
                .replace('\\', "/"),
            manifest = resources
                .join("opentaskbar.exe.manifest")
                .to_string_lossy()
                .replace('\\', "/"),
        );
        let rc_path = out_dir.join("opentaskbar.rc");
        std::fs::write(&rc_path, rc).expect("write generated resource script");
        embed_resource::compile(rc_path.to_string_lossy().into_owned(), embed_resource::NONE)
            .manifest_optional()
            .unwrap();
        #[cfg(not(feature = "store"))]
        updater::build_native_updater();
    }
}
