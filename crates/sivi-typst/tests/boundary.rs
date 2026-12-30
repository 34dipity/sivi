//! The assumptions sivi makes about Typst, each checked against the real compiler on every run.
//!
//! `docs/verification/typst-boundary.md` names every test here beside the assumption it keeps.

use sivi_core::length::{EPSILON, Length, MILLIPOINTS_PER_POINT, Point, Rect, Size};
use sivi_core::mark_rules::OPAQUE;
use sivi_core::measure::{
    Expected, ExpectedBox, ExpectedRegion, Held, ItemKind, Leaf, Measurement, PageCount,
    PageNumber, Paint as Shown, Tint,
};
use sivi_core::protocol::{BoxIndex, RegionIndex, SlideIndex};
use sivi_core::syntax_theme::{FUNCTIONS, KEYWORDS, PALETTE_SIZE, Scheme, Variant};
use sivi_core::theme::Color;
use sivi_typst::world::Asset;
use sivi_typst::{
    CompileError, Compiled, PdfSettings, ReadBackError, SiviWorld, UtcTimestamp, compile, export,
    measure,
};
use typst::layout::Abs;
use typst::layout::{Frame, FrameItem};
use typst::visualize::Paint;

/// A page without margins whose text boxes cover the whole ink of every glyph, as the emitter sets them.
const PAGE: &str = "#set page(width: 300pt, height: 200pt, margin: 0pt)\n#set text(font: \"BIZ UDPGothic\", size: 12pt, top-edge: \"bounds\", bottom-edge: \"bounds\")\n#show raw: set text(font: \"JetBrains Mono\")\n";

const fn pt(points: i64) -> Length {
    Length::from_millipoints(points.saturating_mul(MILLIPOINTS_PER_POINT))
}

const fn region(slide: u32, index: u32) -> ExpectedRegion {
    ExpectedRegion {
        slide: SlideIndex(slide),
        region: RegionIndex(index),
    }
}

const fn rect(x: i64, y: i64, width: i64, height: i64) -> Rect {
    Rect::new(
        Point { x: pt(x), y: pt(y) },
        Size {
            width: pt(width),
            height: pt(height),
        },
    )
}

/// What the adapter must read back from a document of `slides` slides with `regions` and no other box.
fn expecting(slides: u32, regions: Vec<ExpectedRegion>) -> Expected {
    Expected {
        slides,
        regions,
        ..Expected::default()
    }
}

