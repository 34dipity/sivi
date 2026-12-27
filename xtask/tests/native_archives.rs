//! Each native archive belongs to one target in a single comparison.

use serde_json::{Value, json};
use xtask::dist::Target;

fn inventory(target: Target) -> Value {
    let version = env!("CARGO_PKG_VERSION");
    let id = format!("workspace:sivi@{version}");
    json!({
        "bomFormat":"CycloneDX",
        "specVersion":"1.5",
        "version":1,
        "metadata":{
            "component":{"name":"sivi","type":"application","version":version,"bom-ref":id,"scope":"required"},
            "properties":[{"name":"cdx:rustc:sbom:target:triple","value":target.triple()}]
        },
        "components":[],
        "dependencies":[{"ref":id,"dependsOn":[]}]
    })
}

#[test]
fn the_inventory_identifies_one_target_and_the_current_compiler() {
    use xtask::dist::verify_inventory_target;
    for target in Target::ALL {
        let document = inventory(target);
        let check = |value: &Value| verify_inventory_target(target, &value.to_string());
        check(&document).unwrap();
        for other in Target::ALL.into_iter().filter(|other| *other != target) {
            check(&inventory(other)).unwrap_err();
        }
        for (path, wrong) in [
            ("/metadata/properties", json!([])),
            ("/metadata/component/name", json!("xtask")),
            ("/metadata/component/type", json!("library")),
            ("/metadata/component/scope", json!("excluded")),
            ("/metadata/component/version", json!("99.0.0")),
            ("/bomFormat", json!("another format")),
            ("/specVersion", json!("1.4")),
            ("/version", json!(2)),
            ("/dependencies", json!([])),
        ] {
            let mut broken = document.clone();
            *broken.pointer_mut(path).unwrap() = wrong;
            check(&broken).unwrap_err();
        }
    }
}

#[test]
fn the_received_archive_and_inventory_must_match_the_checksums() {
    use xtask::{
        dist::{read_fixture_digest, write_outputs},
        fonts, fs,
    };
    let root = tempfile::tempdir().unwrap();
    let fixture = fonts::digest(b"fixture");
    for target in Target::ALL {
        let directory = root.path().join(target.triple());
        let report = inventory(target).to_string();
        write_outputs(&directory, target, (b"ZIP", &report), &fixture).unwrap();
        let read = || read_fixture_digest(&directory, target);
        assert_eq!(read().unwrap(), fixture);
        for name in ["SHA256SUMS", "fixture.sha256", "zip", "cdx.json"] {
            let file = if matches!(name, "zip" | "cdx.json") {
                format!("sivi-{}-{target}.{name}", env!("CARGO_PKG_VERSION"))
            } else {
                name.to_owned()
            };
            let path = directory.join(file);
            let saved = fs::read(&path).unwrap();
            fs::write(&path, b"changed").unwrap();
            read().unwrap_err();
            fs::write(&path, &saved).unwrap();
        }
        assert_eq!(read().unwrap(), fixture);
        fs::write(&directory.join("other"), b"extra").unwrap();
        read().unwrap_err();
    }
}

#[test]
fn the_comparison_requires_all_four_targets_and_matching_pdf_digests() {
    use xtask::{
        dist::{compare_archives, write_outputs},
        fonts, fs,
    };
    let expected = fonts::digest(b"fixture");
    let other = fonts::digest(b"different");
    for changed in Target::ALL.map(Some).into_iter().chain([None]) {
        let downloads = tempfile::tempdir().unwrap();
        let root = downloads.path();
        let compare = || compare_archives(root);
        for target in Target::ALL {
            compare().unwrap_err();
            let path = root.join(target.triple());
            let digest = if changed == Some(target) {
                &other
            } else {
                &expected
            };
            let report = inventory(target).to_string();
            write_outputs(&path, target, (b"archive", &report), digest).unwrap();
        }
        if let Some(target) = changed {
            let result = compare();
            assert!(matches!(result, Err(e) if e.to_string().contains(target.triple())));
        } else {
            assert_eq!(compare().unwrap(), expected);
            fs::write(&root.join("other"), b"unexpected").unwrap();
            compare().unwrap_err();
        }
    }
}

