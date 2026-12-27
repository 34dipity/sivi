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
