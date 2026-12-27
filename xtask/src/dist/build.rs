//! Cargo reports every compilation unit, including cached outputs.

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::path::{Path, PathBuf};

const BINARY: &str = "sivi";

#[derive(Debug, Deserialize)]
struct CargoTarget {
    kind: Vec<String>,
    name: String,
}

#[derive(Debug, Deserialize)]
struct Artifact {
    package_id: String,
    target: CargoTarget,
    executable: Option<PathBuf>,
    filenames: Vec<PathBuf>,
}

#[derive(Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
enum Event {
    CompilerArtifact(Artifact),
    BuildFinished { success: bool },
    CompilerMessage,
    BuildScriptExecuted,
}

#[derive(Debug)]
pub struct Products {
    id: String,
    path: PathBuf,
}

impl Products {
    #[must_use]
    pub fn executable(&self) -> (&str, &Path) {
        (&self.id, &self.path)
    }
}

/// Identifies the executable from Cargo's JSON messages.
///
/// # Errors
///
/// Rejects invalid messages, an incomplete build, or an ambiguous binary.
pub fn products(messages: &str) -> Result<Products> {
    let mut finished = false;
    let mut binary = None;
    for line in messages.lines() {
        ensure!(!finished, "message after build completion");
        match serde_json::from_str(line).context("read a Cargo build message")? {
            Event::CompilerArtifact(artifact) => {
                let Some(path) = artifact.executable else {
                    continue;
                };
                ensure!(binary.is_none(), "multiple executables");
                ensure!(
                    artifact.target.kind == ["bin"]
                        && artifact.target.name == BINARY
                        && artifact.filenames.contains(&path),
                    "unexpected executable {}",
                    path.display()
                );
                binary = Some(Products {
                    id: artifact.package_id,
                    path,
                });
            }
            Event::BuildFinished { success } => {
                ensure!(success, "build failed");
                finished = true;
            }
            Event::CompilerMessage | Event::BuildScriptExecuted => {}
        }
    }
    ensure!(finished, "incomplete build");
    binary.context("missing sivi executable")
}
