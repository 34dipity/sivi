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
