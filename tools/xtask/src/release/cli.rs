//! Shared strict option contract for the native release commands.

use std::collections::BTreeSet;

pub(super) fn validate(command: &str, args: &[String]) -> Result<(), String> {
    let (values, flags): (&[&str], &[&str]) = match command {
        "build" => (
            &["--arch", "--tag"],
            &["--skip-target-install", "--dry-run"],
        ),
        "msi" => (&["--arch", "--tag"], &["--install-tool", "--dry-run"]),
        "msix" => (
            &["--arch", "--tag"],
            &["--skip-target-install", "--dry-run"],
        ),
        "package" => (
            &["--tag", "--commit"],
            &["--complete", "--prerelease", "--dry-run"],
        ),
        "all" => (
            &["--tag", "--commit"],
            &[
                "--install-tool",
                "--skip-target-install",
                "--prerelease",
                "--dry-run",
            ],
        ),
        "manifests" | "validate-manifests" => (&["--tag"], &[]),
        "clean" => (&[], &["--yes", "--dry-run"]),
        "verify" => (&["--tag", "--commit"], &["--complete"]),
        "doctor" | "tag" => (&[], &[]),
        _ => return Err(format!("unknown release command: {command}; use --help")),
    };
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(());
    }
    let mut seen = BTreeSet::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if !seen.insert(arg.as_str()) {
            return Err(format!("duplicate option: {arg}"));
        }
        if values.contains(&arg.as_str()) {
            let value = iter
                .next()
                .ok_or_else(|| format!("{arg} requires a value"))?;
            if value.is_empty() || value.starts_with('-') {
                return Err(format!("{arg} requires a value"));
            }
        } else if !flags.contains(&arg.as_str()) {
            return Err(format!("unknown option for {command}: {arg}"));
        }
    }
    Ok(())
}

/// The workspace version is already compiled into xtask by Cargo.
pub(super) fn workspace_tag() -> Result<String, String> {
    let version = env!("CARGO_PKG_VERSION");
    if version.ends_with("-stable") {
        return crate::version::tag_for_workspace(version, "");
    }
    crate::version::tag_for_workspace(version, &crate::version::head_commit()?)
}

pub(super) fn normalize(args: &[String]) -> Result<Vec<String>, String> {
    let mut resolved = args.to_vec();
    if let Some(command) = args.first()
        && !matches!(command.as_str(), "help" | "--help" | "-h")
    {
        validate(command, &args[1..])?;
        if matches!(
            command.as_str(),
            "all" | "build" | "msi" | "msix" | "package" | "manifests" | "validate-manifests"
        ) && !args[1..]
            .iter()
            .any(|arg| matches!(arg.as_str(), "--tag" | "--help" | "-h"))
        {
            resolved.extend(["--tag".to_owned(), workspace_tag()?]);
        }
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_missing_and_unknown_options() {
        for args in [
            vec!["--tag"],
            vec!["--tag", "--dry-run"],
            vec!["--tag", "v1.0.0-stable", "--extra"],
            vec!["--tag", "v1.0.0-stable", "--tag", "v1.0.0-stable"],
        ] {
            let args = args.into_iter().map(str::to_owned).collect::<Vec<_>>();
            assert!(validate("package", &args).is_err());
        }
    }

    #[test]
    fn defaults_to_workspace_tag_only_for_tagged_commands() {
        let expected = workspace_tag().expect("workspace release tag");
        for command in [
            "all",
            "build",
            "msi",
            "msix",
            "package",
            "manifests",
            "validate-manifests",
        ] {
            let args = [command.to_owned()];
            let normalized = normalize(&args).expect("default tag");
            assert_eq!(
                normalized,
                [command.to_owned(), "--tag".to_owned(), expected.clone()]
            );
            let explicit = [command, "--tag", "v1.2.3-stable"].map(str::to_owned);
            assert_eq!(normalize(&explicit).as_deref(), Ok(explicit.as_slice()));
        }
        for args in [vec!["verify"], vec!["all", "--help"]] {
            let args = args.into_iter().map(str::to_owned).collect::<Vec<_>>();
            assert_eq!(normalize(&args).as_deref(), Ok(args.as_slice()));
        }
    }
}
