//! Notices for the packages compiled to produce one archive.

mod about;
mod legal_files;

use super::{Build, Package};
use crate::fs;
pub use about::dependency_licenses;
use about::resolved_licenses;
use anyhow::{Context, Result, ensure};
pub use legal_files::source_notices;
use std::{collections::BTreeMap, fmt::Write, path::Path};

const SYNTAX_PACKAGE: &str = "two-face";
const SYNTAX_README: &str = "README.md";
const BAT_NOTICE: &str = "\n### `bat`'s NOTICE";

fn bat_notice(directory: &Path) -> Result<String> {
    let readme = fs::read_to_string(&directory.join(SYNTAX_README))?;
    let (_, notice) = readme
        .split_once(BAT_NOTICE)
        .context("missing bat notice")?;
    ensure!(
        (notice.starts_with('\n') || notice.starts_with("\r\n"))
            && !notice.trim().is_empty()
            && !notice.contains("\n##")
            && !notice.contains('\0'),
        "invalid bat notice"
    );
    Ok(notice.to_owned())
}

fn write_files(output: &mut String, packages: &BTreeMap<String, Package>) -> Result<()> {
    for (key, package) in packages {
        if package.source.is_some() {
            let manifest = &package.manifest_path;
            ensure!(
                fs::entry_kind(manifest)? == fs::Kind::File,
                "missing manifest for {key}"
            );
            let directory = manifest.parent().context("package directory")?;
            for (name, text) in source_notices(directory)? {
                writeln!(output, "{key} / {name}\n\n{text}\n")?;
            }
            if package.name == SYNTAX_PACKAGE {
                writeln!(output, "{key} / bat NOTICE{}\n", bat_notice(directory)?)?;
            }
        }
    }
    Ok(())
}

/// Combines the resolved licenses with each dependency's own notice files.
///
/// # Errors
///
/// Reports an incomplete license set or an unreadable source file.
pub fn third_party_notices(root: &Path, build: &Build) -> Result<String> {
    let resolved = resolved_licenses(root, build)?;
    let mut output =
        format!("Dependency licenses\n\n{resolved}Notices from dependency sources\n\n");
    write_files(&mut output, build.packages())?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::write_files;
    use crate::{dist::Package, fs};
    use std::collections::BTreeMap;

    #[test]
    fn syntax_sources_include_the_bat_notice() {
        let checkout = tempfile::tempdir().unwrap();
        let root = checkout.path();
        let manifest = root.join("Cargo.toml");
        fs::write(&manifest, b"").unwrap();
        let package: Package = serde_json::from_value(serde_json::json!({
            "id":"syntax", "name":"two-face", "version":"0.4.5", "source":"registry",
            "manifest_path":manifest, "targets":[{"kind":["lib"]}]
        }))
        .unwrap();
        let packages = BTreeMap::from([(package.key(), package)]);
        let readme = root.join("README.md");
        let credit = "Copyright (c) bat-developers\r\nLicense terms\r\n";
        let heading = "### `bat`'s NOTICE";
        fs::write(
            &readme,
            format!("Overview\r\n{heading}\r\n\r\n{credit}").as_bytes(),
        )
        .unwrap();
        let mut output = String::new();
        write_files(&mut output, &packages).unwrap();
        assert!(output.contains(credit));
        assert!(!output.contains("Overview"));
        for missing in ["No notice".to_owned(), format!("Overview\n{heading}\n\n")] {
            fs::write(&readme, missing.as_bytes()).unwrap();
            write_files(&mut output, &packages).unwrap_err();
        }
    }

    #[test]
    fn dependency_files_keep_their_origins_without_machine_paths() {
        let checkout = tempfile::tempdir().unwrap();
        let root = checkout.path();
        let mut packages = BTreeMap::new();
        for (name, source) in [
            ("a", Some("registry")),
            ("b", Some("registry")),
            ("app", None),
        ] {
            let directory = root.join(name);
            let manifest = directory.join("Cargo.toml");
            fs::write(&manifest, b"").unwrap();
            fs::write(&directory.join("icc/NOTICE"), b"credit\r\n").unwrap();
            let package: Package = serde_json::from_value(serde_json::json!({
                "id":name, "name":name, "version":"2", "source":source,
                "manifest_path":manifest, "targets":[{"kind":["lib"]}]
            }))
            .unwrap();
            packages.insert(package.key(), package);
        }
        let mut result = String::new();
        write_files(&mut result, &packages).unwrap();
        assert_eq!(result.matches("credit\r\n").count(), 2);
        for label in ["a@2", "b@2", "icc/NOTICE"] {
            assert!(result.contains(label));
        }
        assert!(!result.contains("app@2"));
        assert!(!result.contains(root.to_str().unwrap()));
    }
}
