//! Both invocations must produce the same PDF bytes.

use crate::fonts;
use anyhow::{Result, ensure};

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
