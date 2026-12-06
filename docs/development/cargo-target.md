# Cargo target directory

Compiler output is not written to the default `target/` directory. `.cargo/config.toml` sets `build.target-dir` to `artifacts/cargo`. `CARGO_TARGET_DIR` overrides that path when it is set. Relative values in the environment are resolved from the current working directory. Relative values in `.cargo/config.toml` are resolved from the repository root. The command reads `CARGO_TARGET_DIR`, this repository's `.cargo/config.toml`, and then `<repo>/target`; it does not read `$CARGO_HOME` or parent-directory configs.

`cargo xtask release clean` removes generated release bundles only: `artifacts/release`, `artifacts/msi-rust` and `artifacts/msix-rust`. It does not remove `artifacts/cargo`.

## Inspect

```pwsh
cargo xtask target status
```

`status` is the default, so `cargo xtask target` prints the same report. The report lists each top-level file and directory with a size and a total. Symlinks and Windows junctions are named and are not followed, so a link cannot add another drive to the total. A target root that is itself a symlink or junction is refused by both `status` and `clean`.

## Clean

```pwsh
cargo xtask target clean
cargo xtask target clean --dry-run
cargo xtask target clean --yes
cargo xtask target clean --profile flycheck0 --dry-run
cargo xtask target clean --keep debug --keep release --dry-run
```

`clean` without `--yes` only prints the plan. `--dry-run` and `--yes` together are rejected. Nothing in `build.rs` or CI runs this command.

With neither `--profile` nor `--keep`, the plan contains only stale directories:

- `tmp`
- names that start with `flycheck` (rust-analyzer scratch profiles)
- names that start with `.xtask-delete-` (a previous cleanup that was interrupted)

`debug`, `release`, `release-fast`, `debugging` and directories such as `x86_64-pc-windows-msvc` are left alone. Name them with `--profile`, or keep the ones you still need and remove every other real directory:

```pwsh
cargo xtask target clean --profile i686-pc-windows-msvc --yes
cargo xtask target clean --keep debug --yes
```

`--profile` and `--keep` each accept one or more directory names; repeat the flag for more than one. `..`, slashes, drive prefixes and extra path segments are rejected, and the command returns before it deletes anything.

A symlink or junction is never a deletion target. Cleanup stops if Cargo holds a build or artifact lock. Lock files are checked under the target root, each profile, and each target-triple/profile pair. A separate `build.build-dir` is not inspected. On Windows, a file in use also causes cleanup to skip its directory. Do not run `target clean --yes` while `cargo build`, `cargo test` or rust-analyzer is using the same target directory.

Before deleting, every file in a selected directory is opened exclusively to detect a live build. This is safe but can take time on very large profiles.

On Windows, `cargo xtask` normally runs `artifacts/cargo/debug/opentaskbar-xtask.exe`, so selecting `debug` reports it as in use and leaves it intact.
