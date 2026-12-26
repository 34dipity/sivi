//! Parser checks for the native corpus tests.

#[path = "fuzz_targets/deck_scanner.rs"]
pub mod deck_scanner;
#[path = "fuzz_targets/markdown_ir.rs"]
pub mod markdown_ir;

pub(crate) fn checker(name: &str) -> Option<fn(&[u8])> {
    match name {
        "deck_scanner" => Some(deck_scanner::check),
        "markdown_ir" => Some(markdown_ir::check),
        _ => None,
    }
}
