//! Cargo's target-specific tree supplies the active normal and build edges.

use super::build::{BINARY, Products, Role};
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

    fn has_target(&self, kind: &str) -> bool {
        self.targets.iter().any(|target| target.kind == [kind])
    }

    fn matches(&self, roles: &BTreeSet<Role>, binary: &str) -> bool {
        let compiled = roles.iter().any(|role| *role != Role::BuildScript);
        let executable =
            self.id != binary || (self.has_target("bin") && roles.contains(&Role::Target));
        compiled
            && executable
            && self.has_target("custom-build") == roles.contains(&Role::BuildScript)
            && self.has_target("proc-macro") == roles.contains(&Role::ProceduralMacro)
    }
}

/// Associates each tree label with one opaque package ID from Cargo metadata.
///
/// # Errors
///
/// Rejects incomplete metadata and ambiguous package identities.
fn catalog(metadata: &str) -> Result<BTreeMap<String, Package>> {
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

#[derive(Deserialize)]
struct Resolution {
    resolve: Nodes,
}

#[derive(Deserialize)]
struct Nodes {
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    pkg: String,
    dep_kinds: Vec<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    kind: Option<String>,
}

fn active(deps: &[Dependency], child: &Package, parent: &Package) -> Result<bool> {
    let mut build = false;
    for usage in deps
        .iter()
        .filter(|dep| dep.pkg == child.id)
        .flat_map(|dep| &dep.dep_kinds)
    {
        match usage.kind.as_deref() {
            None => return Ok(true),
            Some("build") => build = true,
            Some("dev") => {}
            Some(kind) => anyhow::bail!("unknown dependency kind {kind}"),
        }
    }
    ensure!(build, "unknown edge from {} to {}", parent.id, child.id);
    Ok(parent.has_target("custom-build"))
}

/// Cargo can report a build dependency even when the package disables its build script.
///
/// # Errors
///
/// Rejects a tree edge missing from Cargo's resolution.
fn active_edges(
    source: &str,
    packages: &BTreeMap<String, Package>,
    mut tree: Edges,
) -> Result<Edges> {
    let resolution: Resolution = serde_json::from_str(source).context("read Cargo resolution")?;
    let mut nodes = BTreeMap::new();
    for node in resolution.resolve.nodes {
        ensure!(
            nodes.insert(node.id, node.deps).is_none(),
            "duplicate resolution"
        );
    }
    let lookup = |key: &str| packages.get(key).with_context(|| format!("missing {key}"));
    for (key, children) in &mut tree {
        let parent = lookup(key)?;
        let deps = nodes
            .get(&parent.id)
            .with_context(|| format!("unresolved {key}"))?;
        for child in std::mem::take(children) {
            if active(deps, lookup(&child)?, parent)? {
                children.insert(child);
            }
        }
    }
    Ok(tree)
}

/// Packages and edges reachable from the executable, checked against the build.
#[derive(Debug)]
pub struct Build {
    products: Products,
    packages: BTreeMap<String, Package>,
    edges: Edges,
}

impl Build {
    #[must_use]
    pub const fn products(&self) -> &Products {
        &self.products
    }

    #[must_use]
    pub const fn packages(&self) -> &BTreeMap<String, Package> {
        &self.packages
    }

    #[must_use]
    pub const fn edges(&self) -> &Edges {
        &self.edges
    }
}

/// Matches the entire active tree to the packages that Cargo compiled.
///
/// # Errors
///
/// Rejects an unknown executable or a discrepancy between the three Cargo reports.
pub fn reconcile(products: Products, source: &str, tree: &str) -> Result<Build> {
    let mut packages = catalog(source)?;
    let (id, _) = products.executable();
    let root = packages
        .values()
        .find(|package| package.id == id && package.name == BINARY && package.source.is_none())
        .context("unrecognized executable package")?
        .key();
    let mut active = active_edges(source, &packages, dependency_tree(&root, tree)?)?;
    let mut edges = Edges::new();
    let mut pending = vec![root];
    while let Some(key) = pending.pop() {
        if let Some(children) = active.remove(&key) {
            pending.extend(children.iter().cloned());
            edges.insert(key, children);
        }
    }
    packages.retain(|key, _| edges.contains_key(key));
    let units = products.roles();
    for package in packages.values() {
        let roles = units
            .get(&package.id)
            .with_context(|| format!("missing artifact for {}", package.id))?;
        ensure!(
            package.matches(roles, id),
            "Cargo target mismatch for {}",
            package.id
        );
    }
    ensure!(
        units.len() == packages.len(),
        "unexpected compiled packages"
    );
    Ok(Build {
        products,
        packages,
        edges,
    })
}

#[cfg(test)]
mod tests {
    use super::catalog;
    use serde_json::json;

    #[test]
    fn an_artifact_must_match_the_package_target_kind() {
        let location = "target/test/release/sivi";
        let binary = json!({
            "reason": "compiler-artifact", "package_id": "app",
            "target": {"kind": ["bin"], "name": "sivi"},
            "executable": location, "filenames": [location]
        });
        let done = r#"{"reason":"build-finished","success":true}"#;
        let report = format!("{binary}\n{done}");
        let check = |kind| {
            let source = json!({
                "packages": [{
                    "id":"app", "name":"sivi", "version":"1",
                    "manifest_path":"Cargo.toml", "targets":[{"kind":[kind]}]
                }],
                "resolve":{"nodes":[{"id":"app","deps":[]}]}
            });
            let built = crate::dist::products(&report).unwrap();
            super::reconcile(built, &source.to_string(), "0|sivi v1")
        };
        check("bin").unwrap();
        for kind in ["proc-macro", "lib", "custom-build"] {
            let result = check(kind);
            assert!(matches!(result, Err(e) if e.to_string().contains("target mismatch")));
        }
    }

    #[test]
    fn the_tree_must_match_the_compiled_package_ids() {
        let output = "target/test/release/sivi";
        let binary = json!({
            "reason": "compiler-artifact", "package_id": "binary",
            "target": {"kind": ["bin"], "name": "sivi"},
            "executable": output, "filenames": [output]
        });
        let log = format!(
            "{binary}\n{}",
            json!({"reason":"build-finished","success":true})
        );
        let check = |id, tree| {
            let metadata = json!({
                "packages": [
                    {"name":"sivi","id":id,"version":"1","manifest_path":"Cargo.toml","targets":[{"kind":["bin"]}]},
                    {"name":"extra","id":"extra","version":"1","manifest_path":"other","targets":[{"kind":["lib"]}]}
                ],
                "resolve":{"nodes":[
                    {"id":id,"deps":[{"pkg":"extra","dep_kinds":[{"kind":null}]}]},
                    {"id":"extra","deps":[]}
                ]}
            });
            let products = crate::dist::products(&log).unwrap();
            super::reconcile(products, &metadata.to_string(), tree)
        };
        check("binary", "0|sivi v1").unwrap();
        check("other", "0|sivi v1").unwrap_err();
        check("binary", "0|sivi v1\n1|extra v1").unwrap_err();
        check("binary", "0|sivi v1\n1|unknown v1").unwrap_err();
    }

    #[test]
    fn a_build_dependency_needs_an_active_build_script() {
        let packages = |first_kind| {
            let entry = |name, kind| {
                json!({
                    "name": name, "version": "1", "id": name,
                    "manifest_path": "Cargo.toml", "targets": [{"kind": [kind]}]
                })
            };
            let data = json!({"packages": [entry("a", first_kind), entry("b", "lib")]});
            catalog(&data.to_string()).unwrap()
        };
        let graph = super::dependency_tree("a@1", "0|a v1\n1|b v1").unwrap();
        let resolve = |kind, child, parent_kind| {
            let edge = json!({"pkg": child, "dep_kinds": [{"kind": kind}]});
            let nodes = json!([{"id":"a","deps":[edge]}, {"id":"b","deps":[]}]);
            let input = json!({"resolve":{"nodes":nodes}}).to_string();
            super::active_edges(&input, &packages(parent_kind), graph.clone())
        };
        let build = Some("build");
        let dormant = resolve(build, "b", "lib").unwrap();
        assert!(dormant.values().all(std::collections::BTreeSet::is_empty));
        assert_eq!(resolve(build, "b", "custom-build").unwrap(), graph);
        assert_eq!(resolve(None, "b", "lib").unwrap(), graph);
        resolve(None, "unknown", "lib").unwrap_err();
    }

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
