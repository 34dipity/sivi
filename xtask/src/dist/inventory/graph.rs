//! The all-target inventory can contain extra edges between two compiled packages.

use super::{Document, components::Component, verify_references};
use crate::dist::Edges;
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

/// Checks each compiled edge against the all-target inventory.
///
/// # Errors
///
/// Rejects missing edges and ambiguous or missing packages.
pub fn verify_dependencies(document: &str, compiled: &Edges) -> Result<()> {
    verify_references(document)?;
    let report: Document<Component> = serde_json::from_str(document)?;
    let mut names = BTreeMap::new();
    let mut keys = BTreeSet::new();
    for component in std::iter::once(report.metadata.component).chain(report.components) {
        let key = format!("{}@{}", component.name, component.version);
        ensure!(keys.insert(key.clone()), "duplicate component {key}");
        names.insert(component.id, key);
    }
    let name = |id: &String| {
        names
            .get(id)
            .with_context(|| format!("unknown reference {id}"))
    };
    for row in report.dependencies {
        let parent = name(&row.parent)?;
        if let Some(expected) = compiled.get(parent) {
            let actual: BTreeSet<_> = row.children.iter().map(name).collect::<Result<_>>()?;
            ensure!(
                expected.iter().all(|child| actual.contains(child)),
                "missing dependency of {parent}"
            );
        }
    }
    for key in compiled.keys() {
        ensure!(keys.contains(key), "missing component {key}");
    }
    Ok(())
}
