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

/// Checks that every inventoried asset appears in the extracted executable.
///
/// # Errors
///
/// Reports a changed source, an inconsistent inventory, or an absent file.
pub fn verify_embedded(root: &Path, image: &[u8], inventory: &str) -> Result<()> {
    let assets = crate::dist::asset_components(root)?
        .into_values()
        .flatten()
        .collect::<Vec<_>>();
    check_embedded(root, image, inventory, &assets)
}

fn check_embedded(
    root: &Path,
    image: &[u8],
    inventory: &str,
    assets: &[serde_json::Value],
) -> Result<()> {
    use anyhow::Context;

    let report: serde_json::Value = serde_json::from_str(inventory)?;
    let components = report
        .get("components")
        .and_then(serde_json::Value::as_array)
        .context("inventory components")?;
    let listed: Vec<_> = components
        .iter()
        .filter(|item| item["type"] == "file")
        .collect();
    ensure!(
        !assets.is_empty()
            && listed.len() == assets.len()
            && assets.iter().all(|asset| listed.contains(&asset)),
        "unexpected file components in the inventory"
    );
    for asset in assets {
        let name = asset["name"].as_str().context("bundled file name")?;
        let data = fs::read(&root.join(name))?;
        let digest = asset
            .pointer("/hashes/0/content")
            .and_then(serde_json::Value::as_str)
            .context("missing asset checksum")?;
        ensure!(
            !data.is_empty() && digest == fonts::digest(&data),
            "incorrect checksum for {name}"
        );
        ensure!(
            memchr::memmem::find(image, &data).is_some(),
            "missing {name} in the executable"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{check_embedded, fonts, fs};
    use serde_json::json;

    #[test]
    fn embedded_files_match_the_inventory_sources_and_executable() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let asset = |name: &str, bytes: &[u8]| {
            fs::write(&root.join(name), bytes).unwrap();
            json!({"type":"file", "name":name, "hashes":[{"alg":"SHA-256", "content":fonts::digest(bytes)}]})
        };
        let face = asset("fonts/file.ttf", b"\0\x99\0");
        let colors = asset("themes/code/colors.toml", b"cyan");
        let executable = b"start\0\x99\0--cyan--end";
        let check = |bytes: &[u8], components| {
            let inventory = json!({"components":components}).to_string();
            check_embedded(root, bytes, &inventory, &[face.clone(), colors.clone()])
        };
        let files = json!([colors, {"type":"library"}, face]);
        check(executable, files.clone()).unwrap();
        for invalid in [
            json!([]),
            json!([face, face]),
            json!([face, colors, colors]),
            json!([colors, {"type":"file", "name":"../unsafe"}]),
        ] {
            let result = check(executable, invalid);
            assert!(matches!(result, Err(e) if e.to_string().contains("inventory")));
        }
        for changed in [b"start\0\x99\x01--cyan--end", b"start\0\x99\0--CYAN--end"] {
            let result = check(changed, files.clone());
            assert!(matches!(result, Err(e) if e.to_string().contains("executable")));
        }
        fs::write(&root.join("fonts/file.ttf"), b"start").unwrap();
        let result = check(executable, files);
        assert!(matches!(result, Err(e) if e.to_string().contains("checksum")));
    }
}
