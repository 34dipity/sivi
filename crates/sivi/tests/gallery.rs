//! Every showcase fixture, and the shared deck under every carried theme, rendered to PNG pages under `target/gallery/`; a tool for a person.

use sivi::build::{Request, Sink, judge};
use sivi::publish::{Disk, publish};
use sivi_core::diagnostic::has_error;
use sivi_typst::render::{GALLERY_PIXELS_PER_POINT, pngs};
use std::path::Path;

/// Where the fixture decks live and where the pages go, relative to the crate.
const DECKS: &str = "../../fixtures/decks";
const GALLERY: &str = "../../target/gallery";

/// The fixtures that use every master of a carried theme once.
const SHOWCASES: [&str; 4] = [
    "pass-all-masters",
    "pass-showcase-blank",
    "pass-showcase-editorial",
    "pass-showcase-studio",
];

/// The deck that every carried theme lays out, so each theme shows the same content.
const SHARED: &str = "pass-stress";

/// Renders the pages of a fixture, under `theme` instead of its own when given, to `<pages>-01.png` and on.
fn render(name: &str, theme: Option<&str>, pages: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let gallery = root.join(GALLERY);
    sivi::io::create_dir_all(&gallery).unwrap();
    let (outcome, judged) = judge(&Request {
        deck: &root.join(DECKS).join(name).join("deck.md"),
        theme,
        sink: Sink::Nothing,
        timestamp: None,
        fonts_dir: None,
    });
    assert!(
        !has_error(&outcome.diagnostics),
        "{pages}: {:#?}",
        outcome.diagnostics
    );
    let judged = judged.unwrap_or_else(|| panic!("{pages}: no pages"));
    let rendered = pngs(&judged.compiled, GALLERY_PIXELS_PER_POINT).unwrap();
    for (index, png) in rendered.iter().enumerate() {
        let path = gallery.join(format!("{pages}-{:02}.png", index.saturating_add(1)));
        publish(&mut Disk::default(), &path, png).unwrap();
    }
}

#[test]
#[ignore = "a tool for a person; run with `just gallery`"]
fn render_every_showcase_and_the_shared_deck_to_png_pages() {
    std::thread::scope(|decks| {
        for name in SHOWCASES {
            decks.spawn(move || render(name, None, name));
        }
        for theme in sivi_theme::BUILTINS {
            let pages = format!("{SHARED}-{}", theme.name);
            decks.spawn(move || render(SHARED, Some(theme.name), &pages));
        }
    });
}
