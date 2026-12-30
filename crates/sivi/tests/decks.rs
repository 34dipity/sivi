//! The fixture decks through the whole pipeline with the real Typst: what passes builds the same bytes twice, and what fails names its numbers.

use sivi::build::{Request, Sink, run};
use sivi_core::diagnostic::{Code, has_error};
use std::path::{Path, PathBuf};

/// Where the fixture decks live, relative to the crate.
const DECKS: &str = "../../fixtures/decks";
/// How many masters the plain theme has, each used once by the passing fixture.
const MASTERS: u32 = 15;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(DECKS)
        .join(name)
        .join("deck.md")
}

fn check(name: &str) -> sivi::build::Outcome {
    run(&Request {
        deck: &fixture(name),
        theme: None,
        sink: Sink::Nothing,
        timestamp: None,
        fonts_dir: None,
    })
}

fn check_flow(master: &str, body: &str) -> anyhow::Result<sivi::build::Outcome> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("deck.md");
    let heading = if master == "blank" {
        ""
    } else {
        "# Section\n\n"
    };
    let source =
        format!("---\ndefault_master: {master}\ntitle: Fit\nlang: en\n---\n{heading}{body}");
    sivi::publish::publish(
        &mut sivi::publish::Disk::default(),
        &path,
        source.as_bytes(),
    )?;
    Ok(run(&Request {
        deck: &path,
        theme: Some("plain"),
        sink: Sink::Nothing,
        timestamp: None,
        fonts_dir: None,
    }))
}

#[test]
fn a_trailing_blank_code_line_takes_the_same_space_as_a_printed_line() {
    for count in [11, 12] {
        for last in ["", "x"] {
            let lines = "let n = 1;\n".repeat(count);
            let outcome = check_flow("code", &format!("~~~rust\n{lines}{last}\n~~~\n")).unwrap();
            let error = outcome
                .diagnostics
                .iter()
                .find(|item| item.code == Code::VerticalOverflow);
            assert_eq!(error.is_some(), count == 12, "{count} before {last:?}");
            assert_eq!(outcome.product.is_some(), count == 11);
            if let Some(diagnostic) = error {
                assert!(diagnostic.message.contains("9.600pt"), "{diagnostic:?}");
            }
        }
    }
}

#[test]
fn inline_code_keeps_the_block_gap_and_the_list_gap() {
    for (body, by) in [
        ("`mono`\n\n".repeat(12), "6.400pt"),
        ("Text `mono` and 国\n\n".repeat(12), "6.400pt"),
        ("- `mono`\n".repeat(13), "16.000pt"),
        ("- Text `mono` and 国\n".repeat(13), "16.000pt"),
    ] {
        let result = check_flow("blank", &body).unwrap();
        let message = format!("content bound to slot `body` is {by} taller than its region");
        let error = result
            .diagnostics
            .iter()
            .find(|d| d.code == Code::VerticalOverflow);
        assert_eq!(error.map(|d| &d.message), Some(&message));
        assert_eq!(result.product, None);
    }
}

fn tagged_pdf(deck: &Path, theme: Option<&str>) -> Option<String> {
    let outcome = run(&Request {
        deck,
        theme,
        sink: Sink::Stdout,
        timestamp: None,
        fonts_dir: None,
    });
    assert!(outcome.product.is_some(), "{outcome:#?}");
    let bytes = outcome.product?.bytes?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Follow the document's child references in the compact PDFs that the pinned Typst exports.
fn reading_order(pdf: &str) -> Option<Vec<&str>> {
    let document = pdf.split_once("/Type/StructElem/S/Document/P ")?.1;
    let children = document.split_once("/K[")?.1.split_once(']')?.0;
    children
        .split_terminator(" 0 R")
        .map(|id| {
            let marker = format!("\n{} 0 obj\n<</Type/StructElem/S/", id.trim());
            let item = pdf.split_once(&marker)?.1;
            Some(item.split_once("/P ")?.0)
        })
        .collect()
}

fn themed_deck(source: &str, theme: &str) -> anyhow::Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &dir.path().join("deck.md"), source.as_bytes())?;
    sivi::publish::publish(&mut disk, &dir.path().join("theme.toml"), theme.as_bytes())?;
    Ok(dir)
}

fn picture_deck(body: &str, theme: &str) -> anyhow::Result<tempfile::TempDir> {
    let source = format!("---\ndefault_master: blank\ntitle: Tide\nlang: en\n---\n{body}\n");
    let dir = themed_deck(&source, theme)?;
    let png = include_bytes!("../../../fixtures/decks/warn-low-resolution/assets/coarse.png");
    sivi::publish::publish(
        &mut sivi::publish::Disk::default(),
        &dir.path().join("tide.png"),
        png,
    )?;
    Ok(dir)
}

fn check_deck(dir: &Path) -> sivi::build::Outcome {
    run(&Request {
        deck: &dir.join("deck.md"),
        theme: dir.to_str(),
        sink: Sink::Nothing,
        timestamp: None,
        fonts_dir: None,
    })
}

#[test]
fn the_decoder_reports_a_truncated_png_at_its_first_use() {
    let source = "---\ndefault_master: blank\ntitle: Tide\nlang: en\n---\n![Shore](bay.png)\n";
    let dir = themed_deck(source, sivi_theme::PLAIN).unwrap();
    let path = dir.path().join("bay.png");
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &path, b"\x89PNG\r\n\x1a\n").unwrap();
    let result = check_deck(dir.path());
    assert_eq!(result.diagnostics.len(), 1);
    let error = &result.diagnostics[0];
    assert_eq!(error.code, Code::ImageUnreadable);
    assert_eq!(error.primary.as_ref().unwrap().span.start.line, 6);
}

#[test]
fn a_letter_must_cross_the_sample_and_the_slot_on_the_same_side() {
    let source = "---\ndefault_master: title\ntitle: Ink\nlang: ja\n---\n# ḑ\n\n---\n# Ç\n\n---\n# Ǻ\n\n---\n# Å\n\n---\n# ÉÅÇgj国\n";
    for (align, expected) in [
        ("middle", None),
        ("bottom", Some((1, "bottom", "8.400pt"))),
        ("top", Some((3, "top", "11.872pt"))),
    ] {
        let theme =
            sivi_theme::STUDIO.replacen("valign = \"bottom\"", &format!("valign = \"{align}\""), 1);
        let dir = themed_deck(source, &theme).unwrap();
        let outcome = check_deck(dir.path());
        let errors = &outcome.diagnostics;
        assert_eq!(
            errors.len(),
            usize::from(expected.is_some()),
            "{align}: {errors:?}"
        );
        if let Some((slide, edge, by)) = expected {
            let error = &errors[0];
            assert_eq!(error.code, Code::VerticalOverflow);
            assert_eq!(error.slide.as_ref().unwrap().number, slide);
            for word in ["title", edge, by] {
                assert!(error.message.contains(word), "{error:?}");
            }
            assert_eq!(error.helps.len(), 1);
        }
        assert_eq!(outcome.product.is_some(), expected.is_none());
    }
}

