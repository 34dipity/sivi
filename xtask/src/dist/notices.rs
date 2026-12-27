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
const README: &str = "README.md";
const HIGHLIGHTING: &str = "src/highlighting/Readme.md";

fn readme_credit(directory: &Path, package: &str) -> Result<Option<String>> {
    let (file, heading, next) = match package {
        SYNTAX_PACKAGE => (README, "### `bat`'s NOTICE", None),
        "syntect" => (HIGHLIGHTING, "# Attribution", None),
        "finl_unicode" => (README, "## Unicode copyright notice", Some("\n## Support")),
        _ => return Ok(None),
    };
    let source = fs::read_to_string(&directory.join(file))?;
    let (prefix, rest) = source
        .split_once(heading)
        .with_context(|| format!("missing attribution in {package}/{file}"))?;
    let body = match next {
        Some(end) => {
            rest.split_once(end)
                .with_context(|| format!("missing end of attribution in {package}/{file}"))?
                .0
        }
        None => rest,
    };
    ensure!(
        (prefix.is_empty() || prefix.ends_with('\n'))
            && (body.starts_with('\n') || body.starts_with("\r\n"))
            && !body.trim().is_empty()
            && !body.contains("\n#")
            && !body.contains('\0'),
        "invalid attribution in {package}/{file}"
    );
    Ok(Some(format!("{file}\n\n{heading}{body}")))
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
            if let Some(credit) = readme_credit(directory, &package.name)? {
                writeln!(output, "{key} / {credit}\n")?;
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
    output.push_str(&syntax_licenses(build.packages())?);
    Ok(output)
}

fn syntax_licenses(packages: &BTreeMap<String, Package>) -> Result<String> {
    use two_face::acknowledgement::{listing, url};
    let mut sources = packages.values().filter(|p| p.name == SYNTAX_PACKAGE);
    let package = sources.next().context("missing syntax package")?;
    ensure!(
        sources.next().is_none()
            && package.source.is_some()
            && url().contains(&format!("/v{}/", package.version)),
        "ambiguous or mismatched syntax package"
    );
    let notices = listing();
    ensure!(
        !notices.for_syntaxes().is_empty(),
        "missing syntax licenses"
    );
    let mut output = format!("Syntax definitions from {}\n\n", package.key());
    for entry in notices.for_syntaxes() {
        let path = crate::portable(&entry.rel_path);
        ensure!(
            !entry.text.trim().is_empty()
                && !entry.text.contains('\0')
                && !path.contains(char::is_control)
                && !path.contains(':')
                && path.starts_with("syntaxes/")
                && path.split('/').all(|s| !matches!(s, "" | "." | "..")),
            "invalid syntax notice"
        );
        writeln!(output, "{path}\n\n{}\n", entry.text)?;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::write_files;
    use crate::{dist::Package, fs};
    use std::collections::BTreeMap;

    #[test]
    fn source_credits_keep_the_attribution_sections() {
        let checkout = tempfile::tempdir().unwrap();
        let root = checkout.path();
        for (name, file, heading, after) in [
            (
                "finl_unicode",
                "README.md",
                "## Unicode copyright notice",
                "\n## Support\nExcluded text",
            ),
            ("syntect", "src/highlighting/Readme.md", "# Attribution", ""),
        ] {
            let directory = root.join(name);
            let manifest = directory.join("Cargo.toml");
            fs::write(&manifest, b"").unwrap();
            let package: Package = serde_json::from_value(serde_json::json!({
                "id":name,"name":name,"version":"1","source":"registry",
                "manifest_path":manifest, "targets":[{"kind":["lib"]}]
            }))
            .unwrap();
            let packages = BTreeMap::from([(package.key(), package)]);
            let path = directory.join(file);
            let text = format!("{heading}\r\n\r\nCredit to {name}\r\n");
            fs::write(&path, format!("Introduction\n{text}{after}").as_bytes()).unwrap();
            let mut output = String::new();
            write_files(&mut output, &packages).unwrap();
            assert!(output.contains(&text));
            assert!(!output.contains("Introduction"));
            assert!(!output.contains("Excluded text"));
            fs::write(&path, b"Missing section").unwrap();
            write_files(&mut output, &packages).unwrap_err();
        }
    }

    #[test]
    fn embedded_syntaxes_keep_each_license_for_the_compiled_version() {
        use super::syntax_licenses;
        use two_face::acknowledgement::{listing, url};

        let version = url()
            .split('/')
            .find_map(|word| word.strip_prefix('v'))
            .unwrap();
        let package = |number: &str| {
            serde_json::from_value::<Package>(serde_json::json!({
                "id":"syntax", "name":"two-face", "version":number, "source":"registry",
                "manifest_path":"Cargo.toml", "targets":[{"kind":["lib"]}]
            }))
            .unwrap()
        };
        let compiled = package(version);
        let mut packages = BTreeMap::from([(compiled.key(), compiled)]);
        let output = syntax_licenses(&packages).unwrap();
        let notices = listing();
        assert_ne!(notices.for_syntaxes(), []);
        for license in notices.for_syntaxes() {
            let expected = format!(
                "{}\n\n{}\n\n",
                crate::portable(&license.rel_path),
                license.text
            );
            assert!(output.contains(&expected));
        }

        let wrong = package("0.0.0");
        packages.insert(wrong.key(), wrong);
        syntax_licenses(&packages).unwrap_err();
        packages.remove(&format!("two-face@{version}"));
        syntax_licenses(&packages).unwrap_err();
        syntax_licenses(&BTreeMap::new()).unwrap_err();
    }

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
