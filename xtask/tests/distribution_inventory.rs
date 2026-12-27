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