#[test]
fn the_author_accent_can_cross_the_decor_box_on_two_slides() {
    let source =
        "---\ndefault_master: title\ntitle: Ink\nauthor: Ǻ\nlang: en\n---\n# Ç\n\n---\n# Ç\n";
    for (height, excess) in [
        ("28pt", None),
        ("22.948pt", None),
        ("22.946pt", Some("0.011pt")),
        ("22pt", Some("0.484pt")),
    ] {
        let theme = sivi_theme::STUDIO.replacen(
            "width = \"600pt\", height = \"28pt\"",
            &format!("width = \"600pt\", height = \"{height}\""),
            1,
        );
        let dir = themed_deck(source, &theme).unwrap();
        let outcome = check_deck(dir.path());
        assert_eq!(
            outcome.diagnostics.len(),
            usize::from(excess.is_some()),
            "{height}"
        );
        if let Some(by) = excess {
            let d = &outcome.diagnostics[0];
            assert_eq!(d.code, Code::DecorOverflow);
            assert_eq!(
                d.message,
                format!("the author in the decor extends {by} past the top of its box")
            );
            assert_eq!(d.helps, ["use a theme with more room for it"]);
        }
        assert_eq!(outcome.product.is_some(), excess.is_none());
    }
}

#[test]
fn layout_counts_the_items_and_code_lines_that_fit() {
    for count in [8, 9] {
        let outcome = check_flow("bullets", &"- Item\n".repeat(count)).unwrap();
        assert!(outcome.diagnostics.is_empty(), "{outcome:?}");
        assert!(outcome.product.is_some());
    }

    let code = format!("~~~rust\n{}~~~\n", "let x = 1;\n".repeat(15));
    for (master, body, note) in [
        ("bullets", "- Item\n".repeat(10), "9 of 10 list items fit"),
        ("bullets", "- Item\n".repeat(11), "9 of 11 list items fit"),
        ("code", code, "12 of 15 code lines fit"),
    ] {
        let outcome = check_flow(master, &body).unwrap();
        let codes: Vec<_> = outcome.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, [Code::VerticalOverflow], "{master}");
        assert_eq!(outcome.diagnostics[0].notes[1], note);
        assert!(outcome.product.is_none());
    }
}

#[test]
fn a_picture_that_fills_its_box_does_not_count_as_lines_of_text() {
    let dir = picture_deck("![Day](tide.png)", sivi_theme::PLAIN).unwrap();
    let outcome = check_deck(dir.path());
    let codes: Vec<_> = outcome.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::LowResolution]);
    assert!(outcome.product.is_some());
}

#[test]
fn pictures_share_space_on_either_side_of_a_caption() {
    let day = "![Day](tide.png)";
    let night = "![Night](tide.png)";
    for (body, width, order) in [
        (
            format!("{day}\n\nOne line."),
            "803.200pt",
            ["Figure", "P"].as_slice(),
        ),
        (format!("One line.\n\n{day}"), "803.200pt", &["P", "Figure"]),
        (
            format!("{day}\n\nOne line.\n\n{night}"),
            "387.200pt",
            &["Figure", "P", "Figure"],
        ),
        (
            format!("{day}\n\n{night}"),
            "425.600pt",
            &["Figure", "Figure"],
        ),
    ] {
        let dir = picture_deck(&body, sivi_theme::PLAIN).unwrap();
        let outcome = check_deck(dir.path());
        let images = body.matches("](tide.png)").count();
        assert_eq!(outcome.diagnostics.len(), images, "{outcome:#?}");
        for warning in outcome.diagnostics {
            assert_eq!(warning.code, Code::LowResolution);
            assert!(warning.notes[0].contains(width), "{warning:#?}");
        }
        let pdf = tagged_pdf(&dir.path().join("deck.md"), dir.path().to_str()).unwrap();
        assert_eq!(reading_order(&pdf).unwrap(), order);
        assert!(pdf.contains("/Alt(Day)"));
        assert_eq!(
            pdf.matches("/Alt(Night)").count(),
            body.matches("Night").count()
        );
    }
}

#[test]
fn a_split_keeps_each_picture_whole_at_the_limit_of_the_reserve() {
    let body = "![Day](tide.png)\n\nOne line.\n\n![Night](tide.png)";
    for (room, moving) in [
        ("62.389pt", Some(2)),
        ("62.390pt", Some(1)),
        ("100.789pt", Some(1)),
        ("100.790pt", None),
    ] {
        let theme =
            sivi_theme::PLAIN.replace("height = \"440pt\"", &format!("height = \"{room}\""));
        let dir = picture_deck(body, &theme).unwrap();
        let outcome = check_deck(dir.path());
        let mut other = outcome
            .diagnostics
            .iter()
            .filter(|d| d.code != Code::LowResolution);
        assert_eq!(outcome.product.is_none(), moving.is_some());
        if let Some(count) = moving {
            let error = other.next().unwrap();
            assert_eq!(error.code, Code::VerticalOverflow);
            assert!(error.notes[0].ends_with("content needs 100.800pt"));
            assert_eq!(
                error.helps[0],
                format!("move the last {count} of the 3 blocks to another slide")
            );
        }
        assert_eq!(other.count(), 0);
    }
}

