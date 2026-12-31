//! The Markdown front end of sivi.
//!
//! It scans a deck into slides, parses each slide as CommonMark, and hands the core a slide model whose every block carries its source span.

pub mod convert;
pub mod scanner;

use sivi_core::diagnostic::{Code, Diagnostic, SlideRef, has_error};
use sivi_core::front_matter;
use sivi_core::ir::{Deck, Slide};
use sivi_core::span::{LineColumn, Span, line_end_offsets};
use sivi_core::text::Identifier;
use std::collections::BTreeSet;

/// The most bytes a deck may hold.
pub const DECK_LIMIT: usize = 4 * 1024 * 1024;

/// The most slides a deck may hold.
pub const SLIDE_LIMIT: usize = 1000;

/// What the front end made of a deck: the model when nothing is wrong, and every diagnostic either way.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Parsed {
    /// The deck, present only when no diagnostic is an error.
    pub deck: Option<Deck>,
    pub diagnostics: Vec<Diagnostic>,
}

/// The slides still available for layout after the reader reports a problem.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Draft {
    deck: Deck,
    excluded: BTreeSet<usize>,
    requires_theme: bool,
}

impl Draft {
    /// Every slide retains its original position so links can reach it.
    #[must_use]
    pub const fn deck(&self) -> &Deck {
        &self.deck
    }

    /// The zero-based positions of slides that need a page with only a marker.
    #[must_use]
    pub const fn excluded(&self) -> &BTreeSet<usize> {
        &self.excluded
    }

    /// Whether layout needs an explicit theme because the deck specified an invalid one.
    #[must_use]
    pub const fn requires_theme(&self) -> bool {
        self.requires_theme
    }
}

/// The reader's diagnostics and any slides available for layout.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Inspected {
    pub draft: Option<Draft>,
    pub diagnostics: Vec<Diagnostic>,
}

fn limit_exceeded(size: usize, limit: usize, unit: &str) -> Diagnostic {
    Diagnostic::new(
        Code::LimitExceeded,
        format!("the deck holds {size} {unit}, beyond the limit of {limit} {unit}"),
    )
    .help(String::from("split the deck, or move content out of it"))
}

fn not_utf8(text: &[u8], valid_up_to: usize) -> Diagnostic {
    let prefix = text.get(..valid_up_to).unwrap_or_default();
    let (line, start) = line_end_offsets(prefix).fold((1_usize, 0), |(line, _), next| {
        (line.saturating_add(1), next)
    });
    let column = prefix.len().saturating_sub(start).saturating_add(1);
    let point = LineColumn::new(line, column);
    Diagnostic::new(Code::NotUtf8, String::from("the deck is not UTF-8"))
        .at(
            Span::new(point, point),
            format!("the first byte that is not UTF-8 is at offset {valid_up_to}"),
        )
        .help(String::from(
            "save the deck as UTF-8 without a byte order mark",
        ))
}

fn slide_ref(slide: &Slide) -> SlideRef {
    SlideRef {
        number: slide.number,
        id: slide.id.clone(),
        master: slide.master.clone(),
    }
}

fn empty_slide(slide: &Slide) -> Diagnostic {
    Diagnostic::new(Code::EmptySlide, String::from("a slide with no content"))
        .at(slide.span, String::from("this slide is empty"))
        .help(String::from(
            "write the slide's content, or remove the separator that opens it",
        ))
        .on_slide(slide_ref(slide))
}

fn duplicate_id(slide: &Slide, id: &Identifier, first: &Slide) -> Diagnostic {
    Diagnostic::new(
        Code::DuplicateSlideId,
        format!("two slides share the id `{id}`"),
    )
    .at(
        slide.id_span.unwrap_or(slide.span),
        String::from("this slide carries the id again"),
    )
    .also_at(
        first.id_span.unwrap_or(first.span),
        String::from("this slide carries it first"),
    )
    .help(String::from("give each slide its own id"))
    .on_slide(slide_ref(slide))
}

fn unknown_slide_id(slide: &Slide, id: &Identifier, span: Span) -> Diagnostic {
    Diagnostic::new(
        Code::UnknownSlideId,
        format!("a link to `#{id}`, which no slide carries as its id"),
    )
    .at(span, String::from("this link names the slide"))
    .help(format!(
        "set `id: {id}` in the front matter of the slide the link should reach"
    ))
    .on_slide(slide_ref(slide))
}

