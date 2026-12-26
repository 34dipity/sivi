//! The host selects tracked Rust changes for an offline mutation check.

use crate::tool;
use anyhow::{Result, ensure};
use std::path::Path;

pub(crate) fn patch(root: &Path, base: &str, packages: &mut Vec<&'static str>) -> Result<String> {
    let git =
        |args: &[&str]| tool::capture(tool::repository(root).args(args), "select Rust changes");
    let commit = git(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{base}^{{commit}}"),
    ])?;
    ensure!(commit.trim() == base, "expected a full commit ID");
    let mut patch = String::new();
    let mut changed = Vec::new();
    for &package in packages.iter() {
        let pattern = format!(":(glob)crates/{package}/**/*.rs");
        let untracked = git(&[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            &pattern,
        ])?;
        ensure!(untracked.is_empty(), "untracked Rust files in {package}");
        let text = git(&[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--diff-filter=AM",
            base,
            "--",
            &pattern,
        ])?;
        if !text.is_empty() {
            changed.push(package);
            patch.push_str(&text);
        }
    }
    ensure!(!changed.is_empty(), "no selected Rust changes");
    *packages = changed;
    Ok(patch)
}