#[test]
fn a_reused_raster_reports_both_printed_widths() {
    let header = "---\ndefault_master: figure\ntitle: Tide\nlang: en";
    let figure = "---\nmaster: figure\n---\n# Coast\n\n![Day](tide.png)";
    let full = "---\nmaster: image-full\n---\n![Night](tide.png)";
    let png = include_bytes!("../../../fixtures/decks/warn-low-resolution/assets/coarse.png");
    for (first, second, expected) in [
        (figure, full, [(1, 10, "552.000pt"), (2, 15, "1080.000pt")]),
        (full, figure, [(1, 8, "1080.000pt"), (2, 15, "552.000pt")]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deck.md");
        let mut disk = sivi::publish::Disk::default();
        let source = format!("{header}\n{first}\n\n{second}\n");
        sivi::publish::publish(&mut disk, &dir.path().join("tide.png"), png).unwrap();
        sivi::publish::publish(&mut disk, &path, source.as_bytes()).unwrap();
        let outcome = run(&Request {
            deck: &path,
            theme: Some("plain"),
            sink: Sink::Nothing,
            timestamp: None,
            fonts_dir: None,
        });
        assert_eq!(outcome.diagnostics.len(), expected.len());
        for (warning, (page, line, width)) in outcome.diagnostics.iter().zip(expected) {
            assert_eq!(warning.code, Code::LowResolution);
            assert_eq!(warning.slide.as_ref().unwrap().number, page);
            assert_eq!(warning.primary.as_ref().unwrap().span.start.line, line);
            assert!(warning.notes[0].contains(width));
        }
    }
}

#[test]
fn the_pdf_identifies_the_quotation_before_its_speaker() {
    let pdf = tagged_pdf(&fixture("pass-basic"), None).unwrap();
    let order = reading_order(&pdf).unwrap();
    assert!(order.ends_with(&["BlockQuote", "P"]));
}

#[test]
fn the_pdf_keeps_the_slide_image_and_the_number_in_the_body() {
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let source = b"---\ndefault_master: image-right\ntitle: One tide\nlang: en\n---\n\
        # One tide\n\n1\n\n![Tide 1](tide.svg)\n";
    let decor = r#"
[[masters.image-right.decor]]
kind = "image"
path = "tide.svg"
region = { x = "0pt", y = "0pt", width = "24pt", height = "24pt" }
"#;
    let theme = format!("{}{decor}", sivi_theme::PLAIN);
    let picture = fixture("pass-images")
        .with_file_name("assets")
        .join("tide.svg");
    let image = sivi::io::read(&picture).unwrap();
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &deck, source).unwrap();
    sivi::publish::publish(&mut disk, &dir.path().join("tide.svg"), &image).unwrap();
    sivi::publish::publish(&mut disk, &dir.path().join("theme.toml"), theme.as_bytes()).unwrap();

    let pdf = tagged_pdf(&deck, dir.path().to_str()).unwrap();
    assert_eq!(reading_order(&pdf).unwrap(), ["H1", "P", "Figure"]);
    assert_eq!(pdf.matches("/Type/StructElem/S/Figure/P ").count(), 1);
    assert!(pdf.contains("/Alt(Tide 1)"));
}

#[test]
fn the_first_title_keeps_its_byline_after_the_subtitle() {
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let source =
        b"---\ndefault_master: title\ntitle: Test\nauthor: Lee\ndate: 2026-10-13\nlang: en\n---\n\
        # One\n\nA caption\n\n---\n# Two\n\nAnother caption\n";
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &deck, source).unwrap();
    for theme in ["plain", "studio", "editorial"] {
        let pdf = tagged_pdf(&deck, Some(theme)).unwrap();
        assert_eq!(
            reading_order(&pdf).unwrap(),
            ["H1", "P", "P", "P", "H1", "P"]
        );
    }
    let pdf = tagged_pdf(&deck, Some("blank")).unwrap();
    assert_eq!(reading_order(&pdf).unwrap(), ["H1", "P", "H1", "P"]);
}

#[test]
fn unknown_default_and_slide_masters_point_to_distinct_settings() {
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let source = b"---\nlang: en\ndefault_master:   bank  \ntheme: plain\ntitle: Tide\n---\nid: first\n---\nOne.\n\n---\nid: mid\nmaster: bank\n---\nTwo.\n\n---\nid: last\n---\nThree.\n";
    sivi::publish::publish(&mut sivi::publish::Disk::default(), &deck, source).unwrap();
    let outcome = run(&Request {
        deck: &deck,
        theme: None,
        sink: Sink::Nothing,
        timestamp: None,
        fonts_dir: None,
    });
    assert_eq!(outcome.diagnostics.len(), 2);
    let default = &outcome.diagnostics[0];
    let explicit = &outcome.diagnostics[1];
    for error in [default, explicit] {
        assert_eq!(error.code, Code::UnknownMaster);
        assert_eq!(error.helps, ["did you mean `blank`?"]);
    }
    assert!(default.slide.is_none());
    let span = default.primary.as_ref().unwrap().span;
    assert_eq!((span.start.line, span.start.column), (3, 19));
    assert_eq!((span.end.line, span.end.column), (3, 22));
    assert_eq!(explicit.slide.as_ref().unwrap().number, 2);
}

#[test]
fn a_theme_lookup_points_only_to_the_selected_deck_value() {
    use sivi_core::span::{LineColumn, Span};
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let missing = dir.path().join("absent");
    let check = |theme| {
        run(&Request {
            deck: &deck,
            theme,
            sink: Sink::Nothing,
            timestamp: None,
            fonts_dir: None,
        })
    };
    for (theme, code) in [
        ("absent", Code::UnknownTheme),
        ("themes/absent", Code::ThemeFile),
    ] {
        let source = format!(
            "---\r\nlang: en\r\ntheme:   {theme}  \r\ntitle: Range\r\ndefault_master: blank\r\n---\r\nBody.\r\n"
        );
        sivi::publish::publish(
            &mut sivi::publish::Disk::default(),
            &deck,
            source.as_bytes(),
        )
        .unwrap();
        let found = check(None).diagnostics;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, code);
        assert_eq!(
            found[0].primary.as_ref().map(|label| label.span),
            Some(Span::new(
                LineColumn::new(3, 10),
                LineColumn::new(3, 9 + theme.len()),
            ))
        );
        let overridden = check(missing.to_str()).diagnostics;
        assert_eq!(overridden.len(), 1);
        assert_eq!(overridden[0].code, Code::ThemeFile);
        assert!(overridden[0].primary.is_none());
        assert_eq!(check(Some("plain")).diagnostics, Vec::new());
    }
}

