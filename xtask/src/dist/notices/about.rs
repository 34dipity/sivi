//! Use only the package labels, license identifiers, and original texts from cargo-about.

use super::super::{Build, Package, Target};
use crate::{fs, tool};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::path::Path;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

#[derive(Deserialize)]
struct Identity {
    name: String,
    version: String,
    source: Option<String>,
}

impl Identity {
    fn key(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }
}

#[derive(Deserialize)]
struct Use {
    #[serde(rename = "crate")]
    package: Identity,
}

#[derive(Deserialize)]
struct License {
    id: String,
    text: String,
    used_by: Vec<Use>,
}

#[derive(Deserialize)]
struct Declared {
    package: Identity,
}

#[derive(Deserialize)]
struct Report {
    crates: Vec<Declared>,
    licenses: Vec<License>,
}

/// Selects the text of each dependency license used by the compiled packages.
///
/// # Errors
///
/// Rejects missing notices, ambiguous packages, and conflicting package sources.
pub fn dependency_licenses(packages: &BTreeMap<String, Package>, json: &str) -> Result<String> {
    let report: Report = serde_json::from_str(json)?;
    let mut catalog = BTreeMap::new();
    for declaration in report.crates {
        let item = declaration.package;
        let key = item.key();
        ensure!(
            catalog.insert(key.clone(), item.source).is_none(),
            "ambiguous package {key}"
        );
    }
    let mut missing: BTreeSet<_> = packages
        .values()
        .filter(|p| p.source.is_some())
        .map(Package::key)
        .collect();
    let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
    for license in report.licenses {
        ensure!(
            !license.id.is_empty()
                && license
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
                && !license.text.trim().is_empty()
                && !license.text.contains('\0')
                && !license.used_by.is_empty(),
            "invalid license in cargo-about output"
        );
        let group = groups.entry((license.id, license.text)).or_default();
        for usage in license.used_by {
            let key = usage.package.key();
            ensure!(
                catalog.get(&key) == Some(&usage.package.source),
                "unknown package {key}"
            );
            if let Some(compiled) = packages.get(&key)
                && compiled.source.is_some()
            {
                ensure!(
                    compiled.source == usage.package.source,
                    "wrong source for {key}"
                );
                missing.remove(&key);
                group.insert(key);
            }
        }
    }
    if let Some(package) = missing.first() {
        anyhow::bail!("missing notice for {package}");
    }
    let mut result = String::new();
    for ((id, text), users) in groups {
        if !users.is_empty() {
            writeln!(result, "{id}")?;
            for package in users {
                writeln!(result, "  {package}")?;
            }
            writeln!(result, "\n{text}\n")?;
        }
    }
    Ok(result)
}

const POLICY: &str = "deny.toml";
const CONFIG: &str = "about.toml";
const REPORT: &str = "about.json";
const MANIFEST: &str = "crates/sivi/Cargo.toml";

#[derive(Deserialize)]
struct Policy {
    licenses: Licenses,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Licenses {
    allow: Vec<String>,
    confidence_threshold: f64,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "kebab-case")]
struct Config {
    accepted: Vec<String>,
    ignore_dev_dependencies: bool,
}

fn configured(root: &Path, config: &Path) -> Result<std::process::Command> {
    let policy: Policy = toml::from_str(&fs::read_to_string(&root.join(POLICY))?)?;
    let settings = Config {
        accepted: policy.licenses.allow,
        ignore_dev_dependencies: true,
    };
    fs::write(config, toml::to_string(&settings)?.as_bytes())?;
    let mut command = tool::Tool::Cargo.command(root);
    command
        .args([
            "about",
            "generate",
            "--frozen",
            "--fail",
            "--format",
            "json",
            "--threshold",
        ])
        .arg(policy.licenses.confidence_threshold.to_string())
        .args(["-m", MANIFEST, "-c"])
        .arg(config);
    for target in Target::ALL {
        command.arg("--target").arg(target.triple());
    }
    command
        .arg("--output-file")
        .arg(config.with_file_name(REPORT));
    Ok(command)
}

/// Generates the license text for one build using the repository's policy.
///
/// # Errors
///
/// Reports an unreadable policy, a failed generator, or an incomplete report.
pub(super) fn resolved_licenses(root: &Path, build: &Build) -> Result<String> {
    let directory = tempfile::tempdir()?;
    let mut command = configured(root, &directory.path().join(CONFIG))?;
    tool::succeed(&mut command, "cargo about")?;
    let source = fs::read_to_string(&directory.path().join(REPORT))?;
    dependency_licenses(build.packages(), &source)
}

#[cfg(test)]
mod tests {
    use super::configured;
    use crate::{dist::Target, fs};

    #[test]
    fn notice_generation_uses_the_existing_license_policy() {
        let checkout = tempfile::tempdir().unwrap();
        let root = checkout.path();
        let temporary = tempfile::tempdir().unwrap();
        let config = temporary.path().join("about.toml");
        let report = temporary.path().join("about.json");
        let policy = b"[licenses]\nallow=['Zlib','ISC']\nconfidence-threshold=0.75";
        fs::write(&root.join("deny.toml"), policy).unwrap();
        let command = configured(root, &config).unwrap();
        let actual: toml::Table = toml::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        let expected: toml::Table =
            toml::from_str("accepted=['Zlib','ISC']\nignore-dev-dependencies=true").unwrap();
        assert_eq!(actual, expected);
        let mut args = command.get_args().map(|arg| arg.to_str().unwrap());
        for arg in [
            "about",
            "generate",
            "--frozen",
            "--fail",
            "--format",
            "json",
            "--threshold",
            "0.75",
            "-m",
            "crates/sivi/Cargo.toml",
            "-c",
            config.to_str().unwrap(),
        ] {
            assert_eq!(args.next(), Some(arg));
        }
        for target in Target::ALL {
            assert_eq!(args.next(), Some("--target"));
            assert_eq!(args.next(), Some(target.triple()));
        }
        assert_eq!(args.next(), Some("--output-file"));
        assert_eq!(args.next(), report.to_str());
        assert_eq!(args.next(), None);
    }

    #[test]
    fn the_output_path_with_spaces_is_a_single_argument() {
        let checkout = tempfile::tempdir().unwrap();
        let root = checkout.path();
        let directory = root.join("temporary files");
        fs::create_dir_all(&directory).unwrap();
        let policy = b"[licenses]\nallow=['MIT']\nconfidence-threshold=0.9";
        fs::write(&root.join("deny.toml"), policy).unwrap();
        let command = configured(root, &directory.join("about.toml")).unwrap();
        let args: Vec<_> = command.get_args().collect();
        let report = directory.join("about.json");
        assert_eq!(args.last().copied(), Some(report.as_os_str()));
        assert_eq!(
            args.iter().filter(|arg| **arg == "--output-file").count(),
            1
        );
    }
}
