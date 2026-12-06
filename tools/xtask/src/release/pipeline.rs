//! Ordered, fail-fast release orchestration.

pub(super) fn run(args: &[String]) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "Usage: cargo xtask release all [--tag TAG] [--install-tool] [--skip-target-install] [--prerelease] [--dry-run] [--commit SHA]"
        );
        return Ok(());
    }
    let mut tag = None;
    let mut commit = None;
    let mut install = false;
    let mut skip_target_install = false;
    let mut prerelease = false;
    let mut dry_run = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--tag" => tag = Some(iter.next().ok_or("--tag requires a value")?),
            "--commit" => commit = Some(iter.next().ok_or("--commit requires a value")?),
            "--install-tool" => install = true,
            "--skip-target-install" => skip_target_install = true,
            "--prerelease" => prerelease = true,
            "--dry-run" => dry_run = true,
            _ => return Err(format!("unknown pipeline option: {arg}")),
        }
    }
    let tag = tag.ok_or("--tag is required")?;
    crate::version::parse_tag(tag).ok_or("invalid release tag")?;
    if !dry_run {
        crate::version::run(Some(tag)).map_err(|errors| errors.join("\n"))?;
    }
    let mut commands = Vec::new();
    for arch in ["x64", "x86"] {
        let mut build = vec!["build", "--arch", arch, "--tag", tag];
        if skip_target_install {
            build.push("--skip-target-install");
        }
        commands.push(build);
        let mut msi = vec!["msi", "--tag", tag, "--arch", arch];
        if install {
            msi.push("--install-tool");
        }
        commands.push(msi);
        let mut msix = vec!["msix", "--tag", tag, "--arch", arch];
        if skip_target_install {
            msix.push("--skip-target-install");
        }
        commands.push(msix);
    }
    let mut package = vec!["package", "--tag", tag, "--complete"];
    if let Some(commit) = commit {
        package.extend(["--commit", commit]);
    }
    if prerelease {
        package.push("--prerelease");
    }
    commands.push(package);
    commands.push(vec!["verify", "--complete", "--tag", tag]);

    let started = std::time::Instant::now();
    for command in commands {
        println!("==> cargo xtask release {}", command.join(" "));
        if !dry_run {
            let args = command.into_iter().map(str::to_owned).collect::<Vec<_>>();
            let step = std::time::Instant::now();
            super::dispatch(&args)?;
            println!("OK ({:.2}s)", step.elapsed().as_secs_f64());
        }
    }
    if !dry_run {
        println!(
            "Release completed in {:.2}s",
            started.elapsed().as_secs_f64()
        );
    }
    Ok(())
}
