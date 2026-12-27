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
struct Report {
    licenses: Vec<License>,
}

/// Selects the text of each dependency license used by the compiled packages.
///
/// # Errors
///
/// Rejects malformed input and conflicting package sources.
pub fn dependency_licenses(packages: &BTreeMap<String, Package>, json: &str) -> Result<String> {
    let report: Report = serde_json::from_str(json)?;
    let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
    for license in report.licenses {
        let group = groups.entry((license.id, license.text)).or_default();
        for usage in license.used_by {
            let key = usage.package.key();
            if let Some(compiled) = packages.get(&key)
                && compiled.source.is_some()
            {
                ensure!(
                    compiled.source == usage.package.source,
                    "wrong source for {key}"
                );
                group.insert(key);
            }
        }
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
