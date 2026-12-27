//! Match the package identities in a Cargo inventory to the lockfile.

use super::Document;
use crate::dist::{Package, Role, build::BINARY};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Selects portable component fields for a compiled package.
///
/// # Errors
///
/// Rejects a mismatched package identity or an invalid license expression.
pub(super) fn package_component(
    package: &Package,
    raw: &Value,
    roles: &BTreeSet<Role>,
) -> Result<Value> {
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
            && roles.iter().any(|role| *role != Role::BuildScript)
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
    let scope = if roles.contains(&Role::Target) {
        "required"
    } else {
        "excluded"
    };
    let mut entry = json!({
        "type":kind,"name":package.name,"version":package.version,"scope":scope,
        "licenses":[{"expression":expression}]
    });
    let fields = entry.as_object_mut().context("package component")?;
    if package.source.is_some() {
        let url = format!("pkg:cargo/{key}");
        ensure!(
            raw["bom-ref"] == package.id && raw["purl"] == url,
            "invalid package URL for {key}"
        );
        let hashes = raw["hashes"].as_array().context("component hashes")?;
        let [hash] = hashes.as_slice() else {
            anyhow::bail!("missing digest for {key}");
        };
        let digest = hash["content"].as_str().context("hash content")?;
        ensure!(
            hash["alg"] == "SHA-256"
                && digest.len() == 64
                && digest.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid SHA-256 for {key}"
        );
        fields.insert("purl".into(), json!(url));
        fields.insert("bom-ref".into(), json!(url));
        fields.insert("hashes".into(), json!([{"alg":"SHA-256","content":digest}]));
    } else {
        ensure!(
            raw["bom-ref"]
                .as_str()
                .is_some_and(|id| id.starts_with("path+file:")),
            "invalid workspace reference for {key}"
        );
        fields.insert("bom-ref".into(), json!(format!("workspace:{key}")));
    }
    Ok(entry)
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
    fn host_tools_are_excluded_unless_the_target_also_uses_them() {
        let source = "registry+https://example.com/index";
        let id = format!("{source}#common@2");
        let package: Package = serde_json::from_value(json!({
            "name":"common","version":"2","id":id,"source":source,
            "manifest_path":"Cargo.toml","targets":[{"kind":["lib"]}]
        }))
        .unwrap();
        let digest = "56".repeat(32);
        let mut raw = json!({
            "type":"library","name":"common","version":"2","bom-ref":id,
            "purl":"pkg:cargo/common@2","licenses":[{"expression":"MIT"}],
            "hashes":[{"alg":"SHA-256","content":digest,"path":"file:///tmp/local"}]
        });
        let host = BTreeSet::from([Role::Host]);
        for roles in [host.clone(), BTreeSet::from([Role::ProceduralMacro])] {
            let result = package_component(&package, &raw, &roles);
            assert!(matches!(&result, Ok(entry) if entry["scope"] == "excluded"));
            let entry = result.unwrap();
            assert_eq!(entry["hashes"], json!([{"alg":"SHA-256","content":digest}]));
            assert_eq!(entry["bom-ref"], "pkg:cargo/common@2");
            assert_eq!(entry["purl"], "pkg:cargo/common@2");
        }
        let both = BTreeSet::from([Role::Host, Role::Target]);
        let target = package_component(&package, &raw, &both).unwrap();
        assert_eq!(target["scope"], "required");
        raw["purl"] = json!("pkg:cargo/common@2?download_url=file:///tmp");
        package_component(&package, &raw, &host).unwrap_err();
    }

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