/// The slide model of `input`, or every diagnostic that keeps it from being one.
#[must_use]
pub fn parse(input: &[u8]) -> Parsed {
    let Inspected { draft, diagnostics } = inspect(input);
    let deck = draft
        .filter(|_| !has_error(&diagnostics))
        .map(|draft| draft.deck);
    Parsed { deck, diagnostics }
}

/// Collects diagnostics while keeping the original slide numbers for layout.
#[must_use]
pub fn inspect(input: &[u8]) -> Inspected {
    let mut diagnostics = Vec::new();
    if input.len() > DECK_LIMIT {
        diagnostics.push(limit_exceeded(input.len(), DECK_LIMIT, "bytes"));
        return Inspected {
            draft: None,
            diagnostics,
        };
    }
    let text = match std::str::from_utf8(input) {
        Ok(text) => text,
        Err(error) => {
            diagnostics.push(not_utf8(input, error.valid_up_to()));
            return Inspected {
                draft: None,
                diagnostics,
            };
        }
    };
    inspect_text(text)
}

fn inspect_text(text: &str) -> Inspected {
    let (scan, mut excluded, keys) = scanner::with_rejected(text);
    let mut diagnostics = scan.diagnostics;
    let head = front_matter::read_head(&scan.head);
    diagnostics.extend(head.diagnostics);
    let invalid_default = keys.default_master && head.value.default_master.is_none();
    if scan.slides.len() > SLIDE_LIMIT {
        diagnostics.push(limit_exceeded(scan.slides.len(), SLIDE_LIMIT, "slides"));
    }
    if scan.slides.is_empty() {
        diagnostics.push(
            Diagnostic::new(Code::NoSlides, String::from("the deck holds no slide")).help(
                String::from("write the first slide after the head of the deck"),
            ),
        );
    }
    let mut slides = Vec::new();
    let mut links = Vec::new();
    for (index, raw) in scan.slides.iter().enumerate() {
        let meta = front_matter::read_slide(&raw.front);
        let converted = convert::convert(raw, index.saturating_add(1), meta.value);
        if has_error(&meta.diagnostics) || has_error(&converted.diagnostics) {
            excluded.insert(index);
        }
        diagnostics.extend(meta.diagnostics);
        let reference = slide_ref(&converted.slide);
        diagnostics.extend(
            converted
                .diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.on_slide(reference.clone())),
        );
        if !excluded.contains(&index)
            && converted.slide.blocks.is_empty()
            && converted.slide.notes.is_none()
        {
            diagnostics.push(empty_slide(&converted.slide));
        }
        links.push(converted.links);
        if invalid_default && converted.slide.master.is_none() {
            excluded.insert(index);
        }
        slides.push(converted.slide);
    }
    for (index, slide) in slides.iter().enumerate() {
        if let Some(id) = &slide.id
            && let Some(first) = slides
                .iter()
                .take(index)
                .find(|earlier| earlier.id.as_ref() == Some(id))
        {
            excluded.insert(index);
            diagnostics.push(duplicate_id(slide, id, first));
        }
    }
    for (index, (slide, slide_links)) in slides.iter().zip(&links).enumerate() {
        for (id, span) in slide_links {
            if !slides.iter().any(|target| target.id.as_ref() == Some(id)) {
                excluded.insert(index);
                diagnostics.push(unknown_slide_id(slide, id, *span));
            }
        }
    }
    let draft = (1..=SLIDE_LIMIT).contains(&slides.len()).then_some(Draft {
        requires_theme: keys.theme && head.value.theme.is_none(),
        deck: Deck {
            head: head.value,
            slides,
        },
        excluded,
    });
    Inspected { draft, diagnostics }
}

#[cfg(test)]
mod tests {
    use super::{DECK_LIMIT, Parsed, SLIDE_LIMIT, parse};
    use sivi_core::diagnostic::Code;
    use sivi_core::span::{LineColumn, Span};
    use sivi_core::text::Identifier;

    fn codes(parsed: &Parsed) -> Vec<Code> {
        parsed.diagnostics.iter().map(|d| d.code).collect()
    }

