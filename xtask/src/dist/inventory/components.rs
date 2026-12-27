//! Match the package identities in a Cargo inventory to the lockfile.

use super::Document;
use crate::dist::{Package, Role, build::BINARY};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Selects portable component fields for a compiled workspace package.
///
/// # Errors
///
/// Rejects a mismatched package identity or an invalid license expression.
pub fn package_component(package: &Package, raw: &Value, roles: &BTreeSet<Role>) -> Result<Value> {
    let key = package.key();
    let kind = if package.name == BINARY {
        "application"
    } else {
        "library"
    };
    ensure!(
        raw["name"] == package.name
            && raw["version"] == package.version
            && raw["type"] == kind
            && roles.contains(&Role::Target)
            && package.source.is_none()
            && raw["bom-ref"]
                .as_str()
                .is_some_and(|id| id.starts_with("path+file:"))
            && package
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
            && package
                .version
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c)),
        "invalid identity for {key}"
    );
    let [license] = raw["licenses"]
        .as_array()
        .context("component licenses")?
        .as_slice()
    else {
        anyhow::bail!("expected one license expression for {key}");
    };
    let expression = license["expression"]
        .as_str()
        .context("license expression")?;
    ensure!(
        !expression.trim().is_empty()
            && expression
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" -.()+".contains(&c)),
        "invalid license expression for {key}"
    );
    Ok(json!({
        "type":kind, "name":package.name, "version":package.version, "scope":"required",
        "bom-ref":format!("workspace:{key}"),"licenses":[{"expression":expression}]
    }))
}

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

#[cfg(test)]
mod tests {
    use super::package_component;
    use crate::dist::{Package, Role};
    use serde_json::json;
    use std::collections::BTreeSet;

    #[test]
    fn workspace_references_omit_local_paths_including_package_urls() {
        let package: Package = serde_json::from_value(json!({
            "name":"sivi","version":"1","id":"workspace","source":null,
            "manifest_path":"Cargo.toml","targets":[{"kind":["bin"]}]
        }))
        .unwrap();
        for path in ["file:///Users/user/repo", "file:///C:/build%20dir/repo"] {
            let raw = json!({
                "type":"application","name":"sivi","version":"1",
                "bom-ref": format!("path+{path}#1"),
                "purl":format!("pkg:cargo/sivi@1?download_url={path}"),
                "licenses":[{"expression":"MIT OR Apache-2.0"}],
                "description":path
            });
            let roles = BTreeSet::from([Role::Target]);
            let entry = package_component(&package, &raw, &roles).unwrap();
            assert_eq!(
                entry,
                json!({
                    "type":"application","name":"sivi","version":"1","scope":"required",
                    "bom-ref":"workspace:sivi@1","licenses":[{"expression":"MIT OR Apache-2.0"}]
                })
            );
            let mut leaked = raw;
            leaked["licenses"][0]["expression"] = json!(path);
            package_component(&package, &leaked, &roles).unwrap_err();
        }
    }
}