/// A slide marker followed by one placed region at `(x, y, width)` whose parts are measured as the emitter will measure them.
fn scaffold(slide: u32, region: u32, place: (i64, i64, i64), parts: &[&str]) -> String {
    let (x, y, width) = place;
    let parts_source = parts
        .iter()
        .map(|part| format!("[{part}]"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "#metadata((slide: {slide})) <sivi-slide-{slide}>\n\
         #place(top + left, dx: {x}pt, dy: {y}pt, block(width: {width}pt, {{\n\
           let parts = ({parts_source},)\n\
           let body = parts.join()\n\
           context {{\n\
             let m = measure(width: {width}pt, body)\n\
             [#metadata((required: m.height)) <sivi-m-{slide}-{region}>]\n\
           }}\n\
           body\n\
         }}))\n"
    )
}

fn build(source: &str) -> Result<Compiled, CompileError> {
    let world = SiviWorld::new(source, Vec::new(), Vec::new()).map_err(|error| {
        CompileError::Typst(vec![sivi_typst::Diagnostic {
            message: error.to_string(),
            range: None,
            hints: Vec::new(),
        }])
    })?;
    compile(&world)
}

#[test]
fn typst_recovers_the_original_text_from_each_string_literal() {
    use sivi_core::escape_rules::string_literal;
    use typst::foundations::{Label, Selector, Value};
    use typst::introspection::{Introspector, MetadataElem};
    use typst::utils::PicoStr;

    let controls: String = (u8::MIN..=u8::MAX)
        .map(char::from)
        .filter(|ch| ch.is_control())
        .collect();
    for text in [
        "",
        "quotes \" and backslashes \\",
        "#strong[title] *text* <label> @ref $x$",
        "日本語の「引用」、e\u{301} \u{1f980}",
        "first\r\nsecond\tthird",
        controls.as_str(),
    ] {
        let source = format!("#metadata({}) <sample>", string_literal(text));
        let compiled = build(&source).unwrap();
        let label = Label::new(PicoStr::intern("sample")).unwrap();
        let matches = compiled
            .document
            .introspector()
            .query(&Selector::Label(label));
        let [marker] = matches.as_slice() else {
            panic!("expected a single marker for {text:?}");
        };
        let metadata = marker.to_packed::<MetadataElem>().unwrap();
        assert_eq!(metadata.value, Value::Str(text.into()));
    }
}

#[test]
fn measure_at_the_region_width_reports_the_full_stack_height() {
    let source = format!(
        "{PAGE}{}",
        scaffold(
            0,
            0,
            (10, 10, 200),
            &["#lorem(20)", "#lorem(20)", "#lorem(20)"]
        )
    );
    let compiled = build(&source).unwrap();
    let expected = expecting(1, vec![region(0, 0)]);
    let result = measure(&compiled.document, &expected);
    assert_eq!(result.as_ref().map(|m| m.regions.len()), Ok(1));
    let measurement = result.unwrap();
    let [region] = measurement.regions.as_slice() else {
        panic!("one region")
    };
    assert!(region.required > pt(50), "{}", region.required);
    assert_eq!(measurement.pages, PageCount(1));
    assert_eq!(measurement.slide_pages, [(SlideIndex(0), PageNumber(1))]);
    assert!(compiled.warnings.is_empty(), "{:?}", compiled.warnings);
}

#[test]
fn japanese_text_wraps_at_the_region_width_without_spaces() {
    let text = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。";
    let source = format!(
        "{PAGE}#set text(lang: \"ja\")\n{}",
        scaffold(0, 0, (10, 10, 200), &[text])
    );
    let compiled = build(&source).unwrap();
    let expected = expecting(1, vec![region(0, 0)]);
    let measurement = measure(&compiled.document, &expected).unwrap();
    let required = measurement.regions[0].required;
    let two_lines = pt(24);
    assert!(required > two_lines, "{required}");
    assert!(
        measurement.missing_glyphs.is_empty(),
        "{:?}",
        measurement.missing_glyphs
    );
}

#[test]
fn a_placed_region_that_overflows_the_page_never_adds_a_page() {
    let source = format!("{PAGE}{}", scaffold(0, 0, (10, 10, 200), &["#lorem(400)"]));
    let compiled = build(&source).unwrap();
    let expected = expecting(1, vec![region(0, 0)]);
    let measurement = measure(&compiled.document, &expected).unwrap();
    assert_eq!(measurement.pages, PageCount(1));
    assert!(measurement.regions[0].required > pt(200));
    let lowest = measurement
        .leaves
        .iter()
        .filter(|leaf| leaf.kind == ItemKind::Text)
        .map(|leaf| leaf.bounds.bottom().unwrap())
        .max()
        .unwrap();
    assert!(lowest > pt(200), "{lowest}");
}

#[test]
fn each_slide_marker_lands_on_its_own_page() {
    let source = format!(
        "{PAGE}{}#pagebreak()\n{}",
        scaffold(0, 0, (10, 10, 200), &["#lorem(5)"]),
        scaffold(1, 0, (10, 10, 200), &["#lorem(5)"])
    );
    let compiled = build(&source).unwrap();
    let regions = [0, 1].map(|slide| region(slide, 0));
    let expected = expecting(2, regions.to_vec());
    let measurement = measure(&compiled.document, &expected).unwrap();
    assert_eq!(measurement.pages, PageCount(2));
    assert_eq!(
        measurement.slide_pages,
        [
            (SlideIndex(0), PageNumber(1)),
            (SlideIndex(1), PageNumber(2))
        ]
    );
    assert!(
        measurement
            .leaves
            .iter()
            .any(|leaf| leaf.page == PageNumber(2))
    );
}

#[test]
fn text_leaves_land_inside_the_region_that_placed_them() {
    let source = format!("{PAGE}{}", scaffold(0, 0, (100, 50, 150), &["#lorem(3)"]));
    let compiled = build(&source).unwrap();
    let expected = expecting(1, vec![region(0, 0)]);
    let measurement = measure(&compiled.document, &expected).unwrap();
    let texts: Vec<_> = measurement
        .leaves
        .iter()
        .filter(|leaf| leaf.kind == ItemKind::Text)
        .collect();
    assert_ne!(texts.len(), 0);
    for leaf in texts {
        assert!(leaf.bounds.origin.x >= pt(100), "{:?}", leaf.bounds);
        assert!(leaf.bounds.origin.y >= pt(50), "{:?}", leaf.bounds);
        assert!(leaf.bounds.right().unwrap() <= pt(250), "{:?}", leaf.bounds);
        assert!(
            leaf.bounds.bottom().unwrap() <= pt(150),
            "{:?}",
            leaf.bounds
        );
    }
}

#[test]
fn the_parent_paragraph_stops_before_the_nested_list() {
    let body = r#"#set text(font: "BIZ UDPGothic", size: 10pt, top-edge: 8pt, bottom-edge: -2pt)
#set par(leading: 5pt, spacing: 0pt)
#block(width: 200pt, list(spacing: 7pt, tight: true,
  list.item([#box(width: 100%, text("A") + linebreak() + text("B")) <sivi-b-1>] +
    enum(spacing: 7pt, tight: true,
      enum.item([#block(width: 100%, [C]) <sivi-b-2>]),
      enum.item([#block(width: 100%, [D]) <sivi-b-3>]),
    )),
  list.item([#block(width: 100%, [E]) <sivi-b-4>]),
)) <sivi-b-0>"#;
    let compiled = build(&format!("{PAGE}{body}")).unwrap();
    let found = sivi_typst::frames::read(&compiled.document).unwrap();
    let positions: Vec<_> = found
        .boxes
        .values()
        .map(|placed| (placed.frame.origin.y, placed.frame.size.height))
        .collect();
    assert_eq!(
        positions,
        vec![
            (pt(0), pt(76)),
            (pt(0), pt(25)),
            (pt(32), pt(10)),
            (pt(49), pt(10)),
            (pt(66), pt(10)),
        ]
    );
}

#[test]
fn raw_line_labels_follow_typst_line_breaks() {
    let breaks = [
        r"\u{a}",
        r"\u{b}",
        r"\u{c}",
        r"\u{d}",
        r"\u{85}",
        r"\u{2028}",
        r"\u{2029}",
        r"\u{d}\u{a}",
    ];
    for separator in breaks {
        let rules = r#"#show raw: set text(size: 10pt)
#show raw.line: it => {
  let part = if it.text == "" { box(width: 0pt, hide(sym.space.nobreak)) } else { box(it) }
  [#part#label("sivi-b-" + str(it.number - 1))]
}
"#;
        let source =
            format!(r#"{PAGE}{rules}#raw(block: true, lang: "rust", "a{separator}bc{separator}")"#);
        let compiled = build(&source).unwrap();
        let found = sivi_typst::frames::read(&compiled.document).unwrap();
        let widths: Vec<_> = found
            .boxes
            .iter()
            .map(|(&index, line)| (index, line.frame.size.width))
            .collect();
        assert_eq!(
            widths,
            vec![
                (BoxIndex(0), pt(6)),
                (BoxIndex(1), pt(12)),
                (BoxIndex(2), pt(0))
            ]
        );
    }
}

#[test]
fn a_raw_block_reports_each_highlighted_line_including_blank_lines() {
    let markers = r#"#metadata((slide: 0)) <sivi-slide-0>
#metadata((required: 30pt)) <sivi-m-0-0>
#show raw: set text(size: 10pt, top-edge: "ascender", bottom-edge: "descender")
#show raw.line: it => {
  let part = if it.text == "" { box(width: 0pt, hide(sym.space.nobreak)) } else { box(it) }
  [#part#label("sivi-b-" + str(it.number - 1))]
}
#block(width: 1000pt, raw(block: true, lang: "rust", "let\n\n  main\n"))
"#;
    let compiled = build(&format!("{PAGE}{markers}")).unwrap();
    let mut expected = expecting(1, vec![region(0, 0)]);
    expected.boxes = (0..4)
        .map(|line| ExpectedBox {
            slide: SlideIndex(0),
            holds: Held::CodeLine(RegionIndex(0), 0, line),
            bounds: rect(0, 0, 300, 30),
        })
        .collect();
    let widths = measure(&compiled.document, &expected).map(|items| {
        items
            .boxes
            .iter()
            .map(|item| {
                assert_eq!(item.frame.size.height, Length::from_millipoints(13_200));
                item.frame.size.width
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(widths, Ok(vec![pt(18), pt(0), pt(36), pt(0)]));
    assert_eq!(compiled.warnings.len(), 0);

    let label = String::from("sivi-b-3");
    let missing = markers.replace("main\\n", "main");
    let repeated = format!("{markers}#box() <sivi-b-3>");
    for (body, error) in [
        (
            missing,
            ReadBackError::MissingMarker {
                label: label.clone(),
            },
        ),
        (repeated, ReadBackError::DuplicateMarker { label }),
    ] {
        let invalid = build(&format!("{PAGE}{body}")).unwrap();
        assert_eq!(measure(&invalid.document, &expected), Err(error));
    }
}

#[test]
fn an_unbreakable_code_line_leaves_the_region_to_the_right() {
    let source = format!(
        "{PAGE}{}",
        scaffold(0, 0, (10, 10, 100), &["#raw(\"x\" * 80, block: true)"])
    );
    let compiled = build(&source).unwrap();
    let expected = expecting(1, vec![region(0, 0)]);
    let measurement = measure(&compiled.document, &expected).unwrap();
    let widest = measurement
        .leaves
        .iter()
        .filter(|leaf| leaf.kind == ItemKind::Text)
        .map(|leaf| leaf.bounds.right().unwrap())
        .max()
        .unwrap();
    assert!(widest > pt(110), "{widest}");
}

#[test]
fn a_character_no_bundled_font_has_is_reported_as_a_missing_glyph() {
    let source = format!("{PAGE}{}", scaffold(0, 0, (10, 10, 200), &["crab 🦀 here"]));
    let compiled = build(&source).unwrap();
    let expected = expecting(1, vec![region(0, 0)]);
    let measurement = measure(&compiled.document, &expected).unwrap();
    assert!(
        measurement
            .missing_glyphs
            .iter()
            .any(|glyph| glyph.character == '🦀'),
        "{:?}",
        measurement.missing_glyphs
    );
}

#[test]
fn theme_files_add_faces_in_order_after_the_bundled_fonts() {
    use sivi_typst::fonts::BUNDLED;
    use typst::World;

    let first = BUNDLED.first().unwrap();
    let other = BUNDLED
        .iter()
        .find(|font| font.family != first.family)
        .unwrap();
    let files = vec![
        Vec::new(),
        other.bytes.to_vec(),
        Vec::new(),
        first.bytes.to_vec(),
        Vec::new(),
    ];
    let world = SiviWorld::new("", Vec::new(), files).unwrap();
    let expected: Vec<_> = BUNDLED.iter().chain([other, first]).collect();
    for (index, file) in expected.iter().enumerate() {
        let face = world.font(index).unwrap();
        assert_eq!(face.info().family, file.family, "{}", file.file);
        assert!(face.data().as_slice() == file.bytes, "{}", file.file);
    }
    assert!(world.font(expected.len()).is_none());
}

#[test]
fn an_svg_offset_cannot_point_into_the_generated_source() {
    let source = "#unbound";
    let Err(CompileError::Typst(local)) = build(source) else {
        panic!("expected an unbound name to fail");
    };
    assert_eq!(local.len(), 1);
    assert_eq!(source.get(local[0].range.clone().unwrap()), Some("unbound"));

    let world = SiviWorld::new(
        r#"#image("deck/shore.svg")"#,
        vec![Asset {
            path: String::from("deck/shore.svg"),
            bytes: br#"<svg xmlns="http://www.w3.org/2000/svg">"#.to_vec(),
        }],
        Vec::new(),
    )
    .unwrap();
    let Err(CompileError::Typst(errors)) = compile(&world) else {
        panic!("expected an unfinished SVG to fail");
    };
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].range, None);
}

#[test]
fn changing_the_source_keeps_the_image_and_its_path() {
    use sivi_typst::compile::compile_with_sources;
    let mut world = SiviWorld::new(
        "#unbound",
        vec![Asset {
            path: String::from("theme/lake.svg"),
            bytes: br#"<svg xmlns="http://www.w3.org/2000/svg">"#.to_vec(),
        }],
        Vec::new(),
    )
    .unwrap();
    let errors = compile_with_sources(&world).unwrap_err();
    assert_eq!(errors[0].external_path, None);
    assert!(errors[0].diagnostic.range.is_some());
    world.replace_source(r#"#image("theme/lake.svg")"#);
    let failures = compile_with_sources(&world).unwrap_err();
    assert_eq!(failures[0].external_path.as_deref(), Some("theme/lake.svg"));
    assert_eq!(failures[0].diagnostic.range, None);
}

#[test]
fn a_family_outside_the_bundle_is_a_warning_the_adapter_surfaces() {
    let source = format!(
        "{PAGE}#set text(font: \"Nonexistent Family\")\n{}",
        scaffold(0, 0, (10, 10, 200), &["x"])
    );
    let compiled = build(&source).unwrap();
    assert!(
        compiled
            .warnings
            .iter()
            .any(|warning| warning.message.contains("unknown font family")),
        "{:?}",
        compiled.warnings
    );
}

#[test]
fn a_missing_marker_is_an_error_and_never_a_verdict() {
    let source = format!("{PAGE}#metadata((slide: 0)) <sivi-slide-0>\n#lorem(3)\n");
    let compiled = build(&source).unwrap();
    let expected = expecting(1, vec![region(0, 0)]);
    assert_eq!(
        measure(&compiled.document, &expected),
        Err(ReadBackError::MissingMarker {
            label: "sivi-m-0-0".to_owned()
        })
    );
    let repeated = format!("{source}#metadata(none) <sivi-m-0-0>\n#metadata(none) <sivi-m-0-0>\n");
    assert_eq!(
        measure(&build(&repeated).unwrap().document, &expected),
        Err(ReadBackError::DuplicateMarker {
            label: "sivi-m-0-0".to_owned()
        })
    );
    let duplicated = format!(
        "{PAGE}#metadata((slide: 0)) <sivi-slide-0>\n#metadata((slide: 0)) <sivi-slide-0>\n"
    );
    let twice = build(&duplicated).unwrap();
    assert_eq!(
        measure(&twice.document, &expecting(1, Vec::new())),
        Err(ReadBackError::DuplicateMarker {
            label: "sivi-slide-0".to_owned()
        })
    );
}

/// What the adapter must read back from a page that holds the first `count` boxes and nothing else.
fn boxes(count: usize) -> Expected {
    let placed = ExpectedBox {
        slide: SlideIndex(0),
        holds: Held::Region(RegionIndex(0)),
        bounds: rect(10, 10, 200, 100),
    };
    Expected {
        boxes: vec![placed; count],
        ..Expected::default()
    }
}

#[test]
fn an_item_belongs_to_the_innermost_labelled_box_around_it() {
    let nested = "#block[inner] <sivi-b-1>";
    let source = format!("{PAGE}#block[outer {nested}] <sivi-b-0>\n#block[neither]\n");
    let found = measure(&build(&source).unwrap().document, &boxes(2)).unwrap();
    let words: Vec<_> = found
        .by_owner()
        .into_iter()
        .map(|(owner, items)| (owner, items[0].text.clone().unwrap(), items.len()))
        .collect();
    let row = |owner: Option<usize>, word: &str| (owner.map(BoxIndex), word.to_owned(), 1);
    assert_eq!(
        words,
        vec![
            row(None, "neither"),
            row(Some(0), "outer"),
            row(Some(1), "inner")
        ]
    );
}

/// The rules that set each alignment, in a language that runs to the right and in one that runs to the left.
fn directions() -> impl Iterator<Item = String> {
    let aligned = |lang| {
        let rules = move |align| format!("set text(lang: \"{lang}\"); set align({align})");
        ["left", "center", "right"].map(rules)
    };
    ["en", "ar"].into_iter().flat_map(aligned)
}

/// The forms that give `words` a column narrower than the 100pt around it, with a label around each such text when `labelled`.
fn columns(rules: &str, words: &str, labelled: bool) -> Result<Measurement, String> {
    let label = |index: usize, body: &str| {
        if labelled {
            format!("[#block(width: 100%, {body}) <sivi-b-{index}>]")
        } else {
            body.to_owned()
        }
    };
    let text = format!("text(\"{words}\")");
    let outer = format!("{text} + list(list.item({}))", label(3, &text));
    let quoted = label(4, &format!("par({text})"));
    let forms = [
        format!("list(list.item({}), [- next])", label(0, &text)),
        format!("enum(enum.item({}))", label(1, &text)),
        format!("list(list.item({}))", label(2, &outer)),
        format!("block(width: 100%, inset: (left: 10pt), {quoted})"),
    ];
    let source = format!(
        "{PAGE}#place(block(width: 100pt, {{ {rules}; stack(dir: ttb, {}) }}))\n",
        forms.join(", ")
    );
    let compiled = build(&source).map_err(|error| error.to_string())?;
    let count = source.matches("<sivi-b-").count();
    measure(&compiled.document, &boxes(count)).map_err(|error| error.to_string())
}

#[test]
fn a_label_around_the_text_of_an_item_or_of_a_quotation_moves_nothing() {
    let shown = |rules: &str, words: &str, labelled: bool| -> Vec<_> {
        let leaves = columns(rules, words, labelled).unwrap().leaves.into_iter();
        leaves.map(|leaf| (leaf.extent, leaf.text)).collect()
    };
    let long = "W".repeat(20);
    for rules in directions() {
        for words in ["", "ab", "lines that wrap between these words", &long] {
            let bare = shown(&rules, words, false);
            assert_eq!(shown(&rules, words, true), bare, "{rules}: {words}");
        }
    }
}

#[test]
fn a_word_wider_than_a_column_passes_the_frame_of_its_label_by_its_whole_excess() {
    let word = "W".repeat(20);
    for rules in directions() {
        let found = columns(&rules, &word, true).unwrap();
        let items = found.by_owner();
        for (index, placed) in found.boxes.iter().enumerate() {
            let mut drawn = items[&Some(BoxIndex(index))].iter();
            let line = drawn.find(|item| item.text.as_ref() == Some(&word));
            let excess = line.unwrap().overrun(placed.frame, Length::ZERO);
            let width = placed.frame.size.width;
            assert!(width < pt(100), "{rules}: {width}");
            let whole = line.unwrap().extent.size.width.saturating_sub(width);
            assert!(near(excess, whole), "{rules}: {excess} of {whole}");
        }
    }
}

#[test]
fn every_labelled_box_needs_one_matching_entry_in_the_emitter_protocol() {
    let bare = build(&format!("{PAGE}#block(width: 200pt)[x]")).unwrap();
    assert_eq!(
        measure(&bare.document, &boxes(1)),
        Err(ReadBackError::MissingMarker {
            label: "sivi-b-0".to_owned()
        })
    );
    let labelled = "#block(width: 20pt)[x] <sivi-b-0>\n";
    let extra = build(&format!("{PAGE}{labelled}#block[y] <sivi-b-2>")).unwrap();
    assert_eq!(
        measure(&extra.document, &boxes(1)),
        Err(ReadBackError::MalformedMarker {
            label: "sivi-b-2".to_owned(),
            reason: "the emitter did not declare this box".to_owned(),
        })
    );
    let twice = build(&format!("{PAGE}{labelled}{labelled}")).unwrap();
    assert_eq!(
        measure(&twice.document, &boxes(1)),
        Err(ReadBackError::DuplicateMarker {
            label: "sivi-b-0".to_owned()
        })
    );
}

#[test]
fn a_labelled_frame_starts_at_the_measured_vertical_offset() {
    let mut expected = boxes(1);
    expected.slides = 1;
    expected.regions.push(region(0, 0));
    for (height, tops) in [
        (40_000, [10_000, 40_000, 70_000]),
        (40_001, [10_000, 39_999, 69_999]),
        (40_002, [10_000, 39_999, 69_998]),
        (120_000, [10_000; 3]),
    ] {
        let required = Length::from_millipoints(height);
        for (factor, top) in ["0.0", "0.5", "1.0"].into_iter().zip(tops) {
            let source = format!(
                "{PAGE}#metadata((slide: 0)) <sivi-slide-0>
#place(top + left, dx: 10pt, dy: 10pt, block(width: 200pt, height: 1000000000pt, {{
  let body = rect(width: 200pt, height: {required})
  context {{
    let m = measure(width: 200pt, body)
    let shift = calc.max(0pt, (100pt - m.height) * {factor})
    [#metadata((required: m.height)) <sivi-m-0-0>]
    place(top + left, dy: shift, [#block(width: 200pt, body) <sivi-b-0>])
  }}
}}))"
            );
            let measured = measure(&build(&source).unwrap().document, &expected).unwrap();
            assert_eq!(measured.regions[0].required, required);
            let frame = measured.boxes[0].frame;
            assert_eq!(frame.origin.x, pt(10));
            assert_eq!(frame.size.width, pt(200));
            assert!(near(frame.origin.y, Length::from_millipoints(top)));
            assert!(near(frame.size.height, required));
        }
    }
}

#[test]
fn a_labelled_block_keeps_its_whole_height_only_where_the_area_around_it_has_room() {
    let frame = |around: &str| {
        let body = "[#block(width: 80pt, rect(width: 100%, height: 60pt)) <sivi-b-0>]";
        let source = format!(
            "{PAGE}#place(top + left, dx: 10pt, dy: 20pt, block(width: 80pt, height: {around}, place(top + left, dy: 5pt, {body})))"
        );
        let found = measure(&build(&source).unwrap().document, &boxes(1)).unwrap();
        assert_eq!(found.boxes[0].page, PageNumber(1));
        found.boxes[0].frame
    };
    let whole = rect(10, 25, 80, 60);
    assert_eq!(frame("1000000000pt"), whole);
    assert_eq!(frame("40pt").size.height, pt(40));
}

#[test]
fn a_text_baseline_can_fall_outside_its_labelled_frame() {
    let style = r#"#set text(font: "Zen Kaku Gothic New", size: 10pt, weight: 700, top-edge: 8.8pt, bottom-edge: -1.2pt, fallback: false)"#;
    for (shift, y) in [
        ("-8.811", 49_989),
        ("-8.810", 49_990),
        ("-8.800", 50_000),
        ("0", 58_800),
        ("1.200", 60_000),
        ("1.210", 60_010),
        ("1.211", 60_011),
    ] {
        let body = format!("place(top + left, dy: {shift}pt, [Égj])");
        let frame = format!("#box(width: 100pt, height: 10pt, {body}) <sivi-b-0>");
        let source = format!("{PAGE}{style}\n#place(top + left, dx: 10pt, dy: 50pt, [{frame}])");
        let measured = measure(&build(&source).unwrap().document, &boxes(1)).unwrap();
        assert_eq!(measured.boxes[0].frame, rect(10, 50, 100, 10));
        assert_eq!(measured.leaves.len(), 1);
        let text = &measured.leaves[0];
        assert_eq!(text.owner, Some(BoxIndex(0)));
        assert_eq!(text.extent.origin.y, Length::from_millipoints(y));
        assert_eq!(text.extent.size.height, Length::ZERO);
        assert!(text.bounds.origin.y < text.extent.origin.y);
        assert!(text.bounds.bottom().unwrap() > text.extent.origin.y);
    }
}

#[test]
fn the_sample_tracks_each_weight_size_and_baseline_even_inside_a_clip() {
    let source = format!(
        "{PAGE}#set text(font: \"Montserrat\", fallback: false, top-edge: 0.88em, bottom-edge: -0.12em)\n\
        #place(top + left, dy: 10pt)[#text(size: 10pt, weight: 400)[A]]\n\
        #place(top + left, dy: 50pt)[#text(size: 10pt, weight: 900)[A]]\n\
        #place(top + left, dy: 90pt)[#text(size: 20pt, weight: 400)[A]]\n\
        #place(top + left, dy: 130pt, block(height: 12pt, clip: true)[#text(size: 20pt, weight: 900)[A]])\n\
        #place(top + left, dy: 160pt, block(height: 2pt, clip: true)[#text(size: 20pt, weight: 900)[A]])"
    );
    let measured = measure(&build(&source).unwrap().document, &Expected::default()).unwrap();
    let rows = [
        (18_800, 9_290, 21_000),
        (58_800, 48_770, 61_200),
        (107_600, 88_580, 112_000),
        (147_600, 127_540, 152_400),
        (177_600, 157_540, 182_400),
    ];
    let text = &measured.leaves;
    assert_eq!(text.len(), rows.len());
    for (item, (pen, top, bottom)) in text.iter().zip(rows) {
        assert_eq!(item.extent.origin.y.millipoints(), pen);
        let sample = item.sample.unwrap();
        assert_eq!(sample.origin.y.millipoints(), top);
        assert_eq!(sample.bottom().unwrap().millipoints(), bottom);
    }
    assert_eq!(text[3].bounds.bottom(), Some(pt(142)));
    assert_eq!(text[4].bounds.size.height, Length::ZERO);
}

#[test]
fn a_clip_limits_glyph_ink_but_preserves_the_advance_and_the_labelled_frame() {
    let body = "#block(width: 80pt)[WWWW] <sivi-b-0>";
    let read = |clip| {
        let source = format!("{PAGE}#block(width: 12pt, height: 40pt, clip: {clip})[{body}]");
        measure(&build(&source).unwrap().document, &boxes(1)).unwrap()
    };
    let whole = read(false);
    let clipped = read(true);
    assert_eq!(clipped.boxes, whole.boxes);
    assert_eq!(clipped.boxes[0].frame.size.width, pt(80));
    let text = &clipped.leaves[0];
    assert_eq!(text.kind, ItemKind::Text);
    assert_eq!(text.owner, Some(BoxIndex(0)));
    assert_eq!(text.extent, whole.leaves[0].extent);
    assert!(text.extent.size.width > pt(12));
    assert_eq!(text.bounds.right(), Some(pt(12)));
}

#[test]
fn pdf_roles_preserve_the_labelled_frames() {
    let paragraph = "[#block(width: 120pt, par([A quotation])) <sivi-b-0>]";
    let layout = |quote: &str, number: &str| {
        let source = format!(
            "{PAGE}#show quote.where(block: true): set pad(x: 0pt)\n\
             #place(top + left, block(width: 120pt, {quote}))\n\
             #place(top + left, dy: 50pt, [#block(width: 40pt, {number}) <sivi-b-1>])"
        );
        measure(&build(&source).unwrap().document, &boxes(2)).unwrap()
    };
    let plain = layout(paragraph, "[2]");
    let quote = format!("quote(block: true, quotes: false, {paragraph})");
    let tagged = layout(&quote, "pdf.artifact(kind: \"page-number\", [2])");
    assert_eq!(tagged, plain);
    let items = tagged.by_owner();
    assert_eq!(
        items[&Some(BoxIndex(0))][0].text.as_deref(),
        Some("A quotation")
    );
    assert_eq!(items[&Some(BoxIndex(1))][0].text.as_deref(), Some("2"));
}

#[test]
fn the_pdf_bytes_depend_on_the_inputs_alone() {
    let source = format!("{PAGE}{}", scaffold(0, 0, (10, 10, 200), &["#lorem(10)"]));
    let settings = PdfSettings {
        ident: "deck-digest".to_owned(),
        timestamp: Some(UtcTimestamp {
            year: 2026,
            month: 10,
            day: 13,
            hour: 0,
            minute: 0,
            second: 0,
        }),
    };
    let first = export(&build(&source).unwrap().document, &settings).unwrap();
    let second = export(&build(&source).unwrap().document, &settings).unwrap();
    assert_eq!(first, second);
    assert!(first.starts_with(b"%PDF-"));
    let undated = export(
        &build(&source).unwrap().document,
        &PdfSettings {
            ident: "deck-digest".to_owned(),
            timestamp: None,
        },
    )
    .unwrap();
    assert_ne!(first, undated);
}

/// A page without the raw font rule of [`PAGE`], and without any fallback font.
const STRICT_PAGE: &str = "#set page(width: 300pt, height: 200pt, margin: 0pt)\n#set text(font: \"BIZ UDPGothic\", size: 12pt, fallback: false)\n";

/// The text leaves of one region laid out from `part` on the strict page.
fn text_leaves(part: &str) -> Result<usize, String> {
    let source = format!("{STRICT_PAGE}{}", scaffold(0, 0, (10, 10, 200), &[part]));
    let compiled = build(&source).map_err(|error| error.to_string())?;
    let expected = expecting(1, vec![region(0, 0)]);
    let measurement = measure(&compiled.document, &expected).map_err(|error| error.to_string())?;
    Ok(measurement
        .leaves
        .iter()
        .filter(|leaf| leaf.kind == ItemKind::Text)
        .count())
}

#[test]
fn raw_takes_its_font_only_from_a_show_set_rule() {
    let plain_set = "#{ set text(font: \"JetBrains Mono\"); raw(block: true, \"x y\") }";
    let show_set = "#{ show raw: set text(font: \"JetBrains Mono\"); raw(block: true, \"x y\") }";
    assert_eq!(text_leaves(plain_set).unwrap(), 0);
    assert!(text_leaves(show_set).unwrap() > 0);
}

#[test]
fn a_heading_under_show_set_rules_measures_as_its_lines() {
    let heading = "#{ set text(size: 20pt); set par(leading: 4pt); show heading: set text(size: 20pt, weight: 400); show heading: set block(above: 0pt, below: 0pt); show heading: set par(leading: 4pt); heading(level: 1, text(\"One line\")) }";
    let paragraph = "#{ set text(size: 20pt); set par(leading: 4pt); par(text(\"One line\")) }";
    let source = format!(
        "{PAGE}{}#pagebreak()\n{}",
        scaffold(0, 0, (10, 10, 200), &[heading]),
        scaffold(1, 0, (10, 10, 200), &[paragraph])
    );
    let compiled = build(&source).unwrap();
    let regions = [0, 1].map(|slide| region(slide, 0));
    let expected = expecting(2, regions.to_vec());
    let measurement = measure(&compiled.document, &expected).unwrap();
    assert_eq!(
        measurement.regions[0].required,
        measurement.regions[1].required
    );
}

/// The width of the widest text leaf of each of two slides laid out from `first` and `second`.
fn text_widths(first: &str, second: &str) -> Result<(Length, Length), String> {
    let source = format!(
        "{STRICT_PAGE}{}#pagebreak()\n{}",
        scaffold(0, 0, (10, 10, 200), &[first]),
        scaffold(1, 0, (10, 10, 200), &[second])
    );
    let compiled = build(&source).map_err(|error| error.to_string())?;
    let regions = [0, 1].map(|slide| region(slide, 0));
    let expected = expecting(2, regions.to_vec());
    let measurement = measure(&compiled.document, &expected).map_err(|error| error.to_string())?;
    let widest = |page: u32| {
        measurement
            .leaves
            .iter()
            .filter(|leaf| leaf.kind == ItemKind::Text && leaf.page == PageNumber(page))
            .map(|leaf| leaf.bounds.size.width)
            .max()
            .ok_or_else(|| format!("page {page} shows no text"))
    };
    Ok((widest(1)?, widest(2)?))
}

#[test]
fn a_variable_font_sets_the_weight_the_text_asks_for() {
    let regular = "#text(font: \"Montserrat\", weight: 400)[Weighty words]";
    let bold = "#text(font: \"Montserrat\", weight: 700)[Weighty words]";
    let (light, heavy) = text_widths(regular, bold).unwrap();
    assert!(heavy > light, "{heavy:?} is not wider than {light:?}");
}

/// Every solid paint of a shape and every text run in `frame` and its groups, in paint order.
fn paints(frame: &Frame, found: &mut Vec<String>) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => paints(&group.frame, found),
            FrameItem::Shape(shape, _) => {
                if let Some(Paint::Solid(color)) = &shape.fill {
                    found.push(color.to_hex().to_string());
                }
                if let Some(stroke) = &shape.stroke
                    && let Paint::Solid(color) = &stroke.paint
                {
                    found.push(color.to_hex().to_string());
                }
            }
            FrameItem::Text(text) => found.push(format!("text {}", text.text)),
            FrameItem::Image(..) | FrameItem::Link(..) | FrameItem::Tag(_) => {}
        }
    }
}

#[test]
fn a_translucent_decoration_keeps_its_alpha_and_lies_behind_the_text() {
    let source = format!(
        "{PAGE}#highlight(fill: rgb(\"#ff000080\"), top-edge: \"x-height\", bottom-edge: \"baseline\", extent: 1pt, radius: 2pt)[mark]\n#underline(stroke: 3pt + rgb(\"#0000ff4d\"), offset: 2pt, background: true, evade: false)[line]\n"
    );
    let compiled = build(&source).unwrap();
    let mut found = Vec::new();
    for page in compiled.document.pages() {
        paints(&page.frame, &mut found);
    }
    let position = |needle: &str| found.iter().position(|entry| entry == needle);
    let band = position("#ff000080").unwrap();
    let line = position("#0000ff4d").unwrap();
    let marked = position("text mark").unwrap();
    let lined = position("text line").unwrap();
    assert!(band < marked, "{found:?}");
    assert!(line < lined, "{found:?}");
}

/// The text runs of `frame` and its groups with their solid fills, as `(text, hex)`, in order.
fn text_fills(frame: &Frame, found: &mut Vec<(String, String)>) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => text_fills(&group.frame, found),
            FrameItem::Text(text) => {
                if let Paint::Solid(color) = &text.fill {
                    found.push((text.text.to_string(), color.to_hex().to_string()));
                }
            }
            FrameItem::Shape(..)
            | FrameItem::Image(..)
            | FrameItem::Link(..)
            | FrameItem::Tag(_) => {}
        }
    }
}

/// Every carried scheme as the core reads it, from the file the binary embeds.
fn carried_schemes() -> Result<Vec<Scheme>, String> {
    let text = include_str!("../../../themes/code/schemes.toml");
    let document: toml::Table = toml::from_str(text).map_err(|error| error.to_string())?;
    let entries = document
        .get("scheme")
        .and_then(toml::Value::as_array)
        .ok_or("no schemes")?;
    let mut schemes = Vec::new();
    for entry in entries {
        let field = |key: &str| {
            entry
                .get(key)
                .and_then(toml::Value::as_str)
                .ok_or_else(|| format!("no {key}"))
        };
        let colors = entry
            .get("palette")
            .and_then(toml::Value::as_array)
            .ok_or("no palette")?;
        let mut palette = [Color::default(); PALETTE_SIZE];
        for (slot, color) in palette.iter_mut().zip(colors) {
            let digits = color
                .as_str()
                .and_then(|spelled| spelled.strip_prefix('#'))
                .ok_or("a color without a hash")?;
            let channel = |at: usize| -> Result<u8, String> {
                let pair = digits
                    .get(at..at.saturating_add(2))
                    .ok_or("a short color")?;
                u8::from_str_radix(pair, 16).map_err(|error| error.to_string())
            };
            *slot = Color {
                red: channel(0)?,
                green: channel(2)?,
                blue: channel(4)?,
            };
        }
        schemes.push(Scheme {
            slug: field("slug")?.to_owned(),
            name: field("name")?.to_owned(),
            author: field("author")?.to_owned(),
            variant: Variant::from_name(field("variant")?)
                .ok_or("a variant outside dark and light")?,
            palette,
        });
    }
    Ok(schemes)
}

#[test]
fn every_carried_scheme_loads_as_a_raw_theme_and_paints_a_keyword_with_its_keyword_color() {
    let schemes = carried_schemes().unwrap();
    assert!(schemes.len() > 300, "{}", schemes.len());
    let mut pieces = vec![String::from(PAGE)];
    let mut assets = Vec::new();
    for scheme in &schemes {
        let file = scheme.theme_file();
        let path = file.path().to_owned();
        // As the emitter does: the scheme's foreground is the fill of every token the highlighter leaves plain.
        pieces.push(format!(
            "#[#set raw(theme: \"{path}\"); #show raw: set text(fill: rgb(\"{}\")); #raw(block: true, lang: \"rust\", \"fn main() {{}}\")]\n",
            scheme.foreground()
        ));
        assets.push(Asset {
            path,
            bytes: file.text().as_bytes().to_vec(),
        });
    }
    let source = pieces.concat();
    let world = SiviWorld::new(&source, assets, Vec::new()).unwrap();
    let compiled = compile(&world).unwrap();
    let mut found = Vec::new();
    for page in compiled.document.pages() {
        text_fills(&page.frame, &mut found);
    }
    let keywords: Vec<&str> = found
        .iter()
        .filter(|(text, _)| text == "fn")
        .map(|(_, fill)| fill.as_str())
        .collect();
    let functions: Vec<&str> = found
        .iter()
        .filter(|(text, _)| text == "main")
        .map(|(_, fill)| fill.as_str())
        .collect();
    assert_eq!(keywords.len(), schemes.len());
    assert_eq!(functions.len(), schemes.len());
    for ((scheme, keyword), function) in schemes.iter().zip(keywords).zip(functions) {
        assert_eq!(
            keyword,
            scheme.color(KEYWORDS).to_string(),
            "{}",
            scheme.slug
        );
        assert_eq!(
            function,
            scheme.color(FUNCTIONS).to_string(),
            "{}",
            scheme.slug
        );
    }
}

#[test]
fn a_font_stack_falls_through_to_the_family_that_has_the_glyph() {
    let stacked = "#text(font: (\"Playfair Display\", \"Shippori Mincho\"))[Mincho 明朝]";
    let source = format!("{STRICT_PAGE}{}", scaffold(0, 0, (10, 10, 200), &[stacked]));
    let compiled = build(&source).unwrap();
    let expected = expecting(1, vec![region(0, 0)]);
    let measurement = measure(&compiled.document, &expected).unwrap();
    assert_eq!(measurement.missing_glyphs, Vec::new());
    let shown: String = measurement
        .leaves
        .iter()
        .filter_map(|leaf| leaf.text.clone())
        .collect();
    assert!(shown.contains("明朝"), "{shown}");
}

/// A wide picture, four to one, so a cover fit into a two-to-one box scales it to twice the box's width.
const WIDE_PICTURE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="100"><rect width="400" height="100" fill="#0b57d0"/></svg>"##;
const WIDE_PICTURE_PATH: &str = "deck/wide.svg";

/// The size of every image item in `frame` and its groups, as laid out before any clip.
fn image_sizes(frame: &Frame, found: &mut Vec<(Abs, Abs)>) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => image_sizes(&group.frame, found),
            FrameItem::Image(_, size, _) => found.push((size.x, size.y)),
            FrameItem::Text(_) | FrameItem::Shape(..) | FrameItem::Link(..) | FrameItem::Tag(_) => {
            }
        }
    }
}