    #[test]
    fn an_invalid_theme_and_unsupported_blocks_name_the_accepted_forms() {
        let source = b"---\ntheme: /absolute\n---\n<!-- comment -->\n\n***\n";
        let parsed = parse(source);
        let messages: Vec<_> = parsed
            .diagnostics
            .iter()
            .map(|d| (d.code, d.message.as_str()))
            .collect();
        assert_eq!(
            messages,
            [
                (
                    Code::InvalidValue,
                    "`theme` is not a built-in theme name or a relative directory path with a slash, such as `themes/corp`"
                ),
                (Code::HtmlComment, "an HTML comment is not content"),
                (Code::ThematicBreak, "a thematic break is not content"),
            ]
        );
    }

    #[test]
    fn an_invalid_block_is_not_an_empty_slide() {
        for (source, code) in [
            ("<aside>Heading</aside>", Code::HtmlBlock),
            ("<!-- note -->", Code::HtmlComment),
            ("### Deep", Code::HeadingTooDeep),
            ("master: Invalid\n---\n", Code::InvalidValue),
            ("master: blank\n", Code::UnclosedFrontMatter),
        ] {
            assert_eq!(codes(&parse(source.as_bytes())), vec![code], "{source}");
        }
        assert_eq!(codes(&parse(b"\n")), [Code::EmptySlide]);
    }

    #[test]
    fn only_implicit_slides_depend_on_an_invalid_default() {
        for field in [
            "default_master: Bad",
            "default_master:",
            "default_master:blank",
        ] {
            let text =
                format!("---\n{field}\n---\nOne.\n\n---\nmaster: blank\n---\nTwo.\n\n---\nThree.");
            let result = super::inspect(text.as_bytes());
            assert_eq!(result.diagnostics.len(), 1, "{field}");
            let draft = result.draft.unwrap();
            assert_eq!(draft.deck().slides.len(), 3);
            assert_eq!(draft.excluded(), &[0, 2].into(), "{field}");
            assert!(parse(text.as_bytes()).deck.is_none());
        }
    }

    #[test]
    fn a_link_to_a_rejected_slide_still_has_a_target() {
        for (middle, code) in [
            ("id: middle\n---\n<aside>Bad</aside>\n", Code::HtmlBlock),
            ("id: middle\nUnclosed.\n", Code::UnclosedFrontMatter),
            ("id: middle\n---\nUnderlined.", Code::SetextHeading),
            ("id: middle\n---\n[Lost](#absent)\n", Code::UnknownSlideId),
        ] {
            let text =
                format!("See [middle](#middle).\n\n---\n{middle}\n---\nid: last\n---\nLast.");
            let strict = parse(text.as_bytes());
            assert!(strict.deck.is_none());
            assert_eq!(codes(&strict), [code], "{middle}");
            let result = super::inspect(text.as_bytes());
            let draft = result.draft.unwrap();
            assert_eq!(draft.excluded(), &[1].into());
            let slides = &draft.deck().slides;
            assert_eq!(slides.len(), 3);
            assert_eq!(
                slides[1].id.as_ref().map(Identifier::as_str),
                Some("middle")
            );
            assert_eq!(slides[2].number, 3);
        }
    }