#[test]
fn an_impossible_date_reports_its_value_once_and_preserves_the_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let output = dir.path().join("deck.pdf");
    let source = b"---\nlang: en\ntitle: Calendar\ntheme: plain\ndefault_master: blank\ndate: 2025-02-29\n---\nid: first\n---\nOne.\n\n---\nid: last\n---\nTwo.\n";
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &deck, source).unwrap();
    sivi::publish::publish(&mut disk, &output, b"%PDF-earlier").unwrap();
    let outcome = run(&Request {
        deck: &deck,
        theme: None,
        sink: Sink::File(output.clone()),
        timestamp: None,
        fonts_dir: None,
    });
    assert_eq!(outcome.failure, None);
    assert!(outcome.product.is_none());
    assert_eq!(sivi::io::read(&output).unwrap(), b"%PDF-earlier");
    let [error] = outcome.diagnostics.as_slice() else {
        panic!("expected a single date error");
    };
    assert_eq!(error.code, Code::InvalidValue);
    assert!(error.slide.is_none());
    let span = error.primary.as_ref().unwrap().span;
    assert_eq!((span.start.line, span.start.column), (6, 7));
    assert_eq!((span.end.line, span.end.column), (6, 16));
    assert!(
        error
            .helps
            .iter()
            .any(|help| help.contains("month") && help.contains("leap year"))
    );
}

#[test]
fn every_master_builds_once_each_to_the_same_bytes_twice() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("deck.pdf");
    let request = Request {
        deck: &fixture("pass-all-masters"),
        theme: None,
        sink: Sink::File(output.clone()),
        timestamp: None,
        fonts_dir: None,
    };
    let first = run(&request);
    assert!(!has_error(&first.diagnostics), "{:#?}", first.diagnostics);
    assert_eq!(first.failure, None);
    let product = first.product.unwrap();
    assert_eq!(product.pages, MASTERS);
    let bytes = sivi::io::read(&output).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let second = run(&request);
    assert_eq!(second.product.unwrap().sha256, product.sha256);
    assert_eq!(sivi::io::read(&output).unwrap(), bytes);
}

#[test]
fn a_body_that_overflows_is_refused_with_the_measured_excess_and_a_suggestion() {
    let outcome = check("fail-overflow-body");
    let overflow = outcome
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == Code::VerticalOverflow)
        .unwrap_or_else(|| panic!("{:#?}", outcome.diagnostics));
    assert!(
        overflow
            .message
            .starts_with("content bound to slot `body` is "),
        "{}",
        overflow.message
    );
    assert!(overflow.message.ends_with("pt taller than its region"));
    assert!(
        overflow.notes.iter().any(|note| note
            .starts_with("region 840.000pt × 324.000pt at (60.000pt, 156.000pt); content needs ")),
        "{:#?}",
        overflow.notes
    );
    assert_eq!(overflow.notes[1], "3 of 8 list items fit");
    assert!(
        overflow
            .helps
            .iter()
            .all(|help| !help.starts_with("remove "))
    );
    assert!(
        overflow
            .helps
            .iter()
            .any(|help| help == "shorten the content or split the slide"),
        "{:#?}",
        overflow.helps
    );
    assert_eq!(outcome.product, None);
}

#[test]
fn the_count_includes_wrapped_items_and_their_children() {
    let item = format!("- {} {}\n", "W".repeat(24), "N".repeat(23));
    for (master, body, note) in [
        ("bullets", item.repeat(5), "4 of 5 list items fit"),
        (
            "blank",
            "- First\n  - Child\n".repeat(7),
            "6 of 7 list items fit",
        ),
    ] {
        let result = check_flow(master, &body).unwrap();
        let error = result
            .diagnostics
            .iter()
            .find(|entry| entry.code == Code::VerticalOverflow)
            .unwrap();
        assert_eq!(error.notes[1], note, "{master}");
        assert_eq!(result.product, None);
    }
}

#[test]
fn code_lines_share_the_remaining_height_after_the_previous_block() {
    let mut lines = ["fn f() {}"; 13];
    for blank in [4, 8, 11] {
        lines[blank - 1] = "";
    }
    let plain = format!("~~~rust\n{}\n~~~\n", lines.join("\n"));
    let after_text = format!(
        "A brief introduction.\n\n~~~rust\n{}~~~\n",
        "fn f() {}\n".repeat(18)
    );
    for (master, body, note) in [
        ("code", plain, "12 of 13 code lines fit"),
        ("blank", after_text, "15 of 18 code lines fit"),
    ] {
        let result = check_flow(master, &body).unwrap();
        let error = result
            .diagnostics
            .iter()
            .find(|entry| entry.code == Code::VerticalOverflow)
            .unwrap();
        assert_eq!(error.notes[1], note, "{master}");
        assert_eq!(result.product, None);
    }
}

#[test]
fn only_complete_data_rows_count_below_the_header() {
    let row = format!("| {}| value |\n", "words ".repeat(16));
    let data = format!("| Source | Target |\n|---|---|\n{}", row.repeat(8));
    let tall = |count| {
        format!(
            "| {}| Name |\n|---|---|\n| A | B |\n| C | D |\n",
            "words ".repeat(count)
        )
    };
    for (body, note) in [
        (data, "7 of 8 table rows fit below the header"),
        (tall(145), "1 of 2 table rows fits below the header"),
        (tall(190), "0 of 2 table rows fit below the header"),
    ] {
        let result = check_flow("blank", &body).unwrap();
        let error = result
            .diagnostics
            .iter()
            .find(|entry| entry.code == Code::VerticalOverflow)
            .unwrap();
        assert_eq!(error.notes[1], note);
    }
}

fn table_deck(separator: &str, first: &str, second: &str) -> anyhow::Result<tempfile::TempDir> {
    titled_slide(&format!(
        "| A | B |\n| {separator} | {separator} |\n| {first} | {second} |\n| C | D |\n"
    ))
}

#[test]
fn master_advice_covers_only_the_blocks_that_fit_a_separate_slide() {
    fn advice(outcome: &sivi::build::Outcome) -> &[String] {
        &outcome
            .diagnostics
            .iter()
            .find(|d| d.code == Code::VerticalOverflow)
            .unwrap()
            .helps
    }
    let check = |body: &str| {
        let directory = titled_slide(body).unwrap();
        run(&Request {
            deck: &directory.path().join("deck.md"),
            theme: Some("plain"),
            sink: Sink::Nothing,
            timestamp: None,
            fonts_dir: None,
        })
    };
    let tall = "Word ".repeat(101);
    let first = check(&tall);
    let wide = check(&format!("{} {}", "W".repeat(96), "Word ".repeat(90)));
    let fallback = "shorten the content or split the slide";
    let offer = "try master `blank` with slot `body` (440.000pt high) on a separate slide for the blocks in `body`";
    assert!(advice(&first).iter().any(|help| help == offer));
    assert!(
        wide.diagnostics
            .iter()
            .any(|d| d.code == Code::HorizontalOverflow)
    );
    assert!(advice(&wide).iter().any(|help| help == fallback));
    assert!(advice(&wide).iter().all(|help| !help.contains("master")));
}