/// Whether `found` lies within the epsilon of `wanted`.
const fn near(found: Length, wanted: Length) -> bool {
    found.0.abs_diff(wanted.0) <= EPSILON.0.unsigned_abs()
}

#[test]
fn a_covering_image_reaches_past_its_box_as_an_item_and_reads_back_as_the_box_it_shows_through() {
    let source = format!(
        "{PAGE}#metadata((slide: 0)) <sivi-slide-0>\n#place(top + left, dx: 20pt, dy: 30pt, block(width: 200pt, height: 100pt, clip: true, radius: 8pt, image({}, width: 100%, height: 100%, fit: \"cover\")))\n",
        format_args!("\"{WIDE_PICTURE_PATH}\"")
    );
    let world = SiviWorld::new(
        &source,
        vec![Asset {
            path: String::from(WIDE_PICTURE_PATH),
            bytes: WIDE_PICTURE.to_vec(),
        }],
        Vec::new(),
    )
    .unwrap();
    let compiled = compile(&world).unwrap();
    let mut sizes = Vec::new();
    for page in compiled.document.pages() {
        image_sizes(&page.frame, &mut sizes);
    }
    assert_eq!(sizes.len(), 1, "{sizes:?}");
    let (item_width, item_height) = sizes[0];
    assert!(item_width > Abs::pt(390.0), "{item_width:?}");
    assert!(item_height.approx_eq(Abs::pt(100.0)), "{item_height:?}");
    let measurement = measure(&compiled.document, &expecting(1, Vec::new())).unwrap();
    let images: Vec<_> = measurement
        .leaves
        .iter()
        .filter(|leaf| leaf.kind == ItemKind::Image)
        .collect();
    assert_eq!(images.len(), 1, "{images:?}");
    assert_eq!(images[0].raster, None);
    let shown = images[0].bounds;
    assert!(near(shown.origin.x, pt(20)), "{shown:?}");
    assert!(near(shown.origin.y, pt(30)), "{shown:?}");
    assert!(near(shown.size.width, pt(200)), "{shown:?}");
    assert!(near(shown.size.height, pt(100)), "{shown:?}");
}

