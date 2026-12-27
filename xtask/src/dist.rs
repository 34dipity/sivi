//! Inputs to the native archive checks.

mod build;
mod graph;

use anyhow::{Context, Result};
pub use build::{Products, Role, products};
pub use graph::{Edges, Package, active_edges, catalog, dependency_tree};
use std::fmt;

/// A platform covered by the archive checks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    MacArm,
    LinuxX64,
    LinuxArm,
    WindowsX64,
}

impl Target {
    pub const ALL: [Self; 4] = [
        Self::MacArm,
        Self::LinuxX64,
        Self::LinuxArm,
        Self::WindowsX64,
    ];

    #[must_use]
    pub const fn triple(self) -> &'static str {
        match self {
            Self::MacArm => "aarch64-apple-darwin",
            Self::LinuxX64 => "x86_64-unknown-linux-musl",
            Self::LinuxArm => "aarch64-unknown-linux-musl",
            Self::WindowsX64 => "x86_64-pc-windows-msvc",
        }
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.triple())
    }
}

/// Selects a native archive target by its Rust target triple.
///
/// # Errors
///
/// Rejects every target without an archive check.
pub fn target(triple: &str) -> Result<Target> {
    Target::ALL
        .into_iter()
        .find(|target| target.triple() == triple)
        .with_context(|| format!("unsupported archive target {triple:?}"))
}