fn titled_slide(body: &str) -> anyhow::Result<tempfile::TempDir> {
    let directory = tempfile::tempdir()?;
    let source =
        format!("---\ndefault_master: bullets\ntitle: Table\nlang: en\n---\n# Widths\n\n{body}");
    sivi::publish::publish(
        &mut sivi::publish::Disk::default(),
        &directory.path().join("deck.md"),
        source.as_bytes(),
    )?;
    Ok(directory)
}

#[test]
fn the_pdf_tags_only_the_two_data_columns_in_each_row() {
    for (first, second) in [
        ("W".repeat(28), String::from("N")),
        ("i".repeat(28), "N".repeat(24)),
        ("WWWW ".repeat(7), "NNNN ".repeat(6)),
        (String::new(), String::new()),
        (
            "W".repeat(16),
            format!("{}{}", "N".repeat(16), "E".repeat(18)),
        ),
    ] {
        let directory = table_deck("---", &first, &second).unwrap();
        let path = directory.path().join("deck.md");
        let pdf = tagged_pdf(&path, Some("plain")).unwrap();
        assert_eq!(pdf.matches("/Type/StructElem/S/Table/P ").count(), 1);
        assert_eq!(pdf.matches("/Type/StructElem/S/TR/P ").count(), 3);
        assert_eq!(pdf.matches("/Type/StructElem/S/TH/P ").count(), 2);
        assert_eq!(pdf.matches("/Type/StructElem/S/TD/P ").count(), 4);
    }
}

#[test]
fn a_word_crossing_a_column_boundary_fails_in_every_alignment() {
    let cases = [
        ("W".repeat(28), "N".repeat(24), "114.305pt"),
        (
            "W".repeat(24),
            format!("{}{}", "N".repeat(9), "E".repeat(15)),
            "0.018pt",
        ),
    ];
    for (first, second, by) in cases {
        for align in [":---", ":---:", "---:"] {
            let directory = table_deck(align, &first, &second).unwrap();
            let outcome = run(&Request {
                deck: &directory.path().join("deck.md"),
                theme: Some("plain"),
                sink: Sink::Nothing,
                timestamp: None,
                fonts_dir: None,
            });
            let errors: Vec<_> = outcome
                .diagnostics
                .iter()
                .filter(|item| item.severity() == sivi_core::diagnostic::Severity::Error)
                .collect();
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].code, Code::HorizontalOverflow);
            assert!(errors[0].message.ends_with(by));
            assert!(outcome.product.is_none());
        }
    }
}

#[test]
fn a_wide_list_paragraph_points_only_to_its_item() {
    let head = "---\ntheme: plain\ndefault_master: bullets\ntitle: Items\nlang: en\n---\n# Items";
    let text = "W".repeat(80);
    let wide = text.as_str();
    for (parent, child, last, line) in [
        (wide, "B", "C", 9),
        ("A", wide, "C", 10),
        ("A", "B", wide, 11),
        (wide, wide, "C", 10),
        (wide, "B", wide, 9),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deck.md");
        let mut disk = sivi::publish::Disk::default();
        let source = format!("{head}\n\n- {parent}\n    1. {child}\n- {last}\n");
        sivi::publish::publish(&mut disk, &path, source.as_bytes()).unwrap();
        let outcome = run(&Request {
            deck: &path,
            theme: None,
            sink: Sink::Nothing,
            timestamp: None,
            fonts_dir: None,
        });
        assert_eq!(outcome.diagnostics.len(), 1);
        let error = &outcome.diagnostics[0];
        assert_eq!(error.code, Code::HorizontalOverflow);
        let span = error.primary.as_ref().unwrap().span;
        assert_eq!((span.start.line, span.end.line), (line, line));
        assert!(error.message.starts_with("a list item in slot "));
        assert!(error.helps.iter().all(|help| !help.contains("image")));
    }
}

#[test]
fn a_wide_table_entry_points_to_its_row_in_the_deck() {
    let directory = table_deck("---:", &"N".repeat(24), &"W".repeat(28)).unwrap();
    let outcome = run(&Request {
        deck: &directory.path().join("deck.md"),
        theme: Some("plain"),
        sink: Sink::Nothing,
        timestamp: None,
        fonts_dir: None,
    });
    let span = outcome
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == Code::HorizontalOverflow)
        .and_then(|diagnostic| diagnostic.primary.as_ref())
        .map(|label| label.span);
    assert_eq!(span.map(|s| (s.start.line, s.end.line)), Some((10, 10)));
}

#[test]
fn the_widest_overflow_identifies_a_table_cell_in_the_header_or_body() {
    let short = "W".repeat(26);
    let long = "W".repeat(32);
    let neighbor = "N".repeat(24);
    for (head, last, line) in [(&long, &short, 8), (&short, &long, 11)] {
        let directory = titled_slide(&format!(
            "| {head} | B |\n| --- | --- |\n| {short} | {neighbor} |\n| {last} | D |\n"
        ))
        .unwrap();
        let outcome = run(&Request {
            deck: &directory.path().join("deck.md"),
            theme: Some("plain"),
            sink: Sink::Nothing,
            timestamp: None,
            fonts_dir: None,
        });
        let mut errors = outcome
            .diagnostics
            .iter()
            .filter(|item| item.code == Code::HorizontalOverflow);
        let error = errors.next().unwrap();
        assert!(errors.next().is_none());
        assert_eq!(error.primary.as_ref().unwrap().span.start.line, line);
        assert!(error.message.starts_with("a table cell in slot "));
        assert!(error.helps.iter().all(|help| !help.contains("image")));
    }
}