    #[test]
    fn repeated_ids_exclude_only_the_later_occurrences() {
        let text = b"id: same\n---\nOne.\n\n---\nid: same\n---\nTwo.\n\n---\nSee [one](#same).";
        let result = super::inspect(text);
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].code, Code::DuplicateSlideId);
        assert_eq!(result.draft.unwrap().excluded(), &[1].into());
    }

    #[test]
    fn a_failed_theme_needs_an_override_unless_a_valid_choice_survives() {
        for (settings, required) in [
            ("theme: /bad", true),
            ("theme:", true),
            ("theme:plain", true),
            ("theme: /bad\ntheme: plain", true),
            ("theme: plain\ntheme: /bad", false),
            ("default_master: blank", false),
        ] {
            let text = format!("---\n{settings}\n---\nOne.");
            let draft = super::inspect(text.as_bytes()).draft.unwrap();
            assert_eq!(draft.requires_theme(), required, "{settings}");
            assert!(draft.excluded().is_empty());
        }
    }

    #[test]
    fn only_a_deck_within_the_input_limits_can_produce_a_draft() {
        for input in [
            b"".as_slice(),
            b"\xff",
            &vec![b'a'; DECK_LIMIT.saturating_add(1)],
        ] {
            assert!(super::inspect(input).draft.is_none());
        }
    }

    #[test]
    fn line_endings_move_neither_a_code_fence_nor_the_next_slide() {
        let source = "---\nlang: ja\ndefault_master: blank\n---\n~~~\n\t円\n---\n~~~\n\n---\nid: two\n---\n二";
        let expected = parse(source.as_bytes());
        assert_eq!(expected.deck.as_ref().unwrap().slides.len(), 2);
        for ending in ["\r", "\r\n", "\n"] {
            let mut bytes = source.replace('\n', ending).into_bytes();
            assert_eq!(parse(&bytes), expected);
            let offset = bytes.len();
            bytes.push(0xff);
            let invalid = parse(&bytes);
            let label = invalid.diagnostics[0].primary.as_ref().unwrap();
            assert_eq!(label.span.start.line, 13);
            assert!(label.text.ends_with(&offset.to_string()));
        }
        let invalid = parse(b"\r\r\n\n\xff");
        assert_eq!(
            invalid.diagnostics[0]
                .primary
                .as_ref()
                .unwrap()
                .span
                .start
                .line,
            4
        );
    }

    #[test]
    fn a_whole_deck_reads_into_its_head_and_slides() {
        let parsed = parse(b"---\ntitle: Deck\ndefault_master: bullets\n---\nid: one\n---\n# One\n\nSee [two](#two).\n\n---\nid: two\n---\n# Two\n");
        assert_eq!(codes(&parsed), Vec::<Code>::new());
        let deck = parsed.deck.unwrap();
        assert_eq!(
            deck.head.title.map(|title| String::from(title.as_str())),
            Some(String::from("Deck"))
        );
        assert_eq!(deck.slides.len(), 2);
        assert_eq!(deck.slides[1].number, 2);
        assert_eq!(
            deck.slides[1].id.as_ref().map(Identifier::as_str),
            Some("two")
        );
    }

    #[test]
    fn deck_level_breaches_are_named_and_keep_the_model_back() {
        assert_eq!(codes(&parse(b"")), vec![Code::NoSlides]);
        assert_eq!(codes(&parse(b"\xff\xfe")), vec![Code::NotUtf8]);
        let utf8 = parse(b"# A\n\xff");
        assert_eq!(
            utf8.diagnostics[0]
                .primary
                .as_ref()
                .map(|label| label.span.start.line),
            Some(2)
        );
        let empty = parse(b"# A\n\n---\n\n---\n# B\n");
        assert_eq!(codes(&empty), vec![Code::EmptySlide]);
        assert!(empty.deck.is_some());
        assert_eq!(
            empty.diagnostics[0]
                .slide
                .as_ref()
                .map(|slide| slide.number),
            Some(2)
        );
        let ids = parse(b"id: a\n---\n# One\n\n---\nid: a\n---\n# Two\n\n[x](#b)\n");
        assert_eq!(
            codes(&ids),
            vec![Code::DuplicateSlideId, Code::UnknownSlideId]
        );
        assert!(ids.deck.is_none());
        let head = parse(b"---\nmaster: x\n---\n# A\n");
        assert_eq!(codes(&head), vec![Code::UnknownKey]);
        assert!(head.deck.is_none());
    }

    #[test]
    fn a_slide_retains_the_ranges_of_its_master_and_id() {
        let parsed = parse(b"---\nlang: ja\n---\nmaster:   page  \nid: first\n---\nHello");
        assert_eq!(codes(&parsed), Vec::<Code>::new());
        let deck = parsed.deck.unwrap();
        let slide = &deck.slides[0];
        assert_eq!(slide.master.as_ref().map(Identifier::as_str), Some("page"));
        assert_eq!(
            slide.master_span,
            Some(Span::new(LineColumn::new(4, 11), LineColumn::new(4, 14)))
        );
        assert_eq!(slide.id.as_ref().map(Identifier::as_str), Some("first"));
        assert_eq!(
            slide.id_span,
            Some(Span::new(LineColumn::new(5, 5), LineColumn::new(5, 9)))
        );
    }

    #[test]
    fn repeated_ids_point_to_the_first_value_even_when_another_key_fails() {
        let source = "---\nlang: en\n---\nid:   day  \nmaster: Upper\n---\nA\n\n---\nmaster: blank\nid: day\n---\nB\n\n---\nid:  day\nid: after\n---\nC";
        let parsed = parse(source.as_bytes());
        for ending in ["\r", "\r\n"] {
            assert_eq!(parse(source.replace('\n', ending).as_bytes()), parsed);
        }
        let at = |line, first, last| {
            Span::new(LineColumn::new(line, first), LineColumn::new(line, last))
        };
        let first = at(4, 7, 9);
        let repeated: Vec<_> = parsed
            .diagnostics
            .iter()
            .filter(|item| item.code == Code::DuplicateSlideId)
            .map(|item| {
                (
                    item.slide.as_ref().unwrap().number,
                    item.primary.as_ref().unwrap().span,
                    item.secondary[0].span,
                )
            })
            .collect();
        assert_eq!(
            repeated,
            vec![(2, at(11, 5, 7), first), (3, at(16, 6, 8), first)]
        );
        assert!(codes(&parsed).contains(&Code::InvalidValue));
        assert!(codes(&parsed).contains(&Code::DuplicateKey));
    }

    #[test]
    fn a_bad_master_preserves_the_slide_id_for_links_and_duplicates() {
        for fields in ["master: Xx\nid: p1", "id: p1\nmaster: Xx"] {
            let first = format!("{fields}\n---\nFirst.\n\n---\n");
            let linked = parse(format!("{first}Read [one](#p1).\n").as_bytes());
            assert_eq!(codes(&linked), vec![Code::InvalidValue]);
            assert!(linked.deck.is_none());

            let repeated = parse(format!("{first}id: p1\n---\nRead [two](#p2).\n").as_bytes());
            assert_eq!(
                codes(&repeated),
                vec![
                    Code::InvalidValue,
                    Code::DuplicateSlideId,
                    Code::UnknownSlideId,
                ]
            );
            assert!(repeated.deck.is_none());
        }
    }

    /// The deck limit the documents promise, in bytes.
    const FOUR_MEBIBYTES: usize = 4_194_304;

    fn slides(count: usize) -> String {
        let slides: Vec<&str> = (0..count).map(|_| "# A\n").collect();
        slides.join("\n---\n")
    }

    #[test]
    fn exceeding_the_byte_limit_reports_both_sizes_in_bytes() {
        let big = vec![b'a'; DECK_LIMIT.saturating_add(1)];
        let parsed = parse(&big);
        assert_eq!(codes(&parsed), vec![Code::LimitExceeded]);
        assert_eq!(
            parsed.diagnostics[0].message,
            "the deck holds 4194305 bytes, beyond the limit of 4194304 bytes"
        );
    }

    #[test]
    #[cfg_attr(miri, ignore = "a deck at the byte limit parses in minutes under Miri")]
    fn a_deck_at_its_byte_limit_still_parses() {
        assert_eq!(DECK_LIMIT, FOUR_MEBIBYTES);
        let full = parse(&vec![b'a'; DECK_LIMIT]);
        assert_eq!(codes(&full), Vec::<Code>::new());
        assert!(full.deck.is_some());
    }

    #[test]
    #[cfg_attr(miri, ignore = "a thousand slides parse in minutes under Miri")]
    fn a_deck_at_its_slide_limit_still_parses_and_one_more_slide_is_refused() {
        let full = parse(slides(SLIDE_LIMIT).as_bytes());
        assert_eq!(codes(&full), Vec::<Code>::new());
        assert_eq!(full.deck.map(|deck| deck.slides.len()), Some(SLIDE_LIMIT));
        let extra = slides(SLIDE_LIMIT.saturating_add(1));
        assert!(super::inspect(extra.as_bytes()).draft.is_none());
        let beyond = parse(extra.as_bytes());
        assert_eq!(codes(&beyond), vec![Code::LimitExceeded]);
        let error = &beyond.diagnostics[0];
        assert_eq!(
            error.message,
            "the deck holds 1001 slides, beyond the limit of 1000 slides"
        );
        assert_eq!(error.notes, Vec::<String>::new());
    }
}
