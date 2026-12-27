//! A complete inventory describes dependencies even for components with no children.

mod components;

use anyhow::{Result, ensure};
pub use components::verify_checksums;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
struct Document<T> {
    metadata: Metadata<T>,
    components: Vec<T>,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Metadata<T> {
    component: T,
}

#[derive(Deserialize)]
struct Member {
    #[serde(rename = "bom-ref")]
    id: String,
}

#[derive(Deserialize)]
struct Dependency {
    #[serde(rename = "ref")]
    parent: String,
    #[serde(default, rename = "dependsOn")]
    children: Vec<String>,
}

/// Checks the references in an inventory for one executable.
///
/// # Errors
///
/// Rejects duplicate, missing, or unreachable components and dependency entries.
pub fn verify_references(document: &str) -> Result<()> {
    let report: Document<Member> = serde_json::from_str(document)?;
    let root = &report.metadata.component.id;
    let mut ids = BTreeSet::from([root]);
    for member in &report.components {
        ensure!(ids.insert(&member.id), "duplicate inventory component");
    }
    ensure!(
        ids.iter().all(|id| !id.is_empty()),
        "empty inventory reference"
    );
    let mut edges = BTreeMap::new();
    for row in &report.dependencies {
        let children = &row.children;
        ensure!(
            children.iter().collect::<BTreeSet<_>>().len() == children.len()
                && children.iter().all(|child| ids.contains(child)),
            "invalid inventory dependency"
        );
        ensure!(
            ids.contains(&row.parent) && edges.insert(&row.parent, children).is_none(),
            "invalid inventory component"
        );
    }
    ensure!(edges.len() == ids.len(), "incomplete inventory graph");

    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        if let Some(children) = edges.remove(id) {
            pending.extend(children);
        }
    }
    ensure!(edges.is_empty(), "unreachable inventory component");
    Ok(())
}
