//! A complete inventory describes dependencies even for components with no children.

mod components;
mod generate;
mod graph;

use anyhow::{Context, Result, ensure};
use components::package_component;
pub use components::verify_checksums;
use generate::inventory_workspace;
pub use generate::validate_schema;
use graph::verify_dependencies;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Produces a validated software bill of materials for one compiled executable.
///
/// # Errors
///
/// Reports a different target, a missing asset, or an incomplete or invalid inventory.
pub fn archive_inventory(
    root: &Path,
    build: &super::Build,
    target: super::Target,
) -> Result<String> {
    build.products().for_target(target)?;
    let lockfile = crate::fs::read_to_string(&root.join(generate::LOCKFILE))?;
    let source = cargo_inventory(root)?;
    let packages = selected_packages(build, &source, &lockfile)?;
    let assets = super::asset_components(root)?;
    let document = graph::compose(target, build.edges(), packages, assets)?;
    validate_schema(&document)?;
    Ok(document)
}

/// Generates the Cargo inventory in a separate workspace.
///
/// # Errors
///
/// Refuses generation without the commit time or with a change to the lockfile.
fn cargo_inventory(root: &Path) -> Result<String> {
    let workspace = inventory_workspace(root)?;
    generate::report(root, workspace.path())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Generated {
    bom_format: String,
    spec_version: String,
    version: u32,
    metadata: Metadata<serde_json::Value>,
    components: Vec<serde_json::Value>,
}

/// Checks that the downloaded inventory identifies this compiler and target.
///
/// # Errors
///
/// Rejects a different target, compiler, or inventory format, or a broken reference.
pub fn verify_inventory_target(target: super::Target, document: &str) -> Result<()> {
    let report: Generated = serde_json::from_str(document)?;
    let app = &report.metadata.component;
    let version = env!("CARGO_PKG_VERSION");
    let expected = serde_json::json!({"name":graph::TARGET_PROPERTY, "value":target.triple()});
    ensure!(
        report.bom_format == "CycloneDX"
            && report.spec_version == graph::SPEC_VERSION
            && report.version == 1
            && report.metadata.properties == [expected]
            && app["name"] == super::BINARY
            && app["type"] == "application"
            && app["scope"] == "required"
            && app["version"] == version
            && app["bom-ref"] == format!("workspace:{}@{version}", super::BINARY),
        "unexpected inventory for {target}"
    );
    verify_references(document)
}

/// Selects the components that produced the executable and its build tools.
///
/// # Errors
///
/// Rejects the wrong format, a missing package or edge, and inconsistent package data.
fn selected_packages(
    build: &super::Build,
    document: &str,
    lockfile: &str,
) -> Result<BTreeMap<String, serde_json::Value>> {
    let report: Generated = serde_json::from_str(document)?;
    let app = &report.metadata.component;
    ensure!(
        report.bom_format == "CycloneDX"
            && report.spec_version == graph::SPEC_VERSION
            && report.version == 1
            && app["name"] == super::BINARY
            && app["type"] == "application",
        "unexpected Cargo inventory"
    );
    verify_checksums(document, lockfile)?;
    verify_dependencies(document, build.edges())?;
    let mut selected = BTreeMap::new();
    for entry in std::iter::once(app).chain(&report.components) {
        let name = entry["name"].as_str().context("package name")?;
        let version = entry["version"].as_str().context("package version")?;
        let key = format!("{name}@{version}");
        if let Some(package) = build.packages().get(&key) {
            let roles = build
                .products()
                .roles()
                .get(&package.id)
                .context("package role")?;
            ensure!(
                (entry == app) == (package.id == build.products().executable().0),
                "wrong inventory root"
            );
            selected.insert(key, package_component(package, entry, roles)?);
        }
    }
    ensure!(
        selected.len() == build.packages().len(),
        "incomplete component selection"
    );
    Ok(selected)
}

#[derive(Deserialize)]
struct Document<T> {
    metadata: Metadata<T>,
    components: Vec<T>,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Metadata<T> {
    component: T,
    #[serde(default)]
    properties: Vec<serde_json::Value>,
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
    fn the_generator_runs_in_an_isolated_copy_of_the_cargo_inputs() {
        use super::inventory_workspace;
        use crate::{fs, root};

        let source = root().unwrap();
        let staged = inventory_workspace(&source).unwrap();
        let copy = staged.path();
        for name in [
            "Cargo.toml",
            "Cargo.lock",
            ".cargo/config.toml",
            "crates/sivi/Cargo.toml",
            "crates/sivi/src/main.rs",
            "xtask/build.rs",
            "xtask/src/main.rs",
            "crates/sivi-core/src/lib.rs",
        ] {
            let original = fs::read(&source.join(name)).unwrap();
            assert_eq!(original, fs::read(&copy.join(name)).unwrap());
        }
        for absent in [
            ".git",
            "target",
            "xtask/tests",
            "fonts",
            "crates/sivi/src/build.rs",
        ] {
            assert_eq!(fs::kind(&copy.join(absent)).unwrap(), None);
        }
        let name = "crates/sivi/sivi_bin_all.cdx.json";
        fs::write(&copy.join(name), b"inventory").unwrap();
        let other = inventory_workspace(&source).unwrap();
        assert_eq!(fs::kind(&other.path().join(name)).unwrap(), None);
        let missing = tempfile::tempdir().unwrap();
        inventory_workspace(missing.path()).unwrap_err();
    }

    #[test]
    fn the_build_selects_only_compiled_components_from_the_cargo_report() {
        use super::selected_packages;
        use crate::dist::{products, reconcile};

        let path = "out/aarch64-apple-darwin/release/sivi";
        let message = json!({
            "reason":"compiler-artifact","package_id":"root","filenames":[path],
            "executable":path,"target":{"kind":["bin"],"name":"sivi"}
        });
        let done = r#"{"reason":"build-finished","success":true}"#;
        let compiled = products(&format!("{message}\n{done}")).unwrap();
        let metadata = json!({
            "packages":[{"id":"root","name":"sivi","version":"1","source":null,
                "manifest_path":"Cargo.toml","targets":[{"kind":["bin"]}]}],
            "resolve":{"nodes":[{"id":"root","deps":[]}]}
        });
        let build = reconcile(compiled, &metadata.to_string(), "0|sivi v1").unwrap();

        let other = super::archive_inventory(
            std::path::Path::new("."),
            &build,
            crate::dist::Target::WindowsX64,
        );
        assert!(matches!(other, Err(e) if e.to_string().contains("expected a release executable")));
        let lock = "[[package]]\nname='sivi'\nversion='1'\n[[package]]\nname='extra'\nversion='2'";
        let app = "path+file:///tmp/sivi#1";
        let extra = "path+file:///tmp/extra#2";
        let report = json!({
            "bomFormat":"CycloneDX","specVersion":"1.5","version":1,
            "metadata":{"component":{"name":"sivi","version":"1","bom-ref":app,
                "type":"application","licenses":[{"expression":"MIT"}]}},
            "components":[{"name":"extra","version":"2","bom-ref":extra}],
            "dependencies":[{"ref":app,"dependsOn":[extra]},{"ref":extra}]
        })
        .to_string();
        let result = selected_packages(&build, &report, lock).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result["sivi@1"]["bom-ref"], "workspace:sivi@1");
        for wrong in [
            report.replace("1.5", "1.6"),
            report.replace("application", "library"),
        ] {
            selected_packages(&build, &wrong, lock).unwrap_err();
        }
    }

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
