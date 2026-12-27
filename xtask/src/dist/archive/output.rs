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

fn check_fixture(fixture: &str) -> Result<()> {
    ensure!(
        fixture.len() == SHA256_LENGTH
            && fixture
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "invalid fixture digest"
    );
    Ok(())
}

fn file_names(target: Target) -> (String, String) {
    let stem = format!("sivi-{}-{target}", env!("CARGO_PKG_VERSION"));
    let binary = format!("{stem}.zip");
    let report = format!("{stem}.cdx.json");
    (binary, report)
}

fn manifest((binary, report): (&str, &str), (archive, inventory): (&[u8], &str)) -> String {
    let zip_hash = fonts::digest(archive);
    let report_hash = fonts::digest(inventory.as_bytes());
    format!("{zip_hash}  {binary}\n{report_hash}  {report}\n")
}

/// Checks the downloaded files before comparing the fixture PDF digests.
///
/// # Errors
///
/// Rejects incomplete sets, links, changed files, or a different inventory target.
pub fn read_fixture_digest(directory: &Path, target: Target) -> Result<String> {
    use anyhow::Context;
    ensure!(
        fs::entry_kind(directory)? == fs::Kind::Directory,
        "invalid directory for {target}"
    );
    let (binary, report) = file_names(target);
    let files = [binary.as_str(), report.as_str(), CHECKSUMS, FIXTURE_DIGEST];
    let listing = fs::entries(directory)?;
    ensure!(
        listing.len() == files.len(),
        "incomplete or unexpected files for {target}"
    );
    for name in files {
        let path = directory.join(name);
        ensure!(
            listing.contains(&path) && fs::entry_kind(&path)? == fs::Kind::File,
            "invalid file for {target}: {name}"
        );
    }
    let archive = fs::read(&directory.join(&binary))?;
    let inventory = fs::read_to_string(&directory.join(&report))?;
    let checksums = fs::read_to_string(&directory.join(CHECKSUMS))?;
    ensure!(
        !archive.is_empty() && checksums == manifest((&binary, &report), (&archive, &inventory)),
        "invalid checksums for {target}"
    );
    crate::dist::verify_inventory_target(target, &inventory)?;
    let digest = fs::read_to_string(&directory.join(FIXTURE_DIGEST))?;
    let fixture = digest
        .strip_suffix('\n')
        .context("missing digest terminator")?;
    check_fixture(fixture)?;
    Ok(fixture.to_owned())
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
    check_fixture(fixture)?;
    let (binary, report) = file_names(target);
    let checksums = manifest((&binary, &report), (archive, inventory));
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
