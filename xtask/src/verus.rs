//! The Verus gate: the pinned release verifies the core's unbounded specifications and refuses a false one.
//!
//! Verus runs as the standalone driver over the core's root, so the core keeps no Verus dependency.
//! Specifications sit behind `cfg_attr(verus_keep_ghost, ..)`, which the driver sets and `cargo` never does.

use crate::fs;
use crate::tool::{Tool, capture, output};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The release the image installs and the reports must identify.
pub const VERSION: &str = env!("SIVI_RUST_VERUS_VERSION");
pub const COMMIT: &str = env!("SIVI_RUNNER_VERUS_COMMIT");

/// The Rust toolchain the release drives, which `rustup` must hold.
pub const TOOLCHAIN: &str = env!("SIVI_RUST_VERUS_TOOLCHAIN");

/// Where the proof image installs the release.
const INSTALL: &str = "/opt/sivi/verus";
const DRIVER: &str = "verus-x86-linux/verus";

/// The crate root Verus verifies.
pub const SOURCE: &str = "crates/sivi-core/src/lib.rs";
pub const CRATE_NAME: &str = "sivi_core";
pub const EDITION: &str = "2024";

/// A crate whose one specification is false, which Verus must refuse.
pub const NEGATIVE: &str = "xtask/proofs/verus-negative/src/lib.rs";

#[derive(Debug, Deserialize)]
struct Report {
    #[serde(rename = "func-details", default)]
    functions: serde_json::Map<String, serde_json::Value>,
    #[serde(rename = "verification-results")]
    results: Results,
    verus: Identity,
}

#[derive(Debug, Deserialize)]
struct Results {
    success: bool,
    #[serde(rename = "encountered-vir-error", default)]
    vir_error: bool,
    #[serde(default)]
    verified: u64,
    #[serde(default)]
    errors: u64,
}

#[derive(Debug, Deserialize)]
struct Identity {
    version: String,
    commit: String,
}

fn driver(install: &Path) -> Result<PathBuf> {
    let path = install.join(DRIVER);
    ensure!(
        fs::is_file(&path)?,
        "the offline image needs the Verus driver at {}",
        path.display()
    );
    Ok(path)
}

fn run(root: &Path, source: &str, crate_name: &str) -> Result<Report> {
    let mut command = Tool::Rustup.command(root);
    command
        .args(["run", TOOLCHAIN])
        .arg(driver(Path::new(INSTALL))?)
        .args([
            "--crate-type=lib",
            &format!("--crate-name={crate_name}"),
            &format!("--edition={EDITION}"),
            "--no-cheating",
            "--output-json",
        ])
        .arg(root.join(source));
    let result = output(&mut command, "verus")?;
    let text = String::from_utf8(result.stdout).context("verus printed invalid UTF-8")?;
    let start = text.find('{').with_context(|| {
        format!(
            "verus printed no report:\n{}",
            String::from_utf8_lossy(&result.stderr)
        )
    })?;
    serde_json::from_str(text.get(start..).unwrap_or_default()).context("parse the Verus report")
}

fn require_identity(report: &Report) -> Result<()> {
    ensure!(
        report.verus.version == VERSION && report.verus.commit == COMMIT,
        "the report comes from Verus {} ({}), not the pinned {VERSION} ({COMMIT})",
        report.verus.version,
        report.verus.commit
    );
    Ok(())
}

/// Verifies the core and refuses the negative control.
///
/// # Errors
///
/// Returns an error when a specification fails, no function was verified, or the false specification passes.
pub fn verify(root: &Path) -> Result<()> {
    crate::containers::require_worker()?;
    let version = capture(
        Tool::Rustup
            .command(root)
            .args(["run", TOOLCHAIN, "rustc", "--version"]),
        "rustup run",
    )?;
    ensure!(
        version.contains(TOOLCHAIN),
        "the toolchain {TOOLCHAIN} Verus drives is unavailable; found: {}",
        version.trim()
    );
    let report = run(root, SOURCE, CRATE_NAME)?;
    require_identity(&report)?;
    ensure!(
        report.results.success && !report.results.vir_error && report.results.errors == 0,
        "Verus refused the core's specifications: {} verified, {} errors",
        report.results.verified,
        report.results.errors
    );
    ensure!(
        report.results.verified > 0 && !report.functions.is_empty(),
        "Verus verified nothing in the core; the specifications are not reaching the driver"
    );
    let control = run(root, NEGATIVE, "verus_negative")?;
    require_identity(&control)?;
    if control.results.success || control.results.errors == 0 {
        bail!("the Verus fixture with a false specification passed; the gate cannot show it fails");
    }
    ensure!(
        !control.results.vir_error,
        "the Verus fixture failed with a tool error, not a refuted specification"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{INSTALL, Report, VERSION};

    #[test]
    fn the_image_must_contain_the_verus_driver() {
        let root = tempfile::tempdir().unwrap();
        let driver = root.path().join("verus-x86-linux/verus");
        let missing = super::driver(root.path());
        let path = driver.display().to_string();
        assert!(matches!(missing, Err(error) if error.to_string().contains(&path)));
        let other = tempfile::tempdir().unwrap();
        crate::fs::create_dir_all(&other.path().join("verus-x86-linux/verus")).unwrap();
        super::driver(other.path()).unwrap_err();
        crate::fs::write(&driver, b"driver").unwrap();
        assert_eq!(super::driver(root.path()).unwrap(), driver);
    }

    #[test]
    fn the_report_reads_its_outcome_and_identity() {
        let report: Report = serde_json::from_str(
            r#"{"func-details":{"a":{}},"verification-results":{"encountered-error":false,"encountered-vir-error":false,"success":true,"verified":3,"errors":0},"verus":{"profile":"release","version":"0.2026.10.04.426d8b0","platform":{"os":"macos","arch":"aarch64"},"toolchain":"1.98.1","commit":"426d8b01e7ffb910a36c15e1f870ff985bb61eef"}}"#,
        )
        .unwrap();
        assert!(report.results.success);
        assert_eq!(report.results.verified, 3);
        assert_eq!(report.functions.len(), 1);
        super::require_identity(&report).unwrap();
        let stale: Report = serde_json::from_str(
            r#"{"verification-results":{"success":true},"verus":{"version":"0","commit":"0"}}"#,
        )
        .unwrap();
        super::require_identity(&stale).unwrap_err();
    }

    #[test]
    fn the_image_recipe_uses_the_pinned_verus_archive() {
        let recipe = include_str!("../proofs/rust/Dockerfile").replace("${VERUS_VERSION}", VERSION);
        let digest = env!("SIVI_RUST_VERUS_SHA256");
        let (_, revision) = VERSION.rsplit_once('.').unwrap();
        assert!(super::COMMIT.starts_with(revision));
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let archive = format!("/release/{VERSION}/verus-{VERSION}-x86-linux.zip /tmp/verus.zip");
        assert!(recipe.lines().any(|line| {
            line.starts_with("ADD --checksum=sha256:${VERUS_SHA256} ") && line.ends_with(&archive)
        }));
        assert!(recipe.contains(&format!("unzip -q /tmp/verus.zip -d {INSTALL}")));
        assert!(!include_str!("verus.rs").contains(digest));
    }
}
