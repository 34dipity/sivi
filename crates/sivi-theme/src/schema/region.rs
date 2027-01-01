use super::RegionSection;
use schemars::generate::SchemaSettings;
use serde_json::{Value, json};

const ALONG: &str = "#/definitions/along";

pub(super) fn definition() -> Value {
    let mut region = SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<RegionSection>()
        .to_value();
    let object = region.as_object_mut().unwrap();
    object.remove("$schema");
    object.remove("title");
    for coordinate in region["properties"].as_object_mut().unwrap().values_mut() {
        assert_eq!(*coordinate, json!({"type": "string"}));
        *coordinate = json!({"$ref": ALONG});
    }
    region
}
