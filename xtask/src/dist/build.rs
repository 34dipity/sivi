//! Cargo reports every compilation unit, including cached outputs.

use super::Target;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

pub(super) const BINARY: &str = "sivi";
const PROFILE: &str = "release";
const WINDOWS_BINARY: &str = "sivi.exe";

impl Target {
    #[must_use]
    pub const fn executable_name(self) -> &'static str {
        match self {
            Self::WindowsX64 => WINDOWS_BINARY,
            Self::MacArm | Self::LinuxX64 | Self::LinuxArm => BINARY,
        }
    }
}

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

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Role {
    Host,
    Target,
    ProceduralMacro,
    BuildScript,
}

type Roles = BTreeMap<String, BTreeSet<Role>>;

fn below(directory: &Path, file: &Path) -> bool {
    file != directory
        && file.starts_with(directory)
        && !file.components().any(|part| part == Component::ParentDir)
}

fn roles(path: &Path, artifacts: Vec<Artifact>) -> Result<Roles> {
    let target = path.parent().context("target profile")?;
    let root = target
        .parent()
        .and_then(Path::parent)
        .context("build root")?;
    let host = root.join(PROFILE);
    let mut result = Roles::new();
    for artifact in artifacts {
        let files = &artifact.filenames;
        ensure!(!files.is_empty(), "missing Cargo output");
        let host_only = files.iter().all(|file| below(&host, file));
        let role = match artifact.target.kind.as_slice() {
            [kind] if kind == "proc-macro" => Role::ProceduralMacro,
            [kind] if kind == "custom-build" => Role::BuildScript,
            _ if host_only => Role::Host,
            _ => Role::Target,
        };
        ensure!(
            host_only || (role == Role::Target && files.iter().all(|file| below(target, file))),
            "unexpected artifact location for {}",
            artifact.package_id
        );
        result.entry(artifact.package_id).or_default().insert(role);
    }
    Ok(result)
}

#[derive(Debug)]
pub struct Products {
    id: String,
    path: PathBuf,
    units: Roles,
}

impl Products {
    #[must_use]
    pub fn executable(&self) -> (&str, &Path) {
        (&self.id, &self.path)
    }

    #[must_use]
    pub const fn roles(&self) -> &Roles {
        &self.units
    }

    /// Selects the reported release executable for the requested target.
    ///
    /// # Errors
    ///
    /// Rejects an output from another profile or target.
    pub fn for_target(&self, target: Target) -> Result<&Path> {
        let expected = Path::new(target.triple())
            .join(PROFILE)
            .join(target.executable_name());
        ensure!(
            self.path.ends_with(&expected),
            "expected a release executable at {}",
            expected.display()
        );
        Ok(&self.path)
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
    let mut artifacts = Vec::new();
    for line in messages.lines() {
        ensure!(!finished, "message after build completion");
        match serde_json::from_str(line).context("read a Cargo build message")? {
            Event::CompilerArtifact(mut artifact) => {
                let Some(path) = artifact.executable.take() else {
                    artifacts.push(artifact);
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
                binary = Some((artifact.package_id.clone(), path));
                artifacts.push(artifact);
            }
            Event::BuildFinished { success } => {
                ensure!(success, "build failed");
                finished = true;
            }
            Event::CompilerMessage | Event::BuildScriptExecuted => {}
        }
    }
    ensure!(finished, "incomplete build");
    let (id, path) = binary.context("missing sivi executable")?;
    let units = roles(&path, artifacts)?;
    Ok(Products { id, path, units })
}
