//! The geometry the frame walk reads back from the passing fixtures: a snapshot of every item, and the line-head prohibition of Japanese.

use anyhow::{Context, Result, anyhow};
use sivi::build::{Request, Sink, judge};
use sivi_core::bind::{BoundSlide, bind};
use sivi_core::length::{Length, Point, Rect};
use sivi_core::mark_rules::OPAQUE;
use sivi_core::measure::{ItemKind, Leaf, Measurement, PageNumber, Paint, Tint};
use sivi_core::syntax_theme::Scheme;
use sivi_core::theme::{Align, Color, Decor, Master, Theme};
use std::{ops::RangeInclusive, path::PathBuf};

/// The fixtures, relative to the crate, which is the working directory of a test.
const DECKS: &str = "../../fixtures/decks";

/// The deck that every carried theme lays out, so each theme shows the same content.
const SHARED: &str = "pass-stress";

/// The characters JIS X 4051 keeps off the head of a line: closing marks, punctuation, the prolonged sound mark, iteration marks, and small kana.
const NEVER_AT_LINE_HEAD: &str = "、。，．・：；？！゛゜´｀¨＾￣＿ヽヾゝゞ〃仝々〆〇ー―‐／＼～∥｜…‥’”）〕］｝〉》」』】°′″℃￠％ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ";

/// The fewest lines the Japanese fixtures must wrap into for the check to mean anything.
const FEWEST_LINES: usize = 5;

/// How far the ink of a line may stop short of the edge that its advance reaches, as after the narrow `1` of a Japanese face.
const SIDE_BEARING: RangeInclusive<Length> = Length(-10)..=Length(5_000);

/// Half of the thickness of the rule under a table row, with the tolerance of a comparison.
const HALF_RULE: Length = Length(260);

