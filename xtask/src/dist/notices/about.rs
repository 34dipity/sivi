//! Use only the package labels, license identifiers, and original texts from cargo-about.

use super::super::Package;
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

#[derive(Deserialize)]
struct Identity {
    name: String,
    version: String,
    source: Option<String>,
}

impl Identity {
    fn key(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }
}

#[derive(Deserialize)]
struct Use {
    #[serde(rename = "crate")]
    package: Identity,
}

#[derive(Deserialize)]
struct License {
    id: String,
    text: String,
    used_by: Vec<Use>,
}

#[derive(Deserialize)]
struct Declared {
    package: Identity,
}

#[derive(Deserialize)]
struct Report {
    crates: Vec<Declared>,
    licenses: Vec<License>,
}

/// Selects the text of each dependency license used by the compiled packages.
///
/// # Errors
///
/// Rejects missing notices, ambiguous packages, and conflicting package sources.
pub fn dependency_licenses(packages: &BTreeMap<String, Package>, json: &str) -> Result<String> {
    let report: Report = serde_json::from_str(json)?;
    let mut catalog = BTreeMap::new();
    for declaration in report.crates {
        let item = declaration.package;
        let key = item.key();
        ensure!(
            catalog.insert(key.clone(), item.source).is_none(),
            "ambiguous package {key}"
        );
    }
    let mut missing: BTreeSet<_> = packages
        .values()
        .filter(|p| p.source.is_some())
        .map(Package::key)
        .collect();
    let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
    for license in report.licenses {
        ensure!(
            !license.id.is_empty()
                && license
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
                && !license.text.trim().is_empty()
                && !license.text.contains('\0')
                && !license.used_by.is_empty(),
            "invalid license in cargo-about output"
        );
        let group = groups.entry((license.id, license.text)).or_default();
        for usage in license.used_by {
            let key = usage.package.key();
            ensure!(
                catalog.get(&key) == Some(&usage.package.source),
                "unknown package {key}"
            );
            if let Some(compiled) = packages.get(&key)
                && compiled.source.is_some()
            {
                ensure!(
                    compiled.source == usage.package.source,
                    "wrong source for {key}"
                );
                missing.remove(&key);
                group.insert(key);
            }
        }
    }
    if let Some(package) = missing.first() {
        anyhow::bail!("missing notice for {package}");
    }
    let mut result = String::new();
    for ((id, text), users) in groups {
        if !users.is_empty() {
            writeln!(result, "{id}")?;
            for package in users {
                writeln!(result, "  {package}")?;
            }
            writeln!(result, "\n{text}\n")?;
        }
    }
    Ok(result)
}
