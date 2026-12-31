//! Diagnostics for a person, in the style of rustc, and the one JSON document for a program.

use crate::build::Product;
use annotate_snippets::{AnnotationKind, Group, Level, Renderer, Snippet};
use serde_json::{Value, json};
use sivi_core::diagnostic::{Diagnostic, Severity};
use sivi_core::report::DIAGNOSTICS_DOC;
use sivi_core::span::{LineColumn, Source, Span, line_end_offsets};
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ops::Range;

/// The format name of the JSON document.
pub const JSON_FORMAT: &str = "sivi.diagnostics";
/// The version of the JSON document.
pub const JSON_VERSION: u32 = 1;
const THEME_FORMAT: &str = "sivi.theme";
const THEME_VERSION: u32 = 1;

/// The texts diagnostics quote and the names they carry.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sources<'a> {
    pub deck_path: &'a str,
    pub deck_text: &'a str,
    pub theme_label: &'a str,
    pub theme_text: &'a str,
}

impl<'a> Sources<'a> {
    fn get(self, source: Source) -> (&'a str, &'a str) {
        match source {
            Source::Deck => (self.deck_path, self.deck_text),
            Source::Theme => (self.theme_label, self.theme_text),
            Source::ParentTheme(name) => (name, sivi_theme::builtin(name).unwrap_or_default()),
        }
    }
}

/// The byte offset of a one-based line and byte column in `text`.
fn offset(text: &str, position: LineColumn, ends: impl Iterator<Item = usize>) -> usize {
    for (index, start) in std::iter::once(0).chain(ends).enumerate() {
        if index.saturating_add(1) == position.line {
            return start
                .saturating_add(position.column.saturating_sub(1))
                .min(text.len());
        }
    }
    text.len()
}

fn byte_range<I: Iterator<Item = usize>>(
    text: &str,
    span: Span,
    ends: impl Fn() -> I,
) -> Range<usize> {
    let start = offset(text, span.start, ends());
    let end = offset(text, span.end, ends())
        .saturating_add(1)
        .min(text.len())
        .max(start);
    start..end
}

/// The byte range of a span in the original deck, including any line endings it crosses.
#[must_use]
pub fn range(text: &str, span: Span) -> Range<usize> {
    byte_range(text, span, || line_end_offsets(text.as_bytes()))
}

fn display_range(text: &str, span: Span) -> Range<usize> {
    let bytes = byte_range(text, span, || {
        text.match_indices('\n')
            .map(|(pos, _)| pos.saturating_add(1))
    });
    let mut end = bytes.end;
    if span.end.column == 1
        && let Some(last) = end.checked_sub(1)
        && text.as_bytes().get(last) == Some(&b'\n')
    {
        end = last.max(bytes.start);
    }
    text.floor_char_boundary(bytes.start)..text.ceil_char_boundary(end)
}

const fn level(severity: Severity) -> Level<'static> {
    match severity {
        Severity::Error => Level::ERROR,
        Severity::Warning => Level::WARNING,
    }
}

fn slide_note(diagnostic: &Diagnostic) -> Option<String> {
    let slide = diagnostic.slide.as_ref()?;
    let id = slide
        .id
        .as_ref()
        .map_or(String::new(), |id| format!(" (`{id}`)"));
    let master = slide
        .master
        .as_ref()
        .map_or(String::new(), |master| format!(", master `{master}`"));
    Some(format!("slide {}{id}{master}", slide.number))
}

fn group<'a>(diagnostic: &'a Diagnostic, sources: &Sources<'a>) -> Group<'a> {
    let mut group = Group::with_title(
        level(diagnostic.severity())
            .primary_title(diagnostic.message.as_str())
            .id(diagnostic.code.as_str()),
    );
    let mut seen = BTreeSet::new();
    for label in diagnostic.primary.iter().chain(&diagnostic.secondary) {
        let source = label.span.source;
        if !seen.insert(source) {
            continue;
        }
        let (path, text) = sources.get(source);
        let mut snippet = Snippet::source(text).path(path).line_start(1).fold(true);
        if let Some(primary) = &diagnostic.primary
            && primary.span.source == source
        {
            snippet = snippet.annotation(
                AnnotationKind::Primary
                    .span(display_range(text, primary.span))
                    .label(primary.text.as_str()),
            );
        }
        for secondary in diagnostic
            .secondary
            .iter()
            .filter(|s| s.span.source == source)
        {
            snippet = snippet.annotation(
                AnnotationKind::Context
                    .span(display_range(text, secondary.span))
                    .label(secondary.text.as_str()),
            );
        }
        group = group.element(snippet);
    }
    if let Some(note) = slide_note(diagnostic) {
        group = group.element(Level::NOTE.message(note));
    }
    for note in &diagnostic.notes {
        group = group.element(Level::NOTE.message(note.as_str()));
    }
    for help in &diagnostic.helps {
        group = group.element(Level::HELP.message(help.as_str()));
    }
    group
}

