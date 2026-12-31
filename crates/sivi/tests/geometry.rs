//! Check resolved theme values, measured geometry, and prohibited line breaks in Japanese text.

use anyhow::{Context, Result, anyhow};
use sivi::build::{Request, Sink, judge};
use sivi_core::bind::{BoundSlide, bind};
use sivi_core::emit::bleed;
use sivi_core::fit_rules::overrun;
use sivi_core::length::{Length, Rect};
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

fn resolved_values(theme: &Theme) -> String {
    let Theme {
        name: theme_name,
        page,
        colors,
        typography,
        text,
        inline,
        lists,
        code,
        tables,
        quotes,
        fonts,
        masters,
    } = theme;
    let mut rows = vec![
        format!("theme {theme_name}"),
        format!("page {page:?}"),
        format!("typography {typography:?}"),
        format!("inline {inline:?}"),
        format!("lists {lists:?}"),
        format!("code {code:?}"),
        format!("tables {tables:?}"),
        format!("quotes {quotes:?}"),
        format!("fonts {fonts:?}"),
    ];
    rows.extend(
        colors
            .iter()
            .map(|(key, color)| format!("color {key} {color:?}")),
    );
    rows.extend(
        text.iter()
            .map(|(key, style)| format!("style {key} {style:?}")),
    );
    for Master { name, slots, decor } in masters {
        rows.push(format!("master {name}"));
        rows.extend(slots.iter().map(|slot| format!("  slot {slot:?}")));
        rows.extend(decor.iter().map(|item| format!("  decor {item:?}")));
    }
    rows.join("\n")
}

#[test]
fn resolved_theme_values_and_declaration_order_match_the_snapshots() {
    let mut settings = insta::Settings::clone_current();
    settings.set_prepend_module_to_snapshot(false);
    for bundled in sivi_theme::BUILTINS {
        let theme = sivi_theme::parse(bundled.text).unwrap();
        assert_eq!(theme.name.as_str(), bundled.name);
        settings.bind(|| {
            insta::assert_snapshot!(
                format!("resolved-{}", bundled.name),
                resolved_values(&theme)
            );
        });
    }
}

#[test]
fn a_color_change_and_a_slot_swap_each_change_the_snapshot() {
    for bundled in sivi_theme::BUILTINS {
        let theme = sivi_theme::parse(bundled.text).unwrap();
        let expected = resolved_values(&theme);

        let mut recolored = theme.clone();
        recolored.colors[0].1.red ^= 1;
        assert_ne!(resolved_values(&recolored), expected);

        let mut reordered = theme;
        let master = reordered
            .masters
            .iter_mut()
            .find(|master| master.slots.len() > 1)
            .unwrap();
        master.slots.swap(0, 1);
        assert_ne!(resolved_values(&reordered), expected);
    }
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
fn title_backgrounds_leave_the_previous_line_and_the_rule_visible() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("deck.md");
    let input = "---\ntitle: Marks\ndefault_master: title\nlang: en\n---\n# `ÇÇÇÇÇÇÇÇÇÇÇÇÇÇÇÇ` `ABCDEFGHIJKLMNOP`\n\n`code`\n\n---\n# ==`ÇÇÇÇÇÇÇÇÇÇÇÇÇÇÇÇ`== ==`ABCDEFGHIJKLMNOP`==\n\n==`code`==\n";
    sivi::publish::publish(&mut sivi::publish::Disk::default(), &path, input.as_bytes()).unwrap();
    for (theme, top, last, size, subtitle) in [
        ("plain", 184_400, 242_000, 48_000, 306_000),
        ("blank", 184_400, 242_000, 48_000, 306_000),
        ("studio", 174_000, 244_000, 56_000, 320_000),
        ("editorial", 168_400, 244_000, 56_000, 320_000),
    ] {
        let (_, judged) = judge(&Request {
            deck: &path,
            theme: Some(theme),
            sink: Sink::Nothing,
            timestamp: None,
            fonts_dir: None,
        });
        let pages = judged.unwrap().measurement;
        let rectangles = |number| {
            let mut rects: Vec<_> = pages
                .leaves
                .iter()
                .filter(|leaf| leaf.page.0 == number && leaf.kind == ItemKind::Shape)
                .map(|leaf| (leaf.bounds.origin.y.0, leaf.bounds.size.height.0))
                .filter(|&(y, _)| y > 130_000)
                .collect();
            rects.sort_unstable();
            rects
        };
        let mut wrapped = vec![(top, size), (last, size), (subtitle, 24_000)];
        let marked = rectangles(2);
        let end = |(y, height): (i64, i64)| y.saturating_add(height);
        let rule = theme == "editorial";
        if rule {
            wrapped.insert(2, (312_000, 1_000));
        }
        assert_eq!(rectangles(1), wrapped, "{theme}");
        assert_eq!(marked.len(), 6 + usize::from(rule), "{theme}");
        assert!(end(marked[0]).max(end(marked[1])) < marked[2].0, "{theme}");
        assert!(end(marked[2]).max(end(marked[3])) < marked[4].0, "{theme}");
        if rule {
            assert_eq!(marked[4], (312_000, 1_000));
            assert!(end(marked[4]) < marked[5].0);
        }
    }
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
    Ok(bound.slides().iter().map(BoundSlide::master).collect())
}

/// Whether `item` lies in `region`, whose sides a shape passes by `free` at most.
fn holds(region: Rect, item: &Leaf, free: Length) -> bool {
    let down = overrun(item.extent, region).height;
    item.overrun(region, free).max(down) == Length::ZERO
}

/// The room between the text in `region` and the edge that `align` names, or how uneven the two sides of a centered line are.
fn slack(leaves: &[Leaf], page: PageNumber, region: Rect, align: Align) -> Option<Length> {
    let texts = leaves
        .iter()
        .filter(|leaf| leaf.page == page && leaf.kind == ItemKind::Text);
    let line = texts.filter(|leaf| holds(region, leaf, Length::ZERO));
    let line = line.map(|leaf| leaf.bounds);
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
                let held = |region: &Rect| holds(*region, shape, bleed(&theme));
                if !regions.iter().any(held) {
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