const TEN_PIXELS: &[u8] =
    include_bytes!("../../../fixtures/decks/warn-low-resolution/assets/coarse.png");

fn raster_in_window(fit: &str, height: &str) -> Result<Leaf, String> {
    let source = format!(
        "{PAGE}#place(top + left, block(width: 5pt, height: 2.5pt, clip: true, image(\"deck/ten.png\", width: 5pt, height: {height}, fit: \"{fit}\")))"
    );
    let world = SiviWorld::new(
        &source,
        vec![Asset {
            path: String::from("deck/ten.png"),
            bytes: TEN_PIXELS.to_vec(),
        }],
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let compiled = compile(&world).map_err(|error| error.to_string())?;
    let found = sivi_typst::frames::read(&compiled.document).map_err(|error| error.to_string())?;
    let [image] = found.leaves.as_slice() else {
        return Err(String::from("expected one raster image"));
    };
    Ok(image.clone())
}

#[test]
fn a_stack_shares_height_only_after_reserving_a_box_per_picture() {
    for (room, required, share, printed) in
        [(56, 80, 24, 48), (120, 120, 44, 88), (160, 160, 64, 100)]
    {
        let source = format!(
            r#"{PAGE}#metadata((slide: 0)) <sivi-slide-0>
#place(top + left, block(width: 100pt, height: 1000000000pt, {{
  let picture(h) = image("deck/ten.png", width: 100%, height: h, fit: "contain")
  let parts(h) = (
    [#block(width: 100%, picture(h)) <sivi-b-0>],
    [#block(width: 100%, height: 24pt) <sivi-b-1>],
    [#block(width: 100%, picture(h)) <sivi-b-2>],
  )
  context {{
    let all(h) = stack(dir: ttb, spacing: 4pt, ..parts(h))
    let base = measure(width: 100pt, all(24pt)).height
    let required = calc.max({room}pt, base)
    let body = all(24pt + (required - base) / 2)
    [#metadata((required: required)) <sivi-m-0-0>]
    place(top + left, [#block(width: 100pt, body) <sivi-b-3>])
  }}
}}))"#
        );
        let picture = Asset {
            path: String::from("deck/ten.png"),
            bytes: TEN_PIXELS.to_vec(),
        };
        let world = SiviWorld::new(&source, vec![picture], Vec::new()).unwrap();
        let compiled = compile(&world).unwrap();
        let mut expected = boxes(4);
        expected.slides = 1;
        expected.regions.push(region(0, 0));
        let found = measure(&compiled.document, &expected).unwrap();
        assert_eq!(found.regions[0].required, pt(required));
        assert_eq!(found.boxes[0].frame, rect(0, 0, 100, share));
        assert_eq!(
            found.boxes[1].frame,
            rect(0, share.saturating_add(4), 100, 24)
        );
        assert_eq!(
            found.boxes[2].frame,
            rect(0, share.saturating_add(32), 100, share)
        );
        assert_eq!(found.boxes[3].frame, rect(0, 0, 100, required));
        let widths: Vec<_> = found
            .leaves
            .iter()
            .filter_map(|leaf| leaf.raster.map(|r| r.width))
            .collect();
        assert_eq!(widths, [pt(printed); 2]);
    }
}

#[test]
fn a_crop_keeps_the_printed_scale_of_an_image_inside_the_same_window() {
    let contained = raster_in_window("contain", "2.5pt").unwrap();
    let covered = raster_in_window("cover", "5pt").unwrap();
    assert_eq!(contained.bounds, covered.bounds);
    assert_eq!(contained.extent, covered.extent);
    let whole = contained.raster.unwrap();
    let cropped = covered.raster.unwrap();
    assert_eq!(whole.pixels.width, 10);
    assert_eq!(whole.pixels.height, 5);
    assert_eq!(cropped.pixels, whole.pixels);
    assert_eq!(whole.width, pt(5));
    assert_eq!(cropped.width, pt(10));
}

#[test]
fn a_leaf_carries_the_paint_that_fills_it_and_the_paint_of_its_edge() {
    let source = format!(
        "{PAGE}#place(rect(width: 10pt, height: 10pt, fill: rgb(\"#b5451b80\"), stroke: 1pt + rgb(\"#112233\")))\n#place(rect(width: 10pt, height: 10pt, fill: gradient.linear(black, white)))\n#text(fill: rgb(\"#0b57d0\"))[x]\n"
    );
    let compiled = build(&source).unwrap();
    let measurement = measure(&compiled.document, &Expected::default()).unwrap();
    let [framed, faded, text] = measurement.leaves.as_slice() else {
        panic!("three items: {:?}", measurement.leaves)
    };
    let tint = |red, green, blue, alpha| Tint {
        color: Color { red, green, blue },
        alpha,
    };
    assert_eq!(framed.raster, None);
    assert_eq!(faded.raster, None);
    assert_eq!(text.raster, None);
    let half = tint(0xb5, 0x45, 0x1b, 0x80);
    assert_eq!(framed.fill, Some(Shown::Solid(half)));
    let edge = tint(0x11, 0x22, 0x33, OPAQUE);
    assert_eq!(framed.stroke, Some(Shown::Solid(edge)));
    let stops = vec![tint(0, 0, 0, OPAQUE), tint(0xff, 0xff, 0xff, OPAQUE)];
    assert_eq!(faded.fill, Some(Shown::Gradient(stops)));
    assert_eq!(faded.stroke, None);
    let blue = tint(0x0b, 0x57, 0xd0, OPAQUE);
    assert_eq!(text.fill, Some(Shown::Solid(blue)));
}

/// The items of `kind` that `body` draws from the point (20pt, 30pt) of a page.
fn items(kind: ItemKind, body: &str) -> Result<Vec<Leaf>, String> {
    let source = format!("{PAGE}#place(top + left, dx: 20pt, dy: 30pt, {body})\n");
    let compiled = build(&source).map_err(|error| error.to_string())?;
    let measurement = measure(&compiled.document, &Expected::default());
    let mut leaves = measurement.map_err(|error| error.to_string())?.leaves;
    leaves.retain(|leaf| leaf.kind == kind);
    Ok(leaves)
}

/// The boxes of the items of `kind` that `body` draws from the point (20pt, 30pt) of a page.
fn drawn(kind: ItemKind, body: &str) -> Result<Vec<Rect>, String> {
    Ok(items(kind, body)?.iter().map(|leaf| leaf.bounds).collect())
}

#[test]
fn a_line_counts_from_its_pen_to_its_last_advance_and_a_shape_without_its_stroke() {
    let room = rect(20, 30, 100, 50);
    let past = |kind: ItemKind, bleed: i64, body: &str| -> Vec<Length> {
        let found = items(kind, &format!("block(width: 100pt, {{ {body} }})")).unwrap();
        let past = found.iter().map(|leaf| leaf.overrun(room, pt(bleed)));
        past.collect()
    };
    let word = "W".repeat(20);
    let words = "lines that wrap between these words end in a space";
    let [left, center, right] = ["left", "center", "right"].map(|align| {
        let wrapped = past(ItemKind::Text, 0, &format!("set align({align}); [{words}]"));
        assert!(wrapped.len() > 2, "{wrapped:?}");
        assert!(wrapped.iter().all(|line| *line <= EPSILON), "{wrapped:?}");
        past(ItemKind::Text, 0, &format!("set align({align}); [{word}]"))[0]
    });
    assert!(left > pt(50), "{left}");
    assert!(near(center, left) && near(right, left), "{center} {right}");
    let framed = "rect(width: 100%, height: 10pt, stroke: 4pt)";
    assert_eq!(past(ItemKind::Shape, 0, framed), [Length::ZERO]);
    let marked = "highlight(extent: 3pt)[W]";
    assert_eq!(past(ItemKind::Shape, 0, marked), [pt(3)]);
    assert_eq!(past(ItemKind::Shape, 3, marked), [Length::ZERO]);
}

#[test]
fn a_period_at_the_end_of_a_right_aligned_line_stays_inside_the_block_without_overhang() {
    let end = |overhang: bool| {
        let body = format!(
            "block(width: 100pt, {{ set text(overhang: {overhang}); set align(right); [The end.] }})"
        );
        let lines = drawn(ItemKind::Text, &body).unwrap();
        lines.iter().filter_map(|line| line.right()).max().unwrap()
    };
    assert!(end(true) > pt(120), "{}", end(true));
    assert!(end(false) <= pt(120), "{}", end(false));
}

#[test]
fn a_word_wider_than_its_block_passes_the_sides_that_its_alignment_leaves_free() {
    let word = |align: &str| {
        let text = "W".repeat(20);
        let body = format!("block(width: 100pt, {{ set align({align}); [{text}] }})");
        drawn(ItemKind::Text, &body).unwrap()[0]
    };
    let [left, center, right] = ["left", "center", "right"].map(word);
    let excess = left.size.width.saturating_sub(pt(100));
    assert!(excess > pt(50), "{left:?}");
    let before = |line: Rect| pt(20).saturating_sub(line.origin.x);
    assert!(before(left) <= Length::ZERO, "{left:?}");
    assert!(before(center) > pt(20), "{center:?}");
    assert!(center.right().unwrap() > pt(140), "{center:?}");
    assert!(before(right) > pt(50), "{right:?}");
    assert!(right.right().unwrap() <= pt(120), "{right:?}");
}

#[test]
fn the_line_beside_a_block_is_centered_on_its_edge_until_an_outset_moves_it_inside() {
    let bar = |outset: &str| {
        let body = format!(
            "block(width: 100pt, height: 50pt, outset: (left: {outset}), stroke: (left: 4pt + black))"
        );
        drawn(ItemKind::Shape, &body).unwrap()[0]
    };
    let (centered, inside) = (bar("0pt"), bar("-2pt"));
    assert!(near(centered.origin.x, pt(18)), "{centered:?}");
    assert!(near(inside.origin.x, pt(20)), "{inside:?}");
    assert!(near(inside.right().unwrap(), pt(24)), "{inside:?}");
}

#[test]
fn a_table_stroke_that_names_one_side_keeps_the_default_line_on_the_others() {
    let lines = |stroke: &str| {
        let body = format!("table(columns: 2, stroke: {stroke}, [a], [b])");
        drawn(ItemKind::Shape, &body).unwrap().len()
    };
    assert_eq!(lines("(rest: none, bottom: 1pt + red)"), 1);
    assert_ne!(lines("(bottom: 1pt + red)"), 1);
}

#[test]
fn a_table_labels_its_cells_and_rules_only_the_data_columns() {
    const HALF_STROKE: Length = Length::from_millipoints(250);
    for width in [212, 260] {
        let source = format!(
            r#"{PAGE}
#set text(size: 20pt, top-edge: 0.88em, bottom-edge: -0.12em, overhang: false)
#let cell(i, word) = [#block(text(word))#label("sivi-b-" + str(i))]
#let rule = table.hline(stroke: 0.5pt + black)
#let tab = table(columns: (auto, auto), stroke: none, column-gutter: 12pt,
  inset: (x: 0pt, y: 6pt), table.header(cell(0, "A"), cell(1, "B")), rule,
  cell(2, "国国国国国"), cell(3, "国国国国国"), rule,
  cell(4, ""), cell(5, ""), rule)
#place(top + left, dx: 20pt, block(width: {width}pt, grid(columns: (auto, 1fr), tab, [])))
"#
        );
        let result = measure(&build(&source).unwrap().document, &boxes(6)).unwrap();
        let frames = &result.boxes;
        assert_eq!(frames[2].frame, rect(20, 38, 100, 20));
        assert_eq!(frames[3].frame, rect(132, 38, 100, 20));
        assert_eq!(frames[4].frame, rect(20, 70, 0, 20));
        assert_eq!(frames[5].frame, rect(132, 70, 0, 20));

        let mut lines = Vec::new();
        let mut owners = Vec::new();
        for item in &result.leaves {
            if item.kind == ItemKind::Shape {
                assert_eq!(item.bounds.origin.x, pt(20).saturating_sub(HALF_STROKE));
                assert_eq!(
                    item.bounds.right(),
                    Some(pt(232).saturating_add(HALF_STROKE))
                );
                lines.push(item.bounds.origin.y.saturating_add(HALF_STROKE));
            } else {
                owners.push(item.owner.unwrap().0);
            }
        }
        assert_eq!(owners, [0, 1, 2, 3]);
        assert_eq!(lines, [pt(32), pt(64), pt(96)]);
    }
}

#[test]
fn an_item_painted_with_a_repeated_pattern_is_an_error_and_never_a_leaf_without_paint() {
    let source = format!(
        "{PAGE}#place(rect(width: 10pt, height: 10pt, fill: tiling(size: (4pt, 4pt), line(end: (4pt, 4pt)))))\n"
    );
    let compiled = build(&source).unwrap();
    let measured = measure(&compiled.document, &Expected::default());
    assert_eq!(
        format!("{:?}", measured.err()),
        "Some(PatternPaint { page: PageNumber(1) })"
    );
}

/// Whether any shape in `frame` and its groups is filled with a gradient.
fn has_gradient_fill(frame: &Frame) -> bool {
    frame.items().any(|(_, item)| match item {
        FrameItem::Group(group) => has_gradient_fill(&group.frame),
        FrameItem::Shape(shape, _) => matches!(shape.fill, Some(Paint::Gradient(_))),
        FrameItem::Text(_) | FrameItem::Image(..) | FrameItem::Link(..) | FrameItem::Tag(_) => {
            false
        }
    })
}

#[test]
fn a_gradient_fill_reaches_the_frame_as_a_gradient_paint_inside_its_clip() {
    let source = format!(
        "{PAGE}#place(top + left, dx: 10pt, dy: 10pt, block(width: 120pt, height: 60pt, clip: true, radius: 6pt, {{ rect(width: 100%, height: 100%, fill: blue); place(top + left, rect(width: 100%, height: 100%, fill: gradient.linear(dir: ttb, rgb(\"#00000000\"), rgb(\"#000000bf\")), stroke: none)) }}))\n"
    );
    let compiled = build(&source).unwrap();
    assert!(
        compiled
            .document
            .pages()
            .iter()
            .any(|page| has_gradient_fill(&page.frame))
    );
    let measurement = measure(&compiled.document, &Expected::default()).unwrap();
    let shapes: Vec<_> = measurement
        .leaves
        .iter()
        .filter(|leaf| leaf.kind == ItemKind::Shape)
        .collect();
    assert!(shapes.len() >= 2, "{shapes:?}");
    for shape in shapes {
        assert!(near(shape.bounds.origin.x, pt(10)), "{:?}", shape.bounds);
        assert!(near(shape.bounds.size.width, pt(120)), "{:?}", shape.bounds);
        assert!(near(shape.bounds.size.height, pt(60)), "{:?}", shape.bounds);
    }
}
