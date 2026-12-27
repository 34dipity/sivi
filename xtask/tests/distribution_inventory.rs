//! A schema check alone accepts dangling dependency references.

use serde_json::json;
use xtask::dist::verify_references;

#[test]
fn every_inventory_component_must_be_reachable_from_the_executable() {
    let check = |dependencies| {
        let document = json!({
            "metadata":{"component":{"bom-ref":"app"}},
            "components":[{"bom-ref":"lib"}],
            "dependencies":dependencies
        });
        verify_references(&document.to_string())
    };
    let leaf = json!({"ref":"lib"});
    let app = json!({"ref":"app","dependsOn":["lib"]});
    check(json!([app, leaf])).unwrap();
    for invalid in [
        json!([app]),
        json!([leaf]),
        json!([{"ref":"app"}, leaf]),
        json!([{"ref":"app","dependsOn":["missing"]}, leaf]),
        json!([app, leaf, leaf]),
        json!([app, leaf, {"ref":"extra"}]),
        json!([{"ref":"app","dependsOn":["lib","lib"]}, leaf]),
    ] {
        let result = check(invalid);
        assert!(matches!(result, Err(e) if e.to_string().contains("inventory")));
    }
}

#[test]
fn registry_components_need_the_checksum_for_the_locked_source() {
    use xtask::dist::verify_checksums;
    let digest = "90".repeat(32);
    let source = "registry+https://example.com/index";
    let lock = format!(
        "[[package]]\nname='sivi'\nversion='1'\n[[package]]\nname='lib'\nversion='2'\nsource='{source}'\nchecksum='{digest}'"
    );
    let report = json!({
        "metadata":{"component":{"name":"sivi","version":"1","bom-ref":"path+file:///sivi#1"}},
        "components":[{
            "name":"lib","version":"2","bom-ref":format!("{source}#lib@2"),
            "hashes":[{"alg":"SHA-256","content":digest}]
        }],
        "dependencies":[]
    })
    .to_string();
    verify_checksums(&report, &lock).unwrap();
    for wrong in [
        report.replace(&digest, &"ab".repeat(32)),
        report.replace(source, "registry+https://other.example/index"),
        report.replace("SHA-256", "SHA-384"),
        report.replace("path+file:///sivi", source),
    ] {
        let result = verify_checksums(&wrong, &lock);
        assert!(matches!(result, Err(e) if e.to_string().contains("checksum")));
    }
    verify_checksums(&report, &lock.replace(&digest, "abc")).unwrap_err();
    verify_checksums(&report, &format!("{lock}\n{lock}")).unwrap_err();
}