#[test]
fn a_wide_code_line_does_not_push_the_last_line_out_of_the_slot() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("deck.md");
    let first = format!("{}end", "aaaaaaaaa ".repeat(8));
    for theme in sivi_theme::BUILTINS {
        let remaining = if theme.name == "editorial" { 10 } else { 11 };
        let rest = "short\n".repeat(remaining);
        let source = format!(
            "---\ndefault_master: code\ntitle: Code\nlang: en\n---\n# Code\n\n```\n{first}\n{rest}```\n"
        );
        sivi::publish::publish(
            &mut sivi::publish::Disk::default(),
            &path,
            source.as_bytes(),
        )
        .unwrap();
        let outcome = run(&Request {
            deck: &path,
            theme: Some(theme.name),
            sink: Sink::Nothing,
            timestamp: None,
            fonts_dir: None,
        });
        let found: Vec<_> = outcome
            .diagnostics
            .iter()
            .filter(|item| item.severity() == sivi_core::diagnostic::Severity::Error)
            .map(|item| item.code)
            .collect();
        assert_eq!(found, [Code::HorizontalOverflow]);
    }
}

#[test]
fn a_code_error_counts_blank_lines_and_preserves_tabs_and_internal_spaces() {
    let head = "---\ntheme: plain\ndefault_master: code\ntitle: Lines\nlang: en\n---\n# Lines";
    let tabbed = format!("{}\t  \n\n\t{}\t\n", "x".repeat(75), "w".repeat(72));
    let spaced = format!("\n{}z\t\n\n", "x ".repeat(38));
    for (text, line, width) in [(tabbed, 3, "820.800"), (spaced, 2, "831.600")] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deck.md");
        let mut disk = sivi::publish::Disk::default();
        let source = format!("{head}\n\n~~~rust\n{text}\n~~~\n");
        sivi::publish::publish(&mut disk, &path, source.as_bytes()).unwrap();
        let outcome = run(&Request {
            deck: &path,
            theme: None,
            sink: Sink::Nothing,
            timestamp: None,
            fonts_dir: None,
        });
        assert_eq!(outcome.diagnostics.len(), 1);
        let error = &outcome.diagnostics[0];
        assert_eq!(error.code, Code::HorizontalOverflow);
        assert_eq!(
            error.notes[0],
            format!("line {line} of the block needs {width}pt and has 816.000pt available")
        );
    }
}

#[test]
fn a_code_error_gives_the_measured_line_width_and_the_space_inside_the_padding() {
    let outcome = check("fail-code-width");
    let wide = outcome
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == Code::HorizontalOverflow)
        .unwrap_or_else(|| panic!("{:#?}", outcome.diagnostics));
    assert!(
        wide.message.starts_with("a code line in slot `code` is "),
        "{}",
        wide.message
    );
    assert_eq!(
        wide.notes[0],
        "line 2 of the block needs 1468.800pt and has 816.000pt available"
    );
}

#[test]
fn the_earlier_fixtures_still_pass_or_fail_as_their_names_say() {
    for name in [
        "pass-basic",
        "pass-japanese",
        "pass-marks",
        "pass-code-theme",
        "pass-palette",
        "pass-images",
    ] {
        let outcome = check(name);
        assert!(
            !has_error(&outcome.diagnostics),
            "{name}: {:#?}",
            outcome.diagnostics
        );
    }
    for name in ["fail-front-matter", "fail-html"] {
        let outcome = check(name);
        assert!(has_error(&outcome.diagnostics), "{name}");
    }
}

#[test]
fn the_pitch_diagnostic_and_its_catalog_entry_explain_the_same_limits() {
    let mut theme = sivi_theme::parse(sivi_theme::EDITORIAL).unwrap();
    let fonts = sivi_typst::fonts::LoadedFonts::bundled();
    assert_eq!(theme.code.font.primary().as_str(), "JetBrains Mono");
    theme.code.line_height = sivi_core::theme::Thousandths(1250);
    let diagnostics = sivi::fonts::tight_lines(&theme, &fonts);
    assert_eq!(diagnostics.len(), 1);
    let error = &diagnostics[0];
    assert_eq!(error.code, Code::LineHeightBelowFace);
    let heading = format!("## {}\n", error.code.as_str());
    let entry = include_str!("../../../docs/diagnostics.md")
        .split_once(&heading)
        .unwrap()
        .1
        .split("\n## ")
        .next()
        .unwrap();
    for limit in ["one em", "sample"] {
        assert!(error.notes[0].contains(limit));
        assert!(entry.contains(limit));
    }
}

#[test]
fn catalog_entries_explain_the_refusals_of_the_plain_theme() {
    use Code::{CapacityExceeded, NoSlotForBlock, RequiredSlotEmpty, SectionCount, TitlePosition};
    let theme = sivi_theme::parse(sivi_theme::PLAIN).unwrap();
    let deep = "# Title\n\n## A\n\n- One\n  - Two\n    - Three";
    let full = "# Title\n\n![A](a.png)\n\n![B](b.png)";
    let extra = "# Title\n\n## A\n\n## B\n\n## C";
    let cases = [
        (
            "comparison",
            "# Title\n\nText",
            NoSlotForBlock,
            "section heading",
        ),
        (
            "comparison",
            "# Title\n\n## A\n\n> Quote",
            NoSlotForBlock,
            "kind",
        ),
        ("comparison", extra, SectionCount, "sections"),
        ("comparison", deep, CapacityExceeded, "max_depth"),
        ("figure", full, CapacityExceeded, "max_blocks"),
        ("figure", "# Title", RequiredSlotEmpty, "required slot"),
        ("blank", "# Title", TitlePosition, "title slot"),
    ];
    for (master, body, code, rule) in cases {
        let source =
            format!("---\ndefault_master: {master}\ntitle: Binding\nlang: en\n---\n{body}\n");
        let deck = sivi_markdown::parse(source.as_bytes()).deck.unwrap();
        let errors = sivi_core::bind::bind(&deck, &theme).unwrap_err();
        assert_eq!(errors.len(), 1, "{master}: {body}");
        assert_eq!(errors[0].code, code);
        let header = format!("## {}\n", code.as_str());
        let entry = include_str!("../../../docs/diagnostics.md")
            .split_once(&header)
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        assert!(entry.contains(rule));
    }
}

#[test]
fn the_source_uses_the_same_edges_for_every_family_in_the_parsed_theme() {
    let bytes = sivi::io::read(&fixture("fail-code-width")).unwrap();
    let deck = sivi_markdown::parse(&bytes).deck.unwrap();
    for text in [sivi_theme::PLAIN, sivi_theme::STUDIO, sivi_theme::EDITORIAL] {
        let theme = sivi_theme::parse(text).unwrap();
        let (bound, emitted) = sivi_core::emit::compose(&deck, &theme).unwrap();
        assert_eq!(bound.slides().len(), deck.slides.len());
        let source = emitted.source.as_str();
        assert!(source.contains("top-edge: 0.88em, bottom-edge: -0.12em"));
        assert!(!source.contains("top-edge: \"ascender\""));
    }
}

