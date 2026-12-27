//! The inventory generator writes beside each manifest, including the one for xtask.

use crate::fs;
use anyhow::{Result, ensure};
use std::path::Path;

const MANIFEST: &str = "Cargo.toml";
const LOCKFILE: &str = "Cargo.lock";
const WORKSPACE_FILES: [&str; 3] = [MANIFEST, LOCKFILE, ".cargo/config.toml"];
const PACKAGE_FILES: [&str; 4] = [MANIFEST, "src/lib.rs", "src/main.rs", "build.rs"];
const CRATES: &str = "crates";
const TASKS: &str = "xtask";

/// Copies only the files that describe the workspace and its compilation targets.
///
/// # Errors
///
/// Rejects a missing manifest, an unreadable input, or a symbolic link.
pub fn inventory_workspace(root: &Path) -> Result<tempfile::TempDir> {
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
