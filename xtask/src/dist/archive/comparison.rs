//! Only complete native builds contribute to the comparison.

use super::{Target, read_fixture_digest};
use crate::fs;
use anyhow::{Context, Result, ensure};
use std::path::Path;

/// Compares the fixture PDF digests from all supported native builds.
///
/// # Errors
///
/// Rejects a missing or unexpected target, invalid files, or unequal PDF digests.
pub fn compare_archives(directory: &Path) -> Result<String> {
    ensure!(
        fs::entry_kind(directory)? == fs::Kind::Directory,
        "expected an archive directory"
    );
    let entries = fs::entries(directory)?;
    ensure!(
        entries.len() == Target::ALL.len(),
        "missing or unexpected archive targets"
    );
    let mut results = Vec::new();
    for target in Target::ALL {
        let path = directory.join(target.triple());
        ensure!(entries.contains(&path), "missing archive for {target}");
        let digest = read_fixture_digest(&path, target)
            .with_context(|| format!("check the archive for {target}"))?;
        results.push((target.triple(), digest));
    }
    let (_, expected) = results.first().context("missing PDF digests")?;
    ensure!(
        results.iter().all(|(_, value)| value == expected),
        "different fixture PDF digests for the native targets: {results:?}"
    );
    Ok(expected.clone())
}
