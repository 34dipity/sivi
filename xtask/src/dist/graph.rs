//! Cargo's target-specific tree supplies the active normal and build edges.

use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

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
