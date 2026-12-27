//! The inventory generator writes beside each manifest, including the one for xtask.

use crate::{fs, tool};
use anyhow::{Result, ensure};
use std::path::Path;

const MANIFEST: &str = "Cargo.toml";
pub(super) const LOCKFILE: &str = "Cargo.lock";
const WORKSPACE_FILES: [&str; 3] = [MANIFEST, LOCKFILE, ".cargo/config.toml"];
const PACKAGE_FILES: [&str; 4] = [MANIFEST, "src/lib.rs", "src/main.rs", "build.rs"];
const CRATES: &str = "crates";
const TASKS: &str = "xtask";

const VALIDATION_VERSION: &str = "v1_5";
const GENERATED_INPUT: &str = "sivi.cdx.json";

fn validator(directory: &Path, path: &Path) -> std::process::Command {
    let mut command = tool::Tool::CycloneDx.command(directory);
    command
        .args([
            "validate",
            "--input-version",
            VALIDATION_VERSION,
            "--input-format",
            "json",
            "--input-file",
        ])
        .arg(path)
        .arg("--fail-on-errors");
    command
}

/// Checks the inventory with the pinned `cyclonedx validate` command.
///
/// # Errors
///
/// Rejects a schema error or an unavailable validator.
pub fn validate_schema(document: &str) -> Result<()> {
    let workspace = tempfile::tempdir()?;
    let path = workspace.path().join(GENERATED_INPUT);
    fs::write(&path, document.as_bytes())?;
    let mut command = validator(workspace.path(), &path);
    let result = tool::output(&mut command, "cyclonedx validate")?;
    ensure!(
        result.status.success(),
        "CycloneDX validation failed with {}:\n{}\n{}",
        result.status,
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(())
}

const INPUT: &str = "crates/sivi/Cargo.toml";
const REPORT: &str = "crates/sivi/sivi_bin_all.cdx.json";

fn generator(root: &Path, epoch: &str) -> std::process::Command {
    let mut command = tool::Tool::Cargo.command(root);
    command
        .env("SOURCE_DATE_EPOCH", epoch)
        .env("CARGO_NET_OFFLINE", "true")
        .args([
            "cyclonedx",
            "--manifest-path",
            INPUT,
            "--format",
            "json",
            "--spec-version",
            super::graph::SPEC_VERSION,
            "--target",
            "all",
            "--target-in-filename",
            "--describe",
            "binaries",
        ]);
    command
}

pub(super) fn report(root: &Path, copy: &Path) -> Result<String> {
    let epoch = tool::capture(
        tool::repository(root).args(["log", "-1", "--format=%ct"]),
        "read commit time",
    )?;
    let timestamp = epoch.trim();
    ensure!(timestamp.parse::<u64>().is_ok(), "invalid commit time");

    tool::capture(&mut generator(copy, timestamp), "cargo cyclonedx")?;
    ensure!(
        fs::read(&root.join(LOCKFILE))? == fs::read(&copy.join(LOCKFILE))?,
        "inventory generation changed Cargo.lock"
    );
    fs::read_to_string(&copy.join(REPORT))
}

/// Copies only the files that describe the workspace and its compilation targets.
///
/// # Errors
///
/// Rejects a missing manifest, an unreadable input, or a symbolic link.
pub(super) fn inventory_workspace(root: &Path) -> Result<tempfile::TempDir> {
    let workspace = tempfile::tempdir()?;
    let copy = |source: &Path| {
        ensure!(
            fs::entry_kind(source)? == fs::Kind::File,
            "invalid Cargo input"
        );
        let target = workspace.path().join(source.strip_prefix(root)?);
        fs::write(&target, &fs::read(source)?)
    };
    for directory in [CRATES, TASKS, ".cargo"] {
        ensure!(
            fs::entry_kind(&root.join(directory))? == fs::Kind::Directory,
            "missing {directory}"
        );
    }
    for file in WORKSPACE_FILES {
        copy(&root.join(file))?;
    }
    let mut members = fs::entries(&root.join(CRATES))?;
    members.push(root.join(TASKS));
    for directory in members {
        if fs::entry_kind(&directory)? == fs::Kind::Directory {
            ensure!(
                fs::entry_kind(&directory.join("src"))? == fs::Kind::Directory,
                "missing source directory"
            );
            for file in PACKAGE_FILES {
                let source = directory.join(file);
                if file == MANIFEST || fs::kind(&source)?.is_some() {
                    copy(&source)?;
                }
            }
        }
    }
    Ok(workspace)
}

#[cfg(test)]
mod tests {
    use super::generator;
    use std::path::Path;

    #[test]
    fn the_validator_must_fail_on_cyclonedx_json_schema_errors() {
        let directory = Path::new("inventory directory");
        let path = directory.join("sivi.cdx.json");
        let command = super::validator(directory, &path);
        assert_eq!(command.get_program(), "cyclonedx");
        assert_eq!(command.get_current_dir(), Some(directory));
        let words = command
            .get_args()
            .map(|word| word.to_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            words,
            [
                "validate",
                "--input-version",
                "v1_5",
                "--input-format",
                "json",
                "--input-file",
                path.to_str().unwrap(),
                "--fail-on-errors"
            ]
        );
    }

    #[test]
    fn the_generator_uses_a_frozen_source_time_and_all_targets_offline() {
        let root = Path::new("inventory checkout");
        let command = generator(root, "12345678");
        assert_eq!(command.get_program(), "cargo");
        assert_eq!(command.get_current_dir(), Some(root));
        let words = command
            .get_args()
            .map(|word| word.to_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            words,
            [
                "cyclonedx",
                "--manifest-path",
                "crates/sivi/Cargo.toml",
                "--format",
                "json",
                "--spec-version",
                "1.5",
                "--target",
                "all",
                "--target-in-filename",
                "--describe",
                "binaries"
            ]
        );
        for (name, value) in [
            ("CARGO_NET_OFFLINE", "true"),
            ("SOURCE_DATE_EPOCH", "12345678"),
        ] {
            assert!(
                command
                    .get_envs()
                    .any(|(key, entry)| key == name && entry.is_some_and(|item| item == value))
            );
        }
    }
}