/// How many errors and warnings a list holds.
#[must_use]
pub fn summary(diagnostics: &[Diagnostic]) -> String {
    let errors = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity() == Severity::Error)
        .count();
    let warnings = diagnostics.len().saturating_sub(errors);
    let error = if errors == 1 { "error" } else { "errors" };
    let warning = if warnings == 1 { "warning" } else { "warnings" };
    match (errors, warnings) {
        (0, 0) => String::new(),
        (0, warnings) => format!("warning: {warnings} {warning} emitted\n"),
        (errors, 0) => format!("error: aborting due to {errors} {error}\n"),
        (errors, warnings) => {
            format!("error: aborting due to {errors} {error}; {warnings} {warning} emitted\n")
        }
    }
}

pub(crate) fn theme_settings(rows: &[sivi_theme::Setting], sources: &Sources<'_>) -> String {
    let mut output = String::new();
    for row in rows {
        let file = sources.get(row.span.source).0;
        let start = row.span.start;
        let line = format!(
            "{} = {}  {}:{}:{}",
            row.path,
            json!(row.value),
            json!(file),
            start.line,
            start.column
        );
        for ch in line.chars() {
            if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
                let escaped = format!("\\u{:04x}", u32::from(ch));
                output.push_str(&escaped);
            } else {
                output.push(ch);
            }
        }
        output.push('\n');
    }
    output
}

