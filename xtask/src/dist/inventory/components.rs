//! Match the package identities in a Cargo inventory to the lockfile.

use super::Document;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Digest {
    alg: String,
    content: String,
}

#[derive(Deserialize)]
pub(super) struct Component {
    pub(super) name: String,
    pub(super) version: String,
    #[serde(rename = "bom-ref")]
    pub(super) id: String,
    #[serde(default)]
    hashes: Vec<Digest>,
}

#[derive(Deserialize)]
struct Lockfile {
    package: Vec<Locked>,
}

#[derive(Deserialize)]
struct Locked {
    name: String,
    version: String,
    source: Option<String>,
    checksum: Option<String>,
}

impl Locked {
    fn matches(&self, component: &Component) -> bool {
        match (&self.source, &self.checksum, component.hashes.as_slice()) {
            (None, None, []) => component.id.starts_with("path+file:"),
            (Some(source), Some(checksum), [hash]) => {
                component.id == format!("{source}#{}@{}", self.name, self.version)
                    && hash.alg == "SHA-256"
                    && hash.content == *checksum
                    && checksum.len() == 64
                    && checksum.bytes().all(|byte| byte.is_ascii_hexdigit())
            }
            _ => false,
        }
    }
}

/// Compares the raw Cargo inventory with the locked package sources.
///
/// # Errors
///
/// Rejects an unknown package, an ambiguous identity, or a checksum mismatch.
pub fn verify_checksums(document: &str, lockfile: &str) -> Result<()> {
    let report: Document<Component> = serde_json::from_str(document)?;
    let lock: Lockfile = toml::from_str(lockfile)?;
    let mut packages = BTreeMap::new();
    for package in lock.package {
        let key = format!("{}@{}", package.name, package.version);
        ensure!(
            packages.insert(key, package).is_none(),
            "duplicate package in Cargo.lock"
        );
    }
    for component in std::iter::once(report.metadata.component).chain(report.components) {
        let key = format!("{}@{}", component.name, component.version);
        let package = packages
            .remove(&key)
            .with_context(|| format!("missing or repeated package {key}"))?;
        ensure!(
            package.matches(&component),
            "source or checksum mismatch for {key}"
        );
    }
    Ok(())
}