fn linked_slides(failures: &[usize]) -> String {
    let slides: Vec<_> = [1, 2, 3, 0]
        .into_iter()
        .enumerate()
        .map(|(index, target)| {
            let master = if failures.contains(&index) {
                "missing"
            } else {
                "blank"
            };
            format!("id: p{index}\nmaster: {master}\n---\nSee [go](#p{target}).\n")
        })
        .collect();
    format!(
        "---\nlang: en\ntitle: Pages\n---\n{}",
        slides.join("\n---\n")
    )
}

#[test]
fn labels_keep_their_page_numbers_across_rejected_slides() {
    use sivi_core::bind::bind_for_preview;
    use sivi_core::measure::PageNumber;
    use sivi_core::protocol::SlideIndex;
    use sivi_core::report::Measured;
    use std::collections::BTreeSet;

    let theme = sivi_theme::parse(sivi_theme::PLAIN).unwrap();
    for failures in [&[][..], &[0], &[1, 2], &[3], &[0, 1, 2, 3]] {
        let text = linked_slides(failures);
        let deck = sivi_markdown::parse(text.as_bytes()).deck.unwrap();
        let (layouts, errors) = bind_for_preview(&deck, &theme, &BTreeSet::new());
        let numbers: Vec<_> = errors
            .iter()
            .map(|d| d.slide.as_ref().unwrap().number)
            .collect();
        let expected: Vec<_> = failures.iter().map(|i| i.strict_add(1)).collect();
        assert_eq!(numbers, expected);
        assert!(errors.iter().all(|d| d.code == Code::UnknownMaster));

        let emitted = layouts.typst_source().unwrap();
        let strict = sivi_core::emit::compose(&deck, &theme);
        let source = emitted.source.as_str();
        for (index, target) in [1, 2, 3, 0].into_iter().enumerate() {
            let link = format!("link(label(\"sivi-slide-{target}\"),");
            assert_eq!(source.contains(&link), !failures.contains(&index));
        }
        let world = sivi_typst::SiviWorld::new(source, Vec::new(), Vec::new()).unwrap();
        let compiled = sivi_typst::compile(&world).unwrap();
        let actual = sivi_typst::measure(&compiled.document, &emitted.expected).unwrap();
        assert_eq!(actual.pages.0, 4);
        assert_eq!(actual.slide_pages.len(), 4);
        for number in 0..4_u32 {
            assert!(
                actual
                    .slide_pages
                    .contains(&(SlideIndex(number), PageNumber(number.strict_add(1))))
            );
        }
        let diagnostics = layouts.diagnose(Measured {
            expected: &emitted.expected,
            measurement: &actual,
        });
        assert_eq!(diagnostics, []);
        if failures.is_empty() {
            let (bound, complete) = strict.unwrap();
            assert_eq!(complete, emitted);
            let measured = sivi_typst::measure(&compiled.document, &complete.expected).unwrap();
            assert_eq!(measured, actual);
            assert_eq!(
                bound.diagnose(Measured {
                    expected: &complete.expected,
                    measurement: &measured
                }),
                diagnostics
            );
        } else {
            assert_eq!(strict.unwrap_err(), errors);
        }
    }
}

#[test]
fn only_slides_with_a_usable_theme_and_master_reach_layout() {
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let source = b"---\ntheme: _\ndefault_master: Wrong\nlang: en\ntitle: Islands\n---\nInherit.\n\n---\nmaster: absent\n---\nSecond.\n\n---\nmaster: blank\n---\nThird.\n";
    sivi::publish::publish(&mut sivi::publish::Disk::default(), &deck, source).unwrap();
    for (theme, expected) in [(None, 2), (Some("plain"), 3)] {
        let request = Request {
            deck: &deck,
            theme,
            sink: Sink::Stdout,
            timestamp: None,
            fonts_dir: None,
        };
        let (outcome, pages) = sivi::build::judge(&request);
        assert_eq!(outcome.failure, None);
        assert!(outcome.product.is_none());
        assert!(pages.is_none());
        assert_eq!(outcome.diagnostics.len(), expected);
        let lines: Vec<_> = outcome
            .diagnostics
            .iter()
            .filter(|d| d.code == Code::InvalidValue)
            .map(|d| d.primary.as_ref().unwrap().span.start.line)
            .collect();
        assert_eq!(lines, [2, 3]);
        if theme.is_some() {
            let error = outcome
                .diagnostics
                .iter()
                .find(|d| d.code == Code::UnknownMaster)
                .unwrap();
            assert_eq!(error.slide.as_ref().unwrap().number, 2);
            assert_eq!(error.primary.as_ref().unwrap().span.start.line, 10);
        }
    }
}

