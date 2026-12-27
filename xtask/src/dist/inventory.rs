//! A complete inventory describes dependencies even for components with no children.

mod components;
mod graph;

use anyhow::{Result, ensure};
pub use components::{package_component, verify_checksums};
pub use graph::{compose, verify_dependencies};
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

#[cfg(test)]
mod tests {
    use super::verify_dependencies;
    use crate::dist::dependency_tree;
    use serde_json::json;

    #[test]
    fn compiled_dependencies_are_a_subset_of_the_all_target_inventory() {
        let graph = dependency_tree("sivi@1", "0|sivi v1\n1|first v2\n1|second v3").unwrap();
        let document = json!({
            "metadata":{"component":{"name":"sivi", "version":"1", "bom-ref":"root"}},
            "components":[
                {"name":"first","version":"2","bom-ref":"a"},
                {"name":"second","version":"3","bom-ref":"b"}
            ],
            "dependencies":[
                {"ref":"root","dependsOn":["a","b"]},
                {"ref":"a","dependsOn":["b"]},
                {"ref":"b"}
            ]
        });
        verify_dependencies(&document.to_string(), &graph).unwrap();
        let mut missing = document.clone();
        missing["dependencies"][0]["dependsOn"] = json!(["a"]);
        let result = verify_dependencies(&missing.to_string(), &graph);
        assert!(matches!(result, Err(e) if e.to_string().contains("sivi@1")));
        let mut wrong = document;
        wrong["components"][1]["version"] = json!("4");
        verify_dependencies(&wrong.to_string(), &graph).unwrap_err();
    }
}
