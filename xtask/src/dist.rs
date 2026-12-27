//! Inputs to the native archive checks.

mod archive;
mod assets;
mod build;
mod graph;
mod inventory;
mod notices;

use crate::{
    fs,
    tool::{self, Tool},
};
use anyhow::{Context, Result};
pub use assets::{asset_components, licenses};
use build::BINARY;
pub use build::{Products, Role, products};
pub use graph::{Build, Edges, Package, dependency_tree, reconcile};
pub use inventory::{
    archive_inventory, validate_schema, verify_checksums, verify_inventory_target,
    verify_references,
};
pub use notices::{dependency_licenses, source_notices, third_party_notices};
use std::{fmt, path::Path};

pub use archive::{
    archive_files, check_executable, compare_archives, destination, encode, fixture_digest,
    member_mode, read_fixture_digest, unpack, verify_elf, verify_embedded, verify_linkage,
    write_outputs,
};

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

    /// Chooses the archive that the build host can test locally.
    ///
    /// # Errors
    ///
    /// Rejects a host without a corresponding native archive.
    pub fn for_host(os: &str, architecture: &str) -> Result<Self> {
        match (os, architecture) {
            ("macos", "aarch64") => Ok(Self::MacArm),
            ("linux", "x86_64") => Ok(Self::LinuxX64),
            ("linux", "aarch64") => Ok(Self::LinuxArm),
            ("windows", "x86_64") => Ok(Self::WindowsX64),
            _ => anyhow::bail!("unsupported archive host {os}/{architecture}"),
        }
    }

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

const OUTPUT: &str = "target/archive-build";

fn compile(root: &Path, triple: &str) -> Result<Build> {
    let output = root.join(OUTPUT);
    let cargo = |args: &[&str]| {
        let mut command = Tool::Cargo.command(root);
        command
            .env("CARGO_TARGET_DIR", &output)
            .env("CARGO_BUILD_BUILD_DIR", &output);
        tool::capture(command.args(args), &format!("cargo {}", args.join(" ")))
    };
    let source = cargo(&["metadata", "--locked", "--format-version", "1"])?;
    let reports = cargo(&[
        "build",
        "--frozen",
        "--release",
        "--package",
        BINARY,
        "--bin",
        BINARY,
        "--target",
        triple,
        "--message-format=json-render-diagnostics",
    ])?;
    let built = products(&reports)?;
    let tree = cargo(&[
        "tree",
        "--frozen",
        "--package",
        BINARY,
        "--target",
        triple,
        "--edges",
        "normal,build",
        "--prefix",
        "depth",
        "--format",
        "|{p}",
    ])?;
    reconcile(built, &source, &tree)
}

/// Builds the selected executable with the locked workspace dependencies.
///
/// # Errors
///
/// Reports a failed command or a discrepancy among Cargo's outputs.
pub fn build(root: &Path, target: Target) -> Result<Build> {
    let checked = compile(root, target.triple())?;
    let binary = checked.products().for_target(target)?;
    anyhow::ensure!(fs::is_file(binary)?, "missing {}", binary.display());
    Ok(checked)
}

/// Builds the native archive and checks its contents and extracted compiler.
///
/// # Errors
///
/// Reports a build, packaging, extraction, or verification failure.
pub fn run(root: &Path) -> Result<()> {
    let target = Target::for_host(std::env::consts::OS, std::env::consts::ARCH)?;
    let output = destination(root, target)?;
    let compiled = build(root, target)?;
    let executable = compiled.products().for_target(target)?;
    anyhow::ensure!(
        fs::entry_kind(executable)? == fs::Kind::File,
        "expected a regular executable"
    );
    let inventory = archive_inventory(root, &compiled, target)?;
    let files = archive_files(
        target,
        fs::read(executable)?,
        licenses(root)?,
        third_party_notices(root, &compiled)?,
    )?;
    let archive = encode(target, &files)?;
    let extracted = unpack(target, &archive, &files)?;
    drop(files);
    let path = extracted.path().join(target.executable_name());
    verify_embedded(root, &fs::read(&path)?, &inventory)?;
    verify_linkage(target, &path)?;
    let digest = check_executable(root, &path)?;
    write_outputs(&output, target, (&archive, &inventory), &digest)
}

#[cfg(test)]
mod tests {
    use super::{Role, compile};
    use crate::{fs, tool};
    use std::collections::BTreeSet;

    #[test]
    fn a_real_build_retains_dual_roles_and_omits_inactive_edges() {
        let checkout = tempfile::tempdir().unwrap();
        let root = checkout.path();
        let write = |name: &str, text: &str| fs::write(&root.join(name), text.as_bytes()).unwrap();
        let manifest = |name: &str, rest: &str| {
            format!("[package]\nname='{name}'\nversion='0.0.0'\nedition='2024'\n{rest}\n")
        };
        let common = "common={path='common'}";
        let deps = format!(
            "[workspace]\n[dependencies]\n{common}\nhelper={{path='helper'}}\n[build-dependencies]\n{common}"
        );
        write("Cargo.toml", &manifest("sivi", &deps));
        write("src/main.rs", "fn main() {}");
        write("build.rs", "fn main() {}");
        write("common/Cargo.toml", &manifest("common", ""));
        write("common/src/lib.rs", "");
        let host = "build=false\n[lib]\nproc-macro=true\n[build-dependencies]\ninactive={path='../inactive'}";
        write("helper/Cargo.toml", &manifest("helper", host));
        write("helper/src/lib.rs", "");
        write("inactive/Cargo.toml", &manifest("inactive", ""));
        write("inactive/src/lib.rs", "compile_error!(\"inactive\");");
        let mut cargo = tool::Tool::Cargo.command(root);
        tool::succeed(
            cargo.args(["generate-lockfile", "--offline"]),
            "lock fixture",
        )
        .unwrap();
        let build = compile(root, "host-tuple").unwrap();
        let roles = |key: &str| {
            let package = build.packages().get(key).unwrap();
            build.products().roles().get(&package.id).unwrap()
        };
        assert_eq!(
            roles("common@0.0.0"),
            &BTreeSet::from([Role::Host, Role::Target])
        );
        assert_eq!(
            roles("helper@0.0.0"),
            &BTreeSet::from([Role::ProceduralMacro])
        );
        assert_eq!(
            roles("sivi@0.0.0"),
            &BTreeSet::from([Role::BuildScript, Role::Target])
        );
        assert_eq!(build.packages().len(), 3);
        assert_eq!(build.edges().len(), 3);
    }
}
