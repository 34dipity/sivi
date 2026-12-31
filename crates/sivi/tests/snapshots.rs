//! Every fixture's diagnostics, rendered for a person and as the JSON document, held to their snapshots.

#[cfg(test)]
pub mod diagnostic_examples;

use diagnostic_examples::Codes;
use sivi::build::{Outcome, Request, Sink, run};
use sivi::render::{self, Sources};
use sivi::themes::{self, Choice};
use sivi_core::diagnostic::Code;
use std::path::{Path, PathBuf};

/// The fixtures, relative to the crate, which is the working directory of a test, so the snapshots name no machine.
const DECKS: &str = "../../fixtures/decks";
const THEMES: &str = "../../fixtures/themes";

fn settings() -> insta::Settings {
    let mut settings = insta::Settings::clone_current();
    settings.set_prepend_module_to_snapshot(false);
    settings
}

/// The fixture directories under `root`, by name and in order.
fn fixtures(root: &str) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        found.push((
            entry.file_name().to_string_lossy().into_owned(),
            entry.path(),
        ));
    }
    found.sort();
    Ok(found)
}

fn check(deck: &Path) -> Outcome {
    run(&Request {
        deck,
        theme: None,
        sink: Sink::Nothing,
        timestamp: None,
        fonts_dir: None,
    })
}

fn sources<'a>(deck: &'a str, outcome: &'a Outcome) -> Sources<'a> {
    Sources {
        deck_path: deck,
        deck_text: &outcome.deck_text,
        theme_label: &outcome.theme_label,
        theme_text: &outcome.theme_text,
    }
}

#[cfg(test)]
fn deck_snapshots(seen: &mut Codes) {
    settings().bind(|| {
        for (name, dir) in fixtures(DECKS).unwrap() {
            let path = dir.join("deck.md");
            let shown = sivi::io::path_label(&path);
            let outcome = check(&path);
            assert_eq!(outcome.failure, None, "{name}");
            seen.extend(outcome.diagnostics.iter().map(|d| d.code.as_str()));
            let sources = sources(&shown, &outcome);
            insta::assert_snapshot!(
                format!("{name}-human"),
                render::human(&outcome.diagnostics, &sources, false)
            );
            insta::assert_snapshot!(
                format!("{name}-json"),
                render::json(&outcome.diagnostics, &sources, outcome.product.as_ref())
            );
        }
    });
}

#[cfg(test)]
fn theme_snapshots(seen: &mut Codes) {
    settings().bind(|| {
        for (name, dir) in fixtures(THEMES).unwrap() {
            let path = sivi::io::path_label(&dir);
            let (label, text, diagnostics) = match themes::inspect(&Choice::Dir(dir), None) {
                Ok((loaded, warnings)) => (loaded.label, loaded.text, warnings),
                Err(failure) => (failure.label, failure.text, failure.diagnostics),
            };
            seen.extend(diagnostics.iter().map(|d| d.code.as_str()));
            let sources = Sources {
                deck_path: &path,
                deck_text: "",
                theme_label: &label,
                theme_text: &text,
            };
            insta::assert_snapshot!(
                format!("theme-{name}-human"),
                render::human(&diagnostics, &sources, false)
            );
            insta::assert_snapshot!(
                format!("theme-{name}-json"),
                render::json(&diagnostics, &sources, None)
            );
        }
    });
}

const EXCEPTIONS: &[(Code, &str)] = &[
    (
        Code::Internal,
        "The compiler must break an internal invariant.",
    ),
    (
        Code::OutsideSubset,
        "The parser must emit a node from a disabled extension.",
    ),
    (
        Code::MultiplePages,
        "A fixed page contains overflow, so the spill tests supply a second measured page.",
    ),
    (
        Code::TypstCompile,
        "Typst must reject generated source or fail to converge.",
    ),
    (
        Code::MarkerMissing,
        "The compiler must lose a marker in the measured frame.",
    ),
    (
        Code::OracleDisagreement,
        "The layout and the measured frame must disagree.",
    ),
    (
        Code::PdfExport,
        "The exporter must fail after layout succeeds.",
    ),
];

fn required_examples() -> Codes {
    let mut codes = Codes::from(Code::ALL.map(Code::as_str));
    for &(exception, reason) in EXCEPTIONS {
        assert!(!reason.trim().is_empty(), "{exception:?} needs a reason");
        assert!(
            codes.remove(exception.as_str()),
            "unknown or repeated exception for {exception:?}"
        );
    }
    codes
}

#[derive(Debug, Default, Eq, PartialEq)]
struct Gaps {
    missing: Codes,
    stale: Codes,
}

fn compare(seen: &Codes) -> Gaps {
    let required = required_examples();
    Gaps {
        missing: required.difference(seen).copied().collect(),
        stale: seen.difference(&required).copied().collect(),
    }
}

#[test]
fn a_missing_example_and_a_stale_exception_both_fail_the_comparison() {
    let mut seen = required_examples();
    let missing = Code::NotUtf8.as_str();
    let stale = Code::Internal.as_str();
    assert!(seen.remove(missing));
    assert!(seen.insert(stale));
    assert_eq!(
        compare(&seen),
        Gaps {
            missing: Codes::from([missing]),
            stale: Codes::from([stale]),
        }
    );
}

#[test]
fn fixtures_and_temporary_examples_cover_every_code_except_the_named_failures() {
    let mut seen = Codes::new();
    deck_snapshots(&mut seen);
    theme_snapshots(&mut seen);
    diagnostic_examples::collect(&mut seen);
    assert_eq!(compare(&seen), Gaps::default());
}
