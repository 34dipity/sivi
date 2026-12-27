//! The distribution task accepts only targets covered by the archive checks.

use xtask::distribution_target;

#[test]
fn only_the_four_archive_targets_round_trip() {
    for tuple in [
        "aarch64-apple-darwin",
        "x86_64-unknown-linux-musl",
        "aarch64-unknown-linux-musl",
        "x86_64-pc-windows-msvc",
    ] {
        let target = distribution_target(tuple).unwrap();
        assert_eq!(target.to_string(), tuple);
    }
    for other in [
        "",
        "host-tuple",
        "x86_64-unknown-linux-gnu",
        "x86_64-apple-darwin",
    ] {
        distribution_target(other).unwrap_err();
    }
}

#[test]
fn cargo_must_finish_and_report_exactly_one_sivi_binary() {
    use xtask::dist::products;
    let binary = serde_json::json!({
        "reason": "compiler-artifact",
        "package_id": "app",
        "target": {"kind": ["bin"], "name": "sivi"},
        "executable": "target/aarch64-apple-darwin/release/sivi",
        "filenames": ["target/aarch64-apple-darwin/release/sivi"]
    });
    let done = r#"{"reason":"build-finished","success":true}"#;
    let failed = r#"{"reason":"build-finished","success":false}"#;
    let log = format!("{binary}\n{done}\n");
    products(&log).unwrap();
    for invalid in [
        String::new(),
        format!("{binary}"),
        done.to_owned(),
        format!("{binary}\n{failed}"),
        format!("{binary}\n{log}"),
        format!("{log}{done}"),
        format!("{done}\n{binary}"),
        log.replace("sivi", "other"),
        log.replace("bin", "example"),
        log.replace("true", "null"),
    ] {
        products(&invalid).unwrap_err();
    }
}

#[test]
fn cargo_keeps_macro_and_script_outputs_on_the_build_host() {
    use xtask::dist::products;
    let app = "out/aarch64-apple-darwin/release/sivi";
    let binary = serde_json::json!({
        "reason": "compiler-artifact", "package_id": "app",
        "target": {"kind": ["bin"], "name": "sivi"},
        "executable": app, "filenames": [app]
    });
    let done = r#"{"reason":"build-finished","success":true}"#;
    for kind in ["proc-macro", "custom-build"] {
        let unit = serde_json::json!({
            "reason": "compiler-artifact", "package_id": "helper",
            "target": {"kind": [kind], "name": "helper"},
            "filenames": ["out/release/helper"]
        });
        let log = format!("{unit}\n{binary}\n{done}");
        products(&log).unwrap();
        for bad in ["out/aarch64-apple-darwin/release", "elsewhere"] {
            let result = products(&log.replace("out/release", bad));
            assert!(matches!(result, Err(e) if e.to_string().contains("location for helper")));
        }
    }
}

#[test]
fn dependency_paths_keep_their_parents_and_shared_leaves() {
    use std::collections::BTreeSet;
    use xtask::dist::dependency_tree;
    let root = "sivi@0.0.0";
    let tree = "0|sivi v0.0.0 (/with spaces)\n1|a v1\n2|b v2 (proc-macro)\n1|b v2 (*)\n1|a v3";
    let graph = dependency_tree(root, tree).unwrap();
    let dependencies = BTreeSet::from(["a@1".to_owned(), "b@2".to_owned(), "a@3".to_owned()]);
    assert_eq!(graph.get(root), Some(&dependencies));
    assert_eq!(graph.get("a@1"), Some(&BTreeSet::from(["b@2".to_owned()])));
    assert_eq!(graph.get("b@2"), Some(&BTreeSet::new()));
    for invalid in [
        "",
        "0|xtask v1",
        "0|sivi v0.0.0\n2|gap v1",
        "0|sivi v0.0.0\n0|sivi v0.0.0",
        "0|sivi v0.0.0\n1|sivi v0.0.0",
        "0|sivi v0.0.0\n1|a",
        "0|sivi v0.0.0\n1|a v",
        "0|sivi v0.0.0\n1|a 1",
    ] {
        dependency_tree(root, invalid).unwrap_err();
    }
}

#[test]
fn the_binary_path_must_match_the_target_and_release_profile() {
    use std::path::Path;
    use xtask::dist::{Target, products};
    for target in Target::ALL {
        let validate = |file: &str| {
            let output = Path::new("out").join(file);
            let binary = serde_json::json!({
                "reason": "compiler-artifact", "package_id": "app",
                "target": {"kind": ["bin"], "name": "sivi"},
                "executable": output, "filenames": [output]
            });
            let done = r#"{"reason":"build-finished","success":true}"#;
            let built = products(&format!("{binary}\n{done}")).unwrap();
            built.for_target(target).map(Path::to_path_buf)
        };
        let name = if target == Target::WindowsX64 {
            "sivi.exe"
        } else {
            "sivi"
        };
        let expected = format!("{target}/release/{name}");
        assert_eq!(
            validate(&expected).unwrap(),
            Path::new("out").join(&expected)
        );
        for bad in [
            format!("{target}/debug/{name}"),
            format!("{target}/release/other"),
            format!("another-target/release/{name}"),
        ] {
            validate(&bad).unwrap_err();
        }
    }
}

#[test]
fn each_cargo_output_must_belong_to_one_build_directory() {
    use xtask::dist::products;
    let output = "out/test/release/sivi";
    let binary = serde_json::json!({
        "reason":"compiler-artifact", "package_id":"app",
        "target":{"kind":["bin"],"name":"sivi"},
        "executable":output, "filenames":[output]
    });
    let done = r#"{"reason":"build-finished","success":true}"#;
    let check = |files| {
        let package = serde_json::json!({
            "reason":"compiler-artifact", "package_id":"lib",
            "target":{"kind":["lib"],"name":"lib"}, "filenames":files
        });
        products(&format!("{package}\n{binary}\n{done}"))
    };
    check(vec!["out/release/library"]).unwrap();
    check(vec!["out/test/release/library"]).unwrap();
    for bad in [
        vec!["out/release/../unrelated/library"],
        vec!["out/test/release/../../other/library"],
        vec!["out/release/host", "out/test/release/target"],
        vec!["out/test/release"],
    ] {
        let result = check(bad);
        assert!(matches!(result, Err(e) if e.to_string().contains("location for lib")));
    }
}
