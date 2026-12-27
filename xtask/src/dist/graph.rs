//! Cargo's target-specific tree supplies the active normal and build edges.

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Direct dependencies indexed by package name and version.
pub type Edges = BTreeMap<String, BTreeSet<String>>;

/// Reads Cargo tree output with `--prefix depth` and `--format '|{p}'`.
///
/// # Errors
///
/// Rejects a missing or ambiguous root and a dependency without a parent.
pub fn dependency_tree(root: &str, source: &str) -> Result<Edges> {
    let mut edges = Edges::new();
    let mut path = Vec::<String>::new();
    for line in source.lines() {
        let (prefix, label) = line.split_once('|').context("missing package label")?;
        let depth = prefix
            .parse::<usize>()
            .context("invalid dependency depth")?;
        ensure!(depth <= path.len(), "missing parent for {label}");
        path.truncate(depth);

        let mut fields = label.split_whitespace();
        let name = fields.next().context("missing package name")?;
        let version = fields
            .next()
            .and_then(|word| word.strip_prefix('v'))
            .filter(|version| !version.is_empty())
            .context("missing package version")?;
        let key = format!("{name}@{version}");
        if let Some(parent) = path.last() {
            ensure!(!path.contains(&key), "cycle through {key}");
            edges.entry(parent.clone()).or_default().insert(key.clone());
        } else {
            ensure!(edges.is_empty() && key == root, "unexpected root {key}");
        }
        edges.entry(key.clone()).or_default();
        path.push(key);
    }
    ensure!(!edges.is_empty(), "empty dependency tree");
    Ok(edges)
}

#[derive(Debug, Deserialize)]
struct PackageTarget {
    kind: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Package {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: Option<String>,
    pub manifest_path: PathBuf,
    targets: Vec<PackageTarget>,
}

impl Package {
    #[must_use]
    pub fn key(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }

    #[must_use]
    pub fn has_build_script(&self) -> bool {
        self.targets
            .iter()
            .any(|target| target.kind == ["custom-build"])
    }
}

/// Associates each tree label with one opaque package ID from Cargo metadata.
///
/// # Errors
///
/// Rejects incomplete metadata and ambiguous package identities.
pub fn catalog(metadata: &str) -> Result<BTreeMap<String, Package>> {
    #[derive(Deserialize)]
    struct Packages {
        packages: Vec<Package>,
    }

    let input: Packages = serde_json::from_str(metadata).context("read Cargo packages")?;
    let mut result = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for package in input.packages {
        let key = package.key();
        ensure!(
            !package.name.is_empty()
                && !package.version.is_empty()
                && !package.id.is_empty()
                && !package.targets.is_empty(),
            "incomplete package {key}"
        );
        ensure!(
            ids.insert(package.id.clone()),
            "duplicate Cargo ID for {key}"
        );
        ensure!(
            result.insert(key.clone(), package).is_none(),
            "ambiguous package {key}"
        );
    }
    ensure!(!result.is_empty(), "empty Cargo metadata");
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::catalog;
    use serde_json::json;

    #[test]
    fn package_keys_and_cargo_ids_must_both_be_unique() {
        let entry = |name, id| {
            json!({
                "name": name, "version": "1", "id": id,
                "source": null, "manifest_path": "Cargo.toml",
                "targets": [{"kind": ["lib"]}]
            })
        };
        let first = entry("alpha", "id1");
        let second = entry("beta", "id2");
        let packages = |other| json!({"packages": [first, other]}).to_string();
        catalog(&packages(second)).unwrap();
        for invalid in [
            entry("alpha", "id2"),
            entry("beta", "id1"),
            entry("", "id2"),
        ] {
            catalog(&packages(invalid)).unwrap_err();
        }
    }
}
