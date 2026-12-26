//! Parser checks for the native corpus tests.

#[path = "fuzz_targets/deck_scanner.rs"]
pub mod deck_scanner;
#[path = "fuzz_targets/front_matter.rs"]
pub mod front_matter;
#[path = "fuzz_targets/image_header.rs"]
pub mod image_header;
#[path = "fuzz_targets/markdown_ir.rs"]
pub mod markdown_ir;
#[path = "fuzz_targets/schemes_toml.rs"]
pub mod schemes_toml;
#[path = "fuzz_targets/theme_toml.rs"]
pub mod theme_toml;
#[path = "fuzz_targets/theme_units.rs"]
pub mod theme_units;

pub(crate) fn checker(name: &str) -> Option<fn(&[u8])> {
    match name {
        "deck_scanner" => Some(deck_scanner::check),
        "front_matter" => Some(front_matter::check),
        "image_header" => Some(image_header::check),
        "markdown_ir" => Some(markdown_ir::check),
        "schemes_toml" => Some(schemes_toml::check),
        "theme_toml" => Some(theme_toml::check),
        "theme_units" => Some(theme_units::check),
        _ => None,
    }
}