/// The names of the fixtures that build, which start with `pass-`, in order.
fn passing() -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(DECKS)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with("pass-") {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// Builds a fixture, under `theme` instead of its own when given, and hands back what the layout measured.
fn measure(name: &str, theme: Option<&str>) -> Result<Measurement> {
    let (outcome, judged) = judge(&Request {
        deck: &PathBuf::from(DECKS).join(name).join("deck.md"),
        theme,
        sink: Sink::Nothing,
        timestamp: None,
        fonts_dir: None,
    });
    let judged = judged.with_context(|| format!("{name}: {outcome:#?}"))?;
    Ok(judged.measurement)
}

/// `#rrggbb`, with two more digits for the opacity of a color that is not opaque.
fn tint(tint: Tint) -> String {
    if tint.alpha == OPAQUE {
        tint.color.to_string()
    } else {
        format!("{}{:02x}", tint.color, tint.alpha)
    }
}

/// The paint after its role, or nothing for an item without one.
fn painted(role: &str, paint: Option<&Paint>) -> String {
    match paint {
        None => String::new(),
        Some(Paint::Solid(color)) => format!(" {role} {}", tint(*color)),
        Some(Paint::Gradient(stops)) => {
            let stops: Vec<String> = stops.iter().copied().map(tint).collect();
            format!(" {role} {}", stops.join(">"))
        }
    }
}

/// One line per item: page, kind, the box in millipoints, the paints, and the text.
fn row(leaf: &Leaf) -> String {
    let kind = match leaf.kind {
        ItemKind::Text => "text",
        ItemKind::Shape => "shape",
        ItemKind::Image => "image",
    };
    let text = leaf.text.as_ref().map(|shown| format!(" {shown:?}"));
    format!(
        "{} {kind} {} {} {} {}{}{}{}\n",
        leaf.page.0,
        leaf.bounds.origin.x.0,
        leaf.bounds.origin.y.0,
        leaf.bounds.size.width.0,
        leaf.bounds.size.height.0,
        painted("fill", leaf.fill.as_ref()),
        painted("stroke", leaf.stroke.as_ref()),
        text.unwrap_or_default()
    )
}

fn assert_geometry(name: &str, measurement: &Measurement) {
    let mut settings = insta::Settings::clone_current();
    settings.set_prepend_module_to_snapshot(false);
    settings.bind(|| {
        let rows: String = measurement.leaves.iter().map(row).collect();
        insta::assert_snapshot!(format!("{name}-geometry"), rows);
    });
}

#[test]
fn the_geometry_of_every_passing_fixture_is_the_snapshot() {
    for name in passing().unwrap() {
        if name != SHARED {
            assert_geometry(&name, &measure(&name, None).unwrap());
        }
    }
}

#[test]
fn the_geometry_of_the_shared_deck_is_the_snapshot_of_each_carried_theme() {
    for theme in sivi_theme::BUILTINS {
        let measured = measure(SHARED, Some(theme.name)).unwrap();
        assert_geometry(&format!("{SHARED}-{}", theme.name), &measured);
    }
}

/// The master of every page of the shared deck, in page order.
fn masters(theme: &Theme) -> Result<Vec<&Master>> {
    let text = sivi::io::read(&PathBuf::from(DECKS).join(SHARED).join("deck.md"))?;
    let deck = sivi_markdown::parse(&text).deck.context(SHARED)?;
    let bound = bind(&deck, theme).map_err(|faults| anyhow!("{faults:?}"))?;
    let master = |slide: &BoundSlide| theme.masters.get(slide.master).context(slide.master);
    bound.slides.iter().map(master).collect()
}

/// The room between the text that starts in `region` and the edge that `align` names, or how uneven the two sides of a centered line are.
fn slack(leaves: &[Leaf], page: PageNumber, region: Rect, align: Align) -> Option<Length> {
    let texts = leaves
        .iter()
        .filter(|leaf| leaf.page == page && leaf.kind == ItemKind::Text);
    let line = texts.map(|leaf| leaf.bounds);
    let line = line.filter(|bounds| region.contains(bounds.origin));
    let left = line.clone().map(|bounds| bounds.origin.x).min()?;
    let right = line.filter_map(Rect::right).max()?;
    let before = left.saturating_sub(region.origin.x);
    let after = region.right()?.saturating_sub(right);
    Some(match align {
        Align::Left => before,
        Align::Right => after,
        Align::Center => before.max(after).saturating_sub(before.min(after)),
    })
}

#[test]
fn the_text_of_every_decor_lies_against_the_edge_its_alignment_names() {
    let mut loose = Vec::new();
    for builtin in sivi_theme::BUILTINS {
        let theme = sivi_theme::parse(builtin.text).unwrap();
        let leaves = measure(SHARED, Some(builtin.name)).unwrap().leaves;
        for (page, master) in (1..).map(PageNumber).zip(masters(&theme).unwrap()) {
            for decor in &master.decor {
                if let Decor::PageNumber { region, align, .. }
                | Decor::Field { region, align, .. } = decor
                {
                    let room = slack(&leaves, page, *region, *align).unwrap();
                    if !SIDE_BEARING.contains(&room) {
                        loose.push(format!("{} {page:?} {align:?} {room}", builtin.name));
                    }
                }
            }
        }
    }
    assert_eq!(loose, Vec::<String>::new());
}

/// Every color that covers a part of an item or draws its outline.
fn colors(leaf: &Leaf) -> Vec<Color> {
    let paints = [&leaf.fill, &leaf.stroke].into_iter().flatten();
    let tints = paints.flat_map(|paint| match paint {
        Paint::Solid(tint) => vec![*tint],
        Paint::Gradient(stops) => stops.clone(),
    });
    tints.map(|tint| tint.color).collect()
}

#[test]
fn every_line_and_every_area_takes_a_color_that_the_theme_names() {
    let mut strays = String::new();
    for builtin in sivi_theme::BUILTINS {
        let theme = sivi_theme::parse(builtin.text).unwrap();
        let mut named: Vec<Color> = theme.colors.iter().map(|(_, color)| *color).collect();
        named.extend(theme.code.theme.as_ref().map(Scheme::background));
        for leaf in measure(SHARED, Some(builtin.name)).unwrap().leaves {
            let known = colors(&leaf).iter().all(|color| named.contains(color));
            if leaf.kind == ItemKind::Shape && !known {
                strays.push_str(&row(&leaf));
            }
        }
    }
    assert_eq!(strays, "");
}

/// Whether `region` holds `bounds`, apart from the half of a rule that the box of a line adds on every side.
fn holds(region: Rect, bounds: Rect) -> Option<bool> {
    let start = Point {
        x: bounds.origin.x.checked_add(HALF_RULE)?,
        y: bounds.origin.y.checked_add(HALF_RULE)?,
    };
    let end = Point {
        x: bounds.right()?.checked_sub(HALF_RULE)?,
        y: bounds.bottom()?.checked_sub(HALF_RULE)?,
    };
    Some(region.contains(start) && region.contains(end))
}

#[test]
fn every_line_and_every_area_lies_in_one_region_of_its_master() {
    let mut strays = String::new();
    for builtin in sivi_theme::BUILTINS {
        let theme = sivi_theme::parse(builtin.text).unwrap();
        let mut shapes = measure(SHARED, Some(builtin.name)).unwrap().leaves;
        shapes.retain(|leaf| leaf.kind == ItemKind::Shape);
        for (page, master) in (1..).map(PageNumber).zip(masters(&theme).unwrap()) {
            let slots = master.slots.iter().map(|slot| slot.region);
            let regions: Vec<Rect> = slots
                .chain(master.decor.iter().map(Decor::region))
                .collect();
            for shape in shapes.iter().filter(|shape| shape.page == page) {
                let mut held = regions.iter().map(|region| holds(*region, shape.bounds));
                if !held.any(|held| held.unwrap()) {
                    strays.push_str(&row(shape));
                }
            }
        }
    }
    assert_eq!(strays, "");
}

/// The leftmost text item of every line, by page and top edge.
fn line_heads(leaves: &[Leaf]) -> Vec<&Leaf> {
    let mut heads: Vec<&Leaf> = Vec::new();
    for leaf in leaves.iter().filter(|leaf| leaf.kind == ItemKind::Text) {
        let same_line = heads.iter().position(|head| {
            head.page == leaf.page && head.bounds.origin.y == leaf.bounds.origin.y
        });
        match same_line.and_then(|index| heads.get_mut(index)) {
            Some(head) => {
                if leaf.bounds.origin.x < head.bounds.origin.x {
                    *head = leaf;
                }
            }
            None => heads.push(leaf),
        }
    }
    heads
}

#[test]
fn no_line_of_the_japanese_fixtures_starts_with_a_prohibited_character() {
    for name in ["pass-japanese", "pass-japanese-kinsoku"] {
        let measurement = measure(name, None).unwrap();
        let heads = line_heads(&measurement.leaves);
        assert!(heads.len() >= FEWEST_LINES, "{name}: {} lines", heads.len());
        for head in heads {
            let text = head.text.as_deref().unwrap_or("");
            let first = text.chars().next().unwrap_or(' ');
            assert!(
                !NEVER_AT_LINE_HEAD.contains(first),
                "{name}: a line starts with `{first}` in `{text}`"
            );
        }
    }
}