#[test]
fn a_received_set_needs_every_original_file_and_the_correct_target() {
    use xtask::{
        dist::{read_fixture_digest, write_outputs},
        fonts, fs,
    };
    let root = tempfile::tempdir().unwrap();
    let target = Target::MacArm;
    let expected = fonts::digest(b"fixture");
    let assemble = |name: &str, source| {
        let path = root.path().join(name);
        let report = inventory(source).to_string();
        write_outputs(&path, target, (b"ZIP", &report), &expected).unwrap();
        path
    };
    let check = |path: &std::path::Path| read_fixture_digest(path, target);
    check(&assemble("wrong", Target::WindowsX64)).unwrap_err();
    let saved = assemble("source", target);
    assert_eq!(check(&saved).unwrap(), expected);
    let contents = fs::entries(&saved).unwrap();
    for item in &contents {
        let copy = tempfile::tempdir().unwrap();
        for source in contents.iter().filter(|path| *path != item) {
            let path = copy.path().join(source.file_name().unwrap());
            fs::write(&path, &fs::read(source).unwrap()).unwrap();
        }
        check(copy.path()).unwrap_err();
        fs::write(&copy.path().join("misnamed"), &fs::read(item).unwrap()).unwrap();
        check(copy.path()).unwrap_err();
    }
    for changed in [
        expected.clone(),
        format!("{}\n", expected.to_ascii_uppercase()),
        format!("{expected}\r\n"),
        format!("{expected}\n\n"),
    ] {
        fs::write(&saved.join("fixture.sha256"), changed.as_bytes()).unwrap();
        check(&saved).unwrap_err();
    }
}

#[cfg(unix)]
#[test]
fn the_comparison_rejects_links_to_complete_downloads() {
    use std::os::unix::fs::symlink;
    use xtask::{
        dist::{compare_archives, read_fixture_digest, write_outputs},
        fonts, fs,
    };
    let root = tempfile::tempdir().unwrap();
    let saved = root.path().join("saved");
    fs::create_fresh(&saved).unwrap();
    let expected = fonts::digest(b"fixture");
    for target in Target::ALL {
        let report = inventory(target).to_string();
        let directory = saved.join(target.triple());
        write_outputs(&directory, target, (b"ZIP", &report), &expected).unwrap();
        let redirected = root.path().join(target.triple());
        symlink(&directory, &redirected).unwrap();
        read_fixture_digest(&redirected, target).unwrap_err();
        let copy = tempfile::tempdir().unwrap();
        for source in fs::entries(&directory).unwrap() {
            let path = copy.path().join(source.file_name().unwrap());
            symlink(&source, &path).unwrap();
        }
        read_fixture_digest(copy.path(), target).unwrap_err();
    }
    assert_eq!(compare_archives(&saved).unwrap(), expected);
    let alias = root.path().join("alias");
    symlink(&saved, &alias).unwrap();
    compare_archives(&alias).unwrap_err();
}

#[test]
fn the_reusable_workflow_builds_each_target_on_its_native_runner() {
    let root = xtask::root().unwrap();
    let path = root.join(".github/workflows/package.yml");
    assert!(xtask::fs::is_file(&path).unwrap());
    let workflow = xtask::fs::read_to_string(&path).unwrap();
    assert_eq!(workflow.matches("- os: ").count(), Target::ALL.len());
    for target in Target::ALL {
        let runner = match target {
            Target::MacArm => "macos-26",
            Target::LinuxX64 => "ubuntu-26.04",
            Target::LinuxArm => "ubuntu-26.04-arm",
            Target::WindowsX64 => "windows-2025",
        };
        let pair = format!("- os: {runner}\n            target: {target}\n");
        assert!(workflow.contains(&pair), "{pair}");
    }
}

#[test]
fn the_package_workflow_collects_one_attempt_without_publication() {
    use xtask::fs;

    let root = xtask::root().unwrap();
    let path = root.join(".github/workflows/package.yml");
    assert!(fs::is_file(&path).unwrap());
    let native = fs::read_to_string(&path).unwrap();
    assert!(native.contains("\non:\n  workflow_dispatch:\n  workflow_call:\n\npermissions: {}"));
    assert!(native.contains("actions: read"));
    assert!(!native.contains(": write"));
    assert!(!native.contains("secrets:"));
    assert!(!native.contains("environment:"));
    let (build, compare) = native.split_once("\n  compare:").unwrap();
    assert!(build.contains("name: sivi-${{ github.run_attempt }}-${{ matrix.target }}"));
    assert!(build.contains("run: mise x -- cargo xtask dist\n"));
    assert!(build.contains("path: target/dist/${{ matrix.target }}/"));
    assert!(compare.contains("needs: [build]"));
    assert!(compare.contains(r#"gh run download "$GITHUB_RUN_ID""#));
    assert!(compare.contains(r#"--name "sivi-$GITHUB_RUN_ATTEMPT-$target""#));
    assert!(compare.contains(r#"cargo xtask dist compare "$RUNNER_TEMP/archives""#));
    for target in Target::ALL {
        let count = compare
            .lines()
            .filter(|line| line.trim() == target.triple())
            .count();
        assert_eq!(count, 1, "{target}");
    }
}
