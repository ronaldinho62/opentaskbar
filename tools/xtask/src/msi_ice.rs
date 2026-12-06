//! Windows Installer ICE validation policy for the per-user OpenTaskbar MSI.
//!
//! `wix msi validate` reports warnings through its exit code 0, so ignoring the
//! output would hide regressions. The package has two documented architectural
//! exceptions:
//!
//! * ICE61 warns when a `MajorUpgrade` row removes an equal version. That is
//!   intentional because MSI ignores the fourth version field, so dev and
//!   stable builds of the same `X.Y.Z` compare equal.
//! * ICE91 warns about files in per-user-only directories. The package rejects
//!   per-machine installs, so the warning is harmless by Microsoft's own
//!   definition.
//!
//! This module accepts only those exact diagnostics and fails on anything else.

const ICE61_PREFIX: &str = "ICE61: This product should remove only older versions of itself. The Maximum version is not less than the current product.";
const ICE91_PREFIX: &str = "ICE91: The file '";
const ICE91_DIRECTORY: &str = "will be installed to the per user directory 'INSTALLFOLDER' that doesn't vary based on ALLUSERS value.";
const EXPECTED_PER_USER_FILES: [&str; 3] = ["OpenTaskbarExe", "ReadmeFile", "LicenseFile"];

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct IceSummary {
    pub(crate) same_version_upgrades: usize,
    pub(crate) per_user_files: usize,
}

pub(crate) fn validate(
    diagnostics: &str,
    product_version: &str,
) -> Result<IceSummary, Vec<String>> {
    let mut failures = Vec::new();
    let mut same_version_upgrades = 0;
    let mut per_user_files = Vec::new();

    for line in diagnostics
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if line.contains(": error ") {
            failures.push(format!("unexpected ICE error: {line}"));
            continue;
        }
        if !line.contains(": warning ") {
            continue;
        }
        if line.contains("ICE61:") {
            if is_expected_ice61(line, product_version) {
                same_version_upgrades += 1;
            } else {
                failures.push(format!("unexpected ICE61 warning: {line}"));
            }
        } else if line.contains("ICE91:") {
            match expected_per_user_file(line) {
                Some(file) => per_user_files.push(file),
                None => failures.push(format!("unexpected ICE91 warning: {line}")),
            }
        } else if line.contains("ICE") {
            failures.push(format!("unexpected ICE warning: {line}"));
        }
    }

    if same_version_upgrades != 1 {
        failures.push(format!(
            "expected exactly one documented same-version ICE61 warning, found {same_version_upgrades}"
        ));
    }
    for expected in EXPECTED_PER_USER_FILES {
        let count = per_user_files
            .iter()
            .filter(|file| **file == expected)
            .count();
        if count != 1 {
            failures.push(format!(
                "expected exactly one documented ICE91 warning for {expected}, found {count}"
            ));
        }
    }
    if per_user_files.len() != EXPECTED_PER_USER_FILES.len() {
        failures.push(format!(
            "expected {} documented per-user ICE91 warnings, found {}",
            EXPECTED_PER_USER_FILES.len(),
            per_user_files.len()
        ));
    }

    if failures.is_empty() {
        Ok(IceSummary {
            same_version_upgrades,
            per_user_files: per_user_files.len(),
        })
    } else {
        Err(failures)
    }
}

fn is_expected_ice61(line: &str, product_version: &str) -> bool {
    line.contains(ICE61_PREFIX)
        && line
            .trim_end()
            .ends_with(&format!("({product_version} {product_version})"))
}

fn expected_per_user_file(line: &str) -> Option<&'static str> {
    let rest = line.split_once(ICE91_PREFIX)?.1;
    let (file, details) = rest.split_once('\'')?;
    if !details.contains(ICE91_DIRECTORY) {
        return None;
    }
    EXPECTED_PER_USER_FILES
        .iter()
        .copied()
        .find(|expected| *expected == file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION: &str = "0.3.5.0";

    fn warning(ice: &str) -> String {
        format!(r"D:\src\packaging\msi\OpenTaskbar.wxs(50) : warning WIX1076: {ice}")
    }

    fn expected_diagnostics() -> String {
        [
            warning(&format!(
                "ICE61: This product should remove only older versions of itself. The Maximum version is not less than the current product. ({VERSION} {VERSION})"
            )),
            warning(&format!(
                "ICE91: The file 'OpenTaskbarExe' {ICE91_DIRECTORY}"
            )),
            warning(&format!("ICE91: The file 'ReadmeFile' {ICE91_DIRECTORY}")),
            warning(&format!("ICE91: The file 'LicenseFile' {ICE91_DIRECTORY}")),
        ]
        .join("\n")
    }

    #[test]
    fn accepts_only_the_documented_architectural_exceptions() {
        assert_eq!(
            validate(&expected_diagnostics(), VERSION),
            Ok(IceSummary {
                same_version_upgrades: 1,
                per_user_files: 3,
            })
        );
    }

    #[test]
    fn rejects_a_different_ice61_version_range() {
        let diagnostics =
            expected_diagnostics().replace(&format!("({VERSION} {VERSION})"), "(0.3.6.0 0.3.5.0)");
        let failures = validate(&diagnostics, VERSION).expect_err("newer maximum must fail");
        assert!(failures.iter().any(|failure| failure.contains("ICE61")));
    }

    #[test]
    fn rejects_ice91_for_an_unexpected_file_or_directory() {
        let diagnostics = expected_diagnostics().replace("'ReadmeFile'", "'UnlistedPayload'");
        let failures = validate(&diagnostics, VERSION).expect_err("unknown file must fail");
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("UnlistedPayload"))
        );

        let diagnostics = expected_diagnostics().replace("'INSTALLFOLDER'", "'ProgramFilesFolder'");
        let failures =
            validate(&diagnostics, VERSION).expect_err("per-machine directory must fail");
        assert!(failures.iter().any(|failure| failure.contains("ICE91")));
    }

    #[test]
    fn rejects_errors_and_unknown_ice_warnings() {
        let diagnostics = format!(
            "{}\n{}",
            expected_diagnostics(),
            warning("ICE38: Component AppExecutable installs to user profile")
        );
        let failures = validate(&diagnostics, VERSION).expect_err("unknown ICE must fail");
        assert!(failures.iter().any(|failure| failure.contains("ICE38")));

        let diagnostics = format!(
            "{}\n{}",
            expected_diagnostics(),
            r"D:\src\packaging\msi\OpenTaskbar.wxs(1) : error WIX1076: ICE61: bad range"
        );
        let failures = validate(&diagnostics, VERSION).expect_err("ICE error must fail");
        assert!(failures.iter().any(|failure| failure.contains("error")));
    }

    #[test]
    fn rejects_missing_expected_warnings() {
        let failures = validate("", VERSION).expect_err("missing warnings must fail");
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("same-version ICE61"))
        );
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("OpenTaskbarExe"))
        );
    }
}
