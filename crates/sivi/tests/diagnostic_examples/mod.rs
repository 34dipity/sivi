//! Decks that need temporary files, invalid bytes, or several mistakes in one slide.

mod themes;

use super::check;
use sivi::build::{Request, Sink, run};
use sivi::publish::{Disk, publish};
use sivi_core::diagnostic::{Code, Diagnostic};
use std::path::Path;

pub(super) type Codes = std::collections::BTreeSet<&'static str>;

const HEADER: &str = "---\ndefault_master: blank\ntitle: Title\nlang: en\n---\n";
const INVALID_MARKDOWN: &str = r"Underlined
===

Footnote[^1]

[^1]: A note.

An equation $x$.

    indented source

[Open](file:///example)

An image in a sentence ![Map](map.png).

> 1. A list

~~~notes
A first note.
~~~

~~~notes
A second note.
~~~

- A paragraph.

  Another paragraph.

| A | B |
| --- | --- |
| 1 | 2 | 3 |

#";
const INVALID_PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"><rect width="15" height="20"/><foreignObject width="20" height="10"/></svg>"#;

fn record(seen: &mut Codes, diagnostics: &[Diagnostic], expected: Code) {
    assert!(
        diagnostics.iter().any(|d| d.code == expected),
        "{expected:?} missing from {diagnostics:?}"
    );
    seen.extend(diagnostics.iter().map(|d| d.code.as_str()));
}

fn write(path: &Path, bytes: &[u8]) {
    publish(&mut Disk::default(), path, bytes).unwrap();
}

fn deck(seen: &mut Codes, bytes: &[u8], expected: Code) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deck.md");
    write(&path, bytes);
    record(seen, &check(&path).diagnostics, expected);
}

pub(super) fn collect(seen: &mut Codes) {
    themes::settings(seen);
    themes::resources(seen);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("deck.md");
    record(seen, &check(&path).diagnostics, Code::DeckMissing);
    record(seen, &check(root).diagnostics, Code::DeckUnreadable);
    deck(seen, &[u8::MAX], Code::NotUtf8);
    deck(seen, b"", Code::NoSlides);
    let too_long = vec![b'a'; sivi_markdown::DECK_LIMIT.saturating_add(1)];
    deck(seen, &too_long, Code::LimitExceeded);
    deck(
        seen,
        b"---\nmalformed key\n---\nShort.",
        Code::MalformedKeyValue,
    );
    let twice = format!("{HEADER}id: twice\n---\nOne\n\n---\nid: twice\n---\nTwo");
    deck(seen, twice.as_bytes(), Code::DuplicateSlideId);
    let invalid = format!("{HEADER}{INVALID_MARKDOWN}");
    deck(seen, invalid.as_bytes(), Code::SetextHeading);

    write(&root.join("map.png"), INVALID_PNG);
    write(&root.join("map.svg"), SVG);
    for (file, expected) in [
        ("map.png", Code::ImageUnreadable),
        ("map.svg", Code::TypstWarning),
    ] {
        let source = root.join(format!("{file}.md"));
        write(&source, format!("{HEADER}![Tide]({file})").as_bytes());
        record(seen, &check(&source).diagnostics, expected);
    }

    write(&path, format!("{HEADER}Hello.").as_bytes());
    let result = run(&Request {
        deck: &path,
        theme: None,
        sink: Sink::File(root.join("absent").join("deck.pdf")),
        timestamp: None,
        fonts_dir: None,
    });
    record(seen, &result.diagnostics, Code::Publish);
}

#[test]
fn temporary_decks_and_themes_earn_their_diagnostics() {
    collect(&mut Codes::new());
}