/// Every diagnostic rendered for a person, each with its source lines, then the summary.
#[must_use]
pub fn human(diagnostics: &[Diagnostic], sources: &Sources<'_>, styled: bool) -> String {
    let deck = if !diagnostics.is_empty() && sources.deck_text.contains('\r') {
        Cow::Owned(sources.deck_text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(sources.deck_text)
    };
    let display = Sources {
        deck_text: &deck,
        ..*sources
    };
    let renderer = if styled {
        Renderer::styled()
    } else {
        Renderer::plain()
    };
    let mut text = String::new();
    for diagnostic in diagnostics {
        text.push_str(&renderer.render(&[group(diagnostic, &display)]));
        text.push_str("\n\n");
    }
    text.push_str(&summary(diagnostics));
    text
}

fn position(position: LineColumn) -> Value {
    json!({ "line": position.line, "column": position.column })
}

fn span_value(sources: &Sources<'_>, span: Span, text: &str, primary: bool) -> Value {
    json!({
        "file": sources.get(span.source).0,
        "start": position(span.start),
        "end": position(span.end),
        "text": text,
        "primary": primary,
    })
}

fn diagnostic_value(diagnostic: &Diagnostic, sources: &Sources<'_>) -> Value {
    let mut spans = Vec::new();
    if let Some(primary) = &diagnostic.primary {
        spans.push(span_value(sources, primary.span, &primary.text, true));
    }
    for secondary in &diagnostic.secondary {
        spans.push(span_value(sources, secondary.span, &secondary.text, false));
    }
    let severity = match diagnostic.severity() {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    json!({
        "code": diagnostic.code.as_str(),
        "severity": severity,
        "message": diagnostic.message,
        "slide": diagnostic.slide.as_ref().map(|slide| json!({
            "number": slide.number,
            "id": slide.id.as_ref().map(ToString::to_string),
            "master": slide.master.as_ref().map(ToString::to_string),
        })),
        "spans": spans,
        "notes": diagnostic.notes,
        "helps": diagnostic.helps,
        "doc": format!("{DIAGNOSTICS_DOC}#{}", diagnostic.code.as_str().to_lowercase()),
    })
}

fn diagnostic_values(diagnostics: &[Diagnostic], sources: &Sources<'_>) -> Vec<Value> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic_value(diagnostic, sources))
        .collect()
}

pub(crate) fn theme_json(
    rows: &[sivi_theme::Setting],
    diagnostics: &[Diagnostic],
    sources: &Sources<'_>,
) -> String {
    let settings = rows
        .iter()
        .map(|row| {
            json!({
                "path": row.path,
                "value": row.value,
                "file": sources.get(row.span.source).0,
                "start": position(row.span.start),
                "end": position(row.span.end),
            })
        })
        .collect::<Vec<_>>();
    let document = json!({
        "format":THEME_FORMAT,
        "version":THEME_VERSION,
        "settings":settings,
        "diagnostics":diagnostic_values(diagnostics,sources),
    });
    format!("{document}\n")
}

/// The one JSON document of a run.
#[must_use]
pub fn json(
    diagnostics: &[Diagnostic],
    sources: &Sources<'_>,
    product: Option<&Product>,
) -> String {
    let output = product.map(|product| {
        json!({
            "path": product.path.as_ref().map(|path| path.display().to_string()),
            "pages": product.pages,
            "sha256": product.sha256,
        })
    });
    let document = json!({
        "format": JSON_FORMAT,
        "version": JSON_VERSION,
        "deck": sources.deck_path,
        "diagnostics": diagnostic_values(diagnostics,sources),
        "output": output,
    });
    let mut text = document.to_string();
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::{Sources, human, json, range, summary};
    use sivi_core::diagnostic::{Code, Diagnostic, SlideRef};
    use sivi_core::span::{LineColumn, Span};
    use sivi_core::text::Identifier;

    const DECK: &str = "# Title\n\n- one\n- two\n";

    fn overflow() -> Diagnostic {
        Diagnostic::new(
            Code::VerticalOverflow,
            String::from("content bound to slot `body` is 82.8pt taller than its region"),
        )
        .at(
            Span::new(LineColumn::new(3, 1), LineColumn::new(3, 5)),
            String::from("content starts here"),
        )
        .also_at(Span::line(4, 5), String::from("and ends here"))
        .note(String::from("content needs 406.8pt"))
        .help(String::from("remove 3 lines"))
        .on_slide(SlideRef {
            number: 1,
            id: Some(Identifier::new("intro").unwrap()),
            master: Some(Identifier::new("bullets").unwrap()),
        })
    }

    #[test]
    fn spans_become_byte_ranges() {
        assert_eq!(range(DECK, Span::line(3, 5)), 9..14);
        assert_eq!(range(DECK, Span::line(1, 1)), 0..1);
        assert_eq!(range(DECK, Span::line(9, 1)), DECK.len()..DECK.len());
    }

    #[test]
    fn each_location_uses_its_own_source_in_both_formats() {
        use sivi_core::span::Source;

        let sources = Sources {
            deck_path: "deck.md",
            deck_text: DECK,
            theme_label: "theme.toml",
            theme_text: "[page]\nwidth = 0\n",
        };
        let deck = Span::line(3, 5);
        let theme = Span::line(2, 5).in_source(Source::Theme);
        let parent = Span::line(2, 6).in_source(Source::ParentTheme(sivi_theme::PLAIN_NAME));
        for (a, b, path, other) in [
            (deck, theme, "deck.md", "theme.toml"),
            (theme, deck, "theme.toml", "deck.md"),
        ] {
            let faults = [Diagnostic::new(Code::ThemeSchema, String::from("conflict"))
                .at(a, String::from("setting"))
                .also_at(b, String::from("other setting"))
                .also_at(parent, String::from("inherited"))];
            let text = human(&faults, &sources, false);
            assert!(text.contains(&format!("--> {path}:")));
            for part in [
                "deck.md:3:1",
                "- one",
                "theme.toml:2:1",
                "width = 0",
                "plain:2:1",
                "schema = 1",
            ] {
                assert!(text.contains(part), "{part} missing from {text}");
            }
            let value: serde_json::Value =
                serde_json::from_str(&json(&faults, &sources, None)).unwrap();
            let spans = &value["diagnostics"][0]["spans"];
            for (i, file) in [path, other, "plain"].into_iter().enumerate() {
                assert_eq!(spans[i]["file"], file);
                assert_eq!(spans[i]["primary"], i == 0);
            }
        }
    }

    #[test]
    fn error_and_warning_counts_choose_their_own_endings() {
        let warning = || Diagnostic::new(Code::EmptySlide, String::from("empty slide"));
        for (errors, warnings, expected) in [
            (0, 0, ""),
            (0, 1, "warning: 1 warning emitted\n"),
            (0, 2, "warning: 2 warnings emitted\n"),
            (1, 0, "error: aborting due to 1 error\n"),
            (2, 0, "error: aborting due to 2 errors\n"),
            (1, 1, "error: aborting due to 1 error; 1 warning emitted\n"),
            (2, 1, "error: aborting due to 2 errors; 1 warning emitted\n"),
            (1, 2, "error: aborting due to 1 error; 2 warnings emitted\n"),
            (
                2,
                2,
                "error: aborting due to 2 errors; 2 warnings emitted\n",
            ),
        ] {
            let mut diagnostics = vec![overflow(); errors];
            diagnostics.extend(vec![warning(); warnings]);
            assert_eq!(summary(&diagnostics), expected);
            diagnostics.reverse();
            assert_eq!(summary(&diagnostics), expected);
        }
    }

    #[test]
    fn the_human_rendering_shows_the_code_the_lines_the_notes_and_the_summary() {
        let sources = Sources {
            deck_path: "deck.md",
            deck_text: DECK,
            theme_label: "plain",
            theme_text: "",
        };
        let text = human(&[overflow()], &sources, false);
        assert!(
            text.contains("error[E0401]: content bound to slot `body`"),
            "{text}"
        );
        assert!(text.contains("deck.md:3:1"), "{text}");
        assert!(text.contains("- one"), "{text}");
        assert!(text.contains("content starts here"), "{text}");
        assert!(text.contains("and ends here"), "{text}");
        assert!(
            text.contains("note: slide 1 (`intro`), master `bullets`"),
            "{text}"
        );
        assert!(text.contains("note: content needs 406.8pt"), "{text}");
        assert!(text.contains("help: remove 3 lines"), "{text}");
        assert!(text.ends_with("error: aborting due to 1 error\n"), "{text}");
        assert_eq!(summary(&[]), "");
    }

    #[test]
    fn the_json_document_carries_every_field_of_a_diagnostic() {
        let sources = Sources {
            deck_path: "deck.md",
            deck_text: DECK,
            theme_label: "plain",
            theme_text: "",
        };
        let text = json(&[overflow()], &sources, None);
        let document: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(document["format"], "sivi.diagnostics");
        assert_eq!(document["version"], 1);
        assert_eq!(document["output"], serde_json::Value::Null);
        let diagnostic = &document["diagnostics"][0];
        assert_eq!(diagnostic["code"], "E0401");
        assert_eq!(diagnostic["severity"], "error");
        assert_eq!(diagnostic["slide"]["id"], "intro");
        assert_eq!(diagnostic["spans"][0]["start"]["line"], 3);
        assert_eq!(diagnostic["spans"][1]["primary"], false);
        assert_eq!(diagnostic["doc"], "docs/diagnostics.md#e0401");
        assert_eq!(diagnostic["helps"][0], "remove 3 lines");
    }

    #[test]
    fn carriage_returns_preserve_byte_ranges_and_printed_lines() {
        let mixed = "# Title\r\r\n- one\r- two\n";
        assert_eq!(range(mixed, Span::line(3, 5)), 10..15);
        assert_eq!(range(mixed, Span::line(4, 5)), 16..21);
        let lf = Sources {
            deck_text: DECK,
            ..Sources::default()
        };
        for styled in [true, false] {
            assert_eq!(
                human(
                    &[overflow()],
                    &Sources {
                        deck_text: mixed,
                        ..lf
                    },
                    styled
                ),
                human(&[overflow()], &lf, styled)
            );
        }
        let source = Sources {
            deck_text: "\u{fffd}\n\n---",
            ..lf
        };
        let malformed = Diagnostic::new(Code::NotUtf8, String::from("invalid input"))
            .at(Span::line(1, 1), String::from("bad byte"));
        assert!(human(&[malformed], &source, false).contains('\u{fffd}'));
        let tall = Diagnostic::new(Code::VerticalOverflow, String::from("overflow")).at(
            Span::new(LineColumn::new(1, 1), LineColumn::new(2, 1)),
            String::from("end"),
        );
        let message = human(&[tall], &source, false);
        assert!(!message.contains("3 |"), "{message}");
    }
}
