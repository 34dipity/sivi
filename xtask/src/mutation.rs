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

pub(crate) const PATCH: &str = "mutation.diff";

pub(crate) fn stage(job: &Path, patch: Option<&str>) -> Result<()> {
    if let Some(text) = patch {
        crate::fs::write(&job.join(PATCH), text.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_selected_job_receives_the_patch() {
        let jobs = tempfile::tempdir().unwrap();
        let focused = jobs.path().join("focused");
        let full = jobs.path().join("full");
        let text = "--- a/path\n+++ b/path\n@@ -1 +1 @@\n-before\n+after\n";
        super::stage(&focused, Some(text)).unwrap();
        super::stage(&full, None).unwrap();
        let path = focused.join("mutation.diff");
        assert!(crate::fs::is_file(&path).unwrap());
        assert_eq!(crate::fs::read_to_string(&path).unwrap(), text);
        assert!(!crate::fs::is_file(&full.join("mutation.diff")).unwrap());
    }
}
