//! The archive carries the original license texts.

use xtask::{dist, fs};

#[test]
fn archive_licenses_match_the_project_and_bundled_assets() {
    let root = xtask::root().unwrap();
    let licenses = dist::licenses(&root).unwrap();
    let paths = [
        "LICENSE-APACHE",
        "LICENSE-MIT",
        "themes/code/LICENSE",
        "fonts/BIZUDPGothic-OFL.txt",
        "fonts/JetBrainsMono-OFL.txt",
        "fonts/Montserrat-OFL.txt",
        "fonts/PlayfairDisplay-OFL.txt",
        "fonts/ShipporiMincho-OFL.txt",
        "fonts/ZenKakuGothicNew-OFL.txt",
    ];
    assert_eq!(licenses.len(), paths.len());
    for path in paths {
        let text = licenses.get(path).unwrap();
        assert_eq!(text.as_bytes(), fs::read(&root.join(path)).unwrap());
    }
}

#[test]
fn missing_and_unreadable_licenses_block_packaging() {
    let checkout = tempfile::tempdir().unwrap();
    let root = checkout.path();
    let write = |name: &str, text: &[u8]| fs::write(&root.join(name), text).unwrap();
    let manifest = "fonts/manifest.toml";
    let license = "themes/code/LICENSE";
    let paths = [
        "LICENSE-APACHE",
        "LICENSE-MIT",
        "themes/code/schemes.toml",
        license,
    ];
    let source = xtask::root().unwrap();
    for path in paths {
        write(path, &fs::read(&source.join(path)).unwrap());
    }
    let invalid = |reason: &str| {
        let result = dist::licenses(root);
        assert!(matches!(result, Err(error) if error.to_string().contains(reason)));
    };
    write(manifest, b"font=[]\nlicense=[]");
    invalid("missing bundled fonts");
    write("fonts/sans.ttf", b"face");
    let face = "[[font]]\nfile='sans.ttf'\nfamily='Sans'\nsha256='hash'\nlicense='OFL.txt'\nsource='source'";
    let change = |name: &str| {
        write(
            manifest,
            format!("{face}\n[[license]]\nfile={name:?}\nsha256='hash'").as_bytes(),
        );
    };
    for name in ["../LICENSE-MIT", "dir/file", "C:\\LICENSE", "file\nname"] {
        change(name);
        invalid("invalid font asset");
    }
    change("OFL.txt");
    let path = "fonts/OFL.txt";
    invalid("OFL.txt");
    write(path, &[0xff]);
    invalid("OFL.txt");
    write(path, b" \n");
    invalid("empty license");
}

#[test]
fn source_notices_keep_nested_paths_and_text() {
    let source = tempfile::tempdir().unwrap();
    let root = source.path();
    let names = [
        "NOTICE",
        "AUTHORS",
        "Licence",
        "COPYING.md",
        "UNLICENSE",
        "copyright.txt",
        "assets/CGATS_LICENSE.txt",
        "assets/LICENSE_FOXIT",
        "src/unicode_tables/LICENSE-UNICODE",
    ];
    for name in names {
        fs::write(&root.join(name), format!("{name}\r\nexact").as_bytes()).unwrap();
    }
    for name in [
        ".cargo/notices.toml",
        "acknowledgements_full.bin",
        "licensed.rs",
    ] {
        fs::write(&root.join(name), &[0xff]).unwrap();
    }
    let notices = dist::source_notices(root).unwrap();
    assert_eq!(notices.len(), names.len());
    for name in names {
        assert_eq!(notices.get(name), Some(&format!("{name}\r\nexact")));
    }
    for bad in [b"  \n".as_slice(), &[0xff], b"MIT\0"] {
        fs::write(&root.join("assets/NOTICE"), bad).unwrap();
        dist::source_notices(root).unwrap_err();
    }
}

fn package() -> serde_json::Result<dist::Package> {
    serde_json::from_value(serde_json::json!({
        "name":"library", "version":"1", "source":"registry", "id":"opaque",
        "targets":[{"kind":["lib"]}], "manifest_path":"/private/Cargo.toml"
    }))
}

#[test]
fn notices_retain_different_texts_for_the_same_license() {
    use serde_json::json;
    let package = package().unwrap();
    let packages = std::collections::BTreeMap::from([(package.key(), package)]);
    let item = json!({"name":"library", "version":"1", "source":"registry"});
    let license = |text: &str| {
        json!({
            "id":"MIT", "text":text, "source_path":"/private/LICENSE", "used_by":[{"crate":item}]
        })
    };
    let report = json!({
        "crates":[{"package":item}],
        "licenses":[license("First\r\n"), license("Second")]
    });
    let output = dist::dependency_licenses(&packages, &report.to_string()).unwrap();
    assert!(!output.contains("private"));
    assert!(output.contains("First\r\n"));
    assert!(output.contains("Second"));
    assert_eq!(output.matches("library@1").count(), 2);
}

#[test]
fn only_unambiguous_licenses_for_the_compiled_packages_count() {
    use serde_json::json;
    let package = package().unwrap();
    let packages = std::collections::BTreeMap::from([(package.key(), package)]);
    let item = json!({"name":"library", "version":"1", "source":"registry"});
    let other = json!({"name":"library", "version":"2", "source":"registry"});
    let entry = json!({"package":item});
    let text = json!({"id":"MIT","text":"Expected","used_by":[{"crate":item}]});
    let extra = json!({"id":"MIT","text":"Other build","used_by":[{"crate":other}]});
    let catalog = json!([entry,{"package":other}]);
    let report = json!({"crates":catalog, "licenses":[text,extra]});
    let render = |source: &str| dist::dependency_licenses(&packages, source);
    let output = render(&report.to_string()).unwrap();
    assert!(output.contains("Expected"));
    assert!(!output.contains("Other build"));
    for bad in [
        json!({"crates":[], "licenses":[text]}),
        json!({"crates":[entry,entry], "licenses":[text]}),
        json!({"crates":catalog, "licenses":[extra]}),
        json!({"crates":catalog, "licenses":[]}),
    ] {
        assert!(
            matches!(render(&bad.to_string()), Err(error) if error.to_string().contains("library@1"))
        );
    }
    for bad in [
        text.to_string().replace("registry", "unknown"),
        text.to_string().replace("Expected", " "),
        text.to_string().replace("MIT", ""),
    ] {
        let input = format!(r#"{{"crates":{catalog},"licenses":[{bad}]}}"#);
        render(&input).unwrap_err();
    }
}

#[test]
fn typst_and_the_notice_generator_use_the_same_syntax_package() {
    use serde::Deserialize;
    use std::collections::BTreeSet;

    #[derive(Deserialize)]
    struct Lock {
        package: Vec<Entry>,
    }

    #[derive(Deserialize)]
    struct Entry {
        name: String,
        #[serde(default)]
        dependencies: Vec<String>,
    }

    let root = xtask::root().unwrap();
    let lock: Lock =
        toml::from_str(&fs::read_to_string(&root.join("Cargo.lock")).unwrap()).unwrap();
    let sources = |name: &str| {
        lock.package
            .iter()
            .filter(|entry| entry.name == name)
            .flat_map(|entry| &entry.dependencies)
            .filter(|dep| dep.split_whitespace().next() == Some("two-face"))
            .collect::<BTreeSet<_>>()
    };
    let compiler = sources("typst-library");
    assert_eq!(compiler.len(), 1);
    assert_eq!(sources("xtask"), compiler);
}
