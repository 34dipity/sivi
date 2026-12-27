//! The all-target inventory can contain extra edges between two compiled packages.

use super::{Document, components::Component, verify_references};
use crate::dist::{Edges, Target};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const SPEC_VERSION: &str = "1.5";
const TARGET_PROPERTY: &str = "cdx:rustc:sbom:target:triple";

/// Serializes a build graph and its embedded assets.
///
/// # Errors
///
/// Rejects a missing component, an unknown asset owner, or a broken reference.
pub fn compose(
    target: Target,
    edges: &Edges,
    mut compiled: BTreeMap<String, Value>,
    mut assets: BTreeMap<&str, Vec<Value>>,
) -> Result<String> {
    let id = |key: &String| {
        compiled
            .get(key)
            .and_then(|item| item["bom-ref"].as_str())
            .with_context(|| format!("missing inventory component {key}"))
    };
    let mut files = Vec::new();
    let mut rows = Vec::new();
    for (key, children) in edges {
        let mut related = children.iter().map(id).collect::<Result<Vec<_>>>()?;
        let (name, _) = key.split_once('@').context("package key")?;
        let embedded = assets.remove(name).unwrap_or_default();
        for file in &embedded {
            let label = file["bom-ref"].as_str().context("file component")?;
            related.push(label);
            rows.push(json!({"ref":label,"dependsOn":[]}));
        }
        rows.push(json!({"ref":id(key)?,"dependsOn":related}));
        files.extend(embedded);
    }
    ensure!(assets.is_empty(), "unknown package for embedded assets");
    let mut roots = edges.keys().filter(|key| {
        key.split_once('@')
            .is_some_and(|(name, _)| name == crate::dist::build::BINARY)
    });
    let root = roots.next().context("missing executable key")?;
    ensure!(roots.next().is_none(), "ambiguous executable");
    let executable = compiled.remove(root).context("missing executable")?;
    let components: Vec<_> = compiled.into_values().chain(files).collect();
    let report = json!({
        "bomFormat":"CycloneDX","specVersion":SPEC_VERSION,"version":1,
        "metadata":{
            "component":executable,
            "properties":[{"name":TARGET_PROPERTY,"value":target.triple()}]
        },
        "components":components,"dependencies":rows
    });
    let document = serde_json::to_string_pretty(&report)?;
    verify_references(&document)?;
    Ok(document)
}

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

#[cfg(test)]
mod tests {
    use super::compose;
    use crate::dist::{Target, dependency_tree};
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    #[test]
    fn inventory_edges_follow_the_build_and_attach_files_to_the_embedding_package() {
        let edges = dependency_tree("sivi@1", "0|sivi v1\n1|text v1\n1|other v2").unwrap();
        let packages = edges
            .keys()
            .map(|key| (key.clone(), json!({"bom-ref":format!("workspace:{key}")})))
            .collect::<BTreeMap<_, _>>();
        let files = BTreeMap::from([("text", vec![json!({"bom-ref":"asset:font"})])]);
        let make = |entries, assets| compose(Target::MacArm, &edges, entries, assets);
        let output = make(packages.clone(), files.clone()).unwrap();
        let report: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(
            report["metadata"]["component"]["bom-ref"],
            "workspace:sivi@1"
        );
        assert_eq!(
            report["metadata"]["properties"][0]["value"],
            "aarch64-apple-darwin"
        );
        assert_eq!(report["components"].as_array().unwrap().len(), 3);
        let rows = report["dependencies"].as_array().unwrap();
        assert!(rows.contains(&json!({"ref":"workspace:text@1","dependsOn":["asset:font"]})));
        assert!(rows.contains(&json!({"ref":"workspace:other@2","dependsOn":[]})));
        make(packages.clone(), BTreeMap::from([("absent", vec![])])).unwrap_err();
        let mut missing = packages;
        missing.remove("other@2");
        make(missing, files).unwrap_err();
    }
}
