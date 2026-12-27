//! Both invocations must produce the same PDF bytes.

use crate::{fonts, fs, tool};
use anyhow::{Result, ensure};
use std::path::Path;

const VERSION: &str = concat!("sivi ", env!("CARGO_PKG_VERSION"));
const HEADER: &[u8] = b"%PDF-";
const TRAILER: &[u8] = b"%%EOF";

/// Compares the compiler version and the two copies of the fixture PDF.
///
/// # Errors
///
/// Rejects a version mismatch, missing PDF markers, or a difference between runs.
pub fn fixture_digest(version: &str, first: &[u8], second: &[u8]) -> Result<String> {
    ensure!(
        version.trim_end() == VERSION,
        "expected compiler version {VERSION}"
    );
    ensure!(
        first.starts_with(HEADER) && first.trim_ascii_end().ends_with(TRAILER),
        "missing PDF header or trailer"
    );
    ensure!(first == second, "fixture builds produced different PDFs");
    Ok(fonts::digest(first))
}

const FIXTURE: &str = "fixtures/decks/pass-basic/deck.md";
const DECK: &str = "deck.md";

/// Builds the same deck in two fresh directories using the extracted executable.
///
/// # Errors
///
/// Reports an absent fixture or compiler, a failed build, or different PDF bytes.
pub fn check_executable(root: &Path, path: &Path) -> Result<String> {
    let fixture = fs::read(&root.join(FIXTURE))?;
    let version_check = tempfile::tempdir()?;
    let mut compiler = tool::packaged(path, version_check.path())?;
    let version = tool::capture(compiler.arg("--version"), "sivi --version")?;
    let build = || -> Result<Vec<u8>> {
        let workspace = tempfile::tempdir()?;
        let directory = workspace.path();
        fs::write_new(&directory.join(DECK), &fixture, fs::DOCUMENT_MODE)?;
        let mut command = tool::packaged(path, directory)?;
        command.args(["build", "--deny-warnings", DECK, "--output", "-"]);
        let output = tool::output(&mut command, "sivi build")?;
        ensure!(
            output.status.success(),
            "sivi build failed with {}:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(output.stdout)
    };
    fixture_digest(&version, &build()?, &build()?)
}
