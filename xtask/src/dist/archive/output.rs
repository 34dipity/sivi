//! The distribution checksums cover the archive and the inventory.

use super::Target;
use crate::{fonts, fs};
use anyhow::{Result, ensure};
use std::path::{Path, PathBuf};

const CHECKSUMS: &str = "SHA256SUMS";
const FIXTURE_DIGEST: &str = "fixture.sha256";
const SHA256_LENGTH: usize = 64;

const OUTPUT_DIRECTORIES: [&str; 2] = ["target", "dist"];

/// Checks the destination before starting a native build.
///
/// # Errors
///
/// Rejects redirected output directories and existing archive sets.
pub fn destination(root: &Path, target: Target) -> Result<PathBuf> {
    let mut parent = root.to_path_buf();
    for name in OUTPUT_DIRECTORIES {
        parent.push(name);
        fs::create_dir_all(&parent)?;
        ensure!(
            fs::entry_kind(&parent)? == fs::Kind::Directory,
            "invalid output directory {}",
            parent.display()
        );
    }
    let output = parent.join(target.triple());
    ensure!(
        fs::kind(&output)?.is_none() && !fs::entries(&parent)?.contains(&output),
        "archive destination already exists at {}",
        output.display()
    );
    Ok(output)
}

/// Saves the checked bytes and the separate fixture digest for comparison across targets.
///
/// # Errors
///
/// Rejects an invalid digest, an existing destination, or a failed write.
pub fn write_outputs(
    output: &Path,
    target: Target,
    (archive, inventory): (&[u8], &str),
    fixture: &str,
) -> Result<()> {
    ensure!(
        !archive.is_empty() && !inventory.trim().is_empty(),
        "missing distribution bytes"
    );
    ensure!(
        fixture.len() == SHA256_LENGTH
            && fixture
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "invalid fixture digest"
    );
    let stem = format!("sivi-{}-{target}", env!("CARGO_PKG_VERSION"));
    let binary = format!("{stem}.zip");
    let report = format!("{stem}.cdx.json");
    let zip_hash = fonts::digest(archive);
    let report_hash = fonts::digest(inventory.as_bytes());
    let checksums = format!("{zip_hash}  {binary}\n{report_hash}  {report}\n");
    let fixture_hash = format!("{fixture}\n");

    fs::create_fresh(output)?;
    for (name, bytes) in [
        (binary.as_str(), archive),
        (report.as_str(), inventory.as_bytes()),
        (FIXTURE_DIGEST, fixture_hash.as_bytes()),
        (CHECKSUMS, checksums.as_bytes()),
    ] {
        let path = output.join(name);
        fs::write_new(&path, bytes, fs::DOCUMENT_MODE)?;
        ensure!(fs::read(&path)? == bytes, "output mismatch for {name}");
    }
    Ok(())
}