#[test]
fn equivalent_paths_report_one_decoding_error_at_the_first_use() {
    let formats: [(&str, &[u8]); 2] = [
        ("svg", br#"<svg xmlns="http://www.w3.org/2000/svg">"#),
        ("png", b"\x89PNG\r\n\x1a\n"),
    ];
    for (extension, bytes) in formats {
        for (first, second) in [("images//", "images/"), ("images/", "images///")] {
            let name = format!("bay.{extension}");
            let deck = format!(
                "---\ndefault_master: figure\ntitle: Fog\nlang: en\n---\n\
                 id: shore\n---\n# Shore\n\n![Bay]({first}{name})\n\n\
                 ---\nid: inlet\n---\n# Inlet\n\n![Bay]({second}{name})\n\n\
                 ---\nmaster: code\n---\n# Tide\n\n~~~\n{}~~~\n",
                "wave\n".repeat(16)
            );
            let dir = themed_deck(&deck, sivi_theme::PLAIN).unwrap();
            let images = dir.path().join("images");
            sivi::io::create_dir_all(&images).unwrap();
            let mut disk = sivi::publish::Disk::default();
            sivi::publish::publish(&mut disk, &images.join(name), bytes).unwrap();
            let result = check_deck(dir.path());
            let codes: Vec<_> = result.diagnostics.iter().map(|d| d.code).collect();
            assert_eq!(codes, [Code::ImageUnreadable, Code::VerticalOverflow]);
            let error = &result.diagnostics[0];
            assert!(error.message.contains(&format!("{first}bay.{extension}")));
            assert_eq!(error.slide.as_ref().unwrap().number, 1);
            assert_eq!(error.primary.as_ref().unwrap().span.start.line, 10);
            assert_eq!(result.diagnostics[1].slide.as_ref().unwrap().number, 3);
        }
    }
}

#[test]
fn a_broken_image_does_not_hide_other_broken_images_or_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let pdf = dir.path().join("deck.pdf");
    let mut disk = sivi::publish::Disk::default();
    let linked = br#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20">
        <image href="unknown.svg" x="0" y="0" width="6" height="6"/>
        </svg>"#;
    let files: [(&str, &[u8]); 4] = [
        ("lake.png", b"\x89PNG\r\n\x1a\n"),
        ("bay.jpg", b"\xff\xd8\xff"),
        ("sand.svg", br#"<svg xmlns="http://www.w3.org/2000/svg">"#),
        ("chart.svg", linked),
    ];
    for (name, bytes) in files {
        sivi::publish::publish(&mut disk, &dir.path().join(name), bytes).unwrap();
    }
    sivi::publish::publish(&mut disk, &pdf, b"saved deck").unwrap();
    let pictures = files
        .into_iter()
        .chain([files[0]])
        .map(|(name, _)| format!("master: figure\n---\n# Shore\n\n![Shore]({name})"))
        .collect::<Vec<_>>()
        .join("\n\n---\n");
    let lines = "Wave\n".repeat(16);
    let source = format!(
        "---\ntitle: Coast\nlang: en\n---\n{pictures}\n\n---\nmaster: code\n---\n# Current\n\n~~~\n{lines}~~~\n"
    );
    sivi::publish::publish(&mut disk, &deck, source.as_bytes()).unwrap();
    let outcome = run(&Request {
        deck: &deck,
        theme: Some("plain"),
        sink: Sink::File(pdf.clone()),
        timestamp: None,
        fonts_dir: None,
    });
    assert_eq!(outcome.failure, None);
    assert!(outcome.product.is_none());
    assert_eq!(sivi::io::read(&pdf).unwrap(), b"saved deck");
    assert_eq!(outcome.diagnostics.len(), 5);
    for ((name, _), (slide, line)) in files.into_iter().zip([(1, 9), (2, 16), (3, 23), (4, 30)]) {
        let error = outcome
            .diagnostics
            .iter()
            .find(|d| d.message.contains(name))
            .unwrap();
        assert_eq!(error.code, Code::ImageUnreadable);
        assert_eq!(error.slide.as_ref().unwrap().number, slide);
        assert_eq!(error.primary.as_ref().unwrap().span.start.line, line);
        assert_eq!(error.helps, ["repair the image or replace the file"]);
    }
    let spill = outcome
        .diagnostics
        .iter()
        .find(|d| d.code == Code::VerticalOverflow)
        .unwrap();
    assert_eq!(spill.slide.as_ref().unwrap().number, 6);
}

#[test]
fn a_missing_image_keeps_other_slides_in_the_layout_check() {
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let pdf = dir.path().join("deck.pdf");
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &pdf, b"earlier PDF").unwrap();
    let html = "master: bullets\n---\n# Sky\n\n<aside>Cloud</aside>";
    let typo = "master: bullet\n---\n# Boats\n\n- Skiff";
    let missing = "master: figure\n---\n# Water\n\n![Bay](bay.png)";
    let fence = format!(
        "master: code\n---\n# Depth\n\n~~~\n{}~~~",
        "Wave\n".repeat(16)
    );
    for (parts, numbers, lines) in [
        (
            [html, typo, missing, fence.as_str()],
            [1, 2, 3, 4],
            [9, 12, 23, 30],
        ),
        (
            [fence.as_str(), missing, typo, html],
            [4, 3, 2, 1],
            [47, 36, 33, 9],
        ),
    ] {
        let source = format!(
            "---\ntitle: Coast\nlang: en\n---\n{}\n",
            parts.join("\n\n---\n")
        );
        sivi::publish::publish(&mut disk, &deck, source.as_bytes()).unwrap();
        let request = Request {
            deck: &deck,
            theme: Some("plain"),
            sink: Sink::File(pdf.clone()),
            timestamp: None,
            fonts_dir: None,
        };
        let (outcome, pages) = sivi::build::judge(&request);
        assert_eq!(outcome.failure, None);
        assert!(outcome.product.is_none());
        assert!(pages.is_none());
        assert_eq!(sivi::io::read(&pdf).unwrap(), b"earlier PDF");
        assert_eq!(outcome.diagnostics.len(), 4);
        let codes = [
            Code::HtmlBlock,
            Code::UnknownMaster,
            Code::ImageMissing,
            Code::VerticalOverflow,
        ];
        for ((code, number), line) in codes.into_iter().zip(numbers).zip(lines) {
            let fault = &outcome.diagnostics[number - 1];
            assert_eq!(fault.code, code);
            assert_eq!(fault.slide.as_ref().unwrap().number, number);
            assert_eq!(fault.primary.as_ref().unwrap().span.start.line, line);
        }
    }
}

/// Prints the generated Typst source and the measurement of a fixture, for a look at what the emitter wrote and the adapter read.
#[test]
#[ignore = "a tool for a person; run with --run-ignored only --no-capture"]
fn dump_the_source_and_the_measurement_of_a_fixture() {
    let bytes = sivi::io::read(&fixture("fail-code-width")).unwrap();
    let deck = sivi_markdown::parse(&bytes).deck.unwrap();
    let (theme, _) =
        sivi::themes::load(&sivi::themes::Choice::Builtin(String::from("plain")), None).unwrap();
    let (_, emitted) = sivi_core::emit::compose(&deck, &theme.theme).unwrap();
    eprintln!("{}", emitted.source);
    let world =
        sivi_typst::SiviWorld::new(emitted.source.as_str(), Vec::new(), Vec::new()).unwrap();
    let compiled = sivi_typst::compile(&world).unwrap();
    let measurement = sivi_typst::measure(&compiled.document, &emitted.expected).unwrap();
    eprintln!("{:#?}", emitted.expected);
    eprintln!("{:?}", measurement.regions);
    for leaf in &measurement.leaves {
        eprintln!("{leaf:?}");
    }
}
