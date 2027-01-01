//! The Typst source of a bound deck: every slide placed on its own page, every bound region measured, and every author text inside a string literal.
//!
//! The emitter and the adapter share `protocol`, so the labels written here are the labels the adapter reads back.
//! Author text reaches the source only through [`string_literal`], so Typst markup in a deck is text and never code.

use crate::bind::{BoundDeck, BoundRegion, BoundSlide, SlideLayouts};
use crate::diagnostic::{Code, Diagnostic};
use crate::escape_rules::string_literal;
use crate::ir::{
    self, Alignment, AssetRef, Block, BlockBody, CodeBlock, Deck, Heading, HeadingLevel, Image,
    Inline, LinkDest, List, ListKind, Paragraph, Slide, Table,
};
use crate::length::{Length, Rect, Size};
use crate::mark_rules;
use crate::measure::{Expected, ExpectedBox, ExpectedRegion, Held};
use crate::protocol::{
    BOX_PREFIX, BoxIndex, BoxLabel, MeasureLabel, REQUIRED_KEY, RegionIndex, SLIDE_KEY, SlideIndex,
    SlideLabel,
};
use crate::softbreak_rules::{Joiner, joiner};
use crate::syntax_theme::Scheme;
use crate::theme::{
    Align, Decor, Field, FontStack, ImageStyle, InlineStyles, Layer, Mark, Measure, ScrimEdge,
    Slot, StyleName, TextStyle, Theme, Thousandths, Underline, VerticalAlign, spacing,
};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// The generated Typst source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypstSource(String);

impl TypstSource {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TypstSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Where a file the source names comes from.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum AssetOrigin {
    /// An image of the deck, relative to the deck.
    Deck(AssetRef),
    /// An image of the theme, relative to the theme.
    Theme(String),
}

/// A file the source names by its virtual path.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct AssetUse {
    pub path: String,
    pub origin: AssetOrigin,
}

/// The source, what the adapter must read back from it, the files it names, and the files it writes itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Emitted {
    pub source: TypstSource,
    pub expected: Expected,
    pub assets: Vec<AssetUse>,
    pub files: Vec<GeneratedFile>,
}

/// A file the emitter writes for the source to read, such as the theme of a code scheme.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GeneratedFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// The virtual directory of the deck's images.
pub const DECK_ASSET_PREFIX: &str = "deck/";
/// The virtual directory of the theme's images.
pub const THEME_ASSET_PREFIX: &str = "theme/";
/// The pattern in a page number format that the number replaces.
const PAGE_NUMBER_PATTERN: &str = "{n}";
/// Ordinary inline backgrounds share the line edges so a wrapped span leaves the preceding line clear.
const LINE_EDGES: &str = "top-edge: 0.88em, bottom-edge: -0.12em";
/// The default stroke under each table row.
const DEFAULT_TABLE_RULE: Length = Length::from_millipoints(500);
/// The factor of the free height a region's content shifts by, per vertical alignment.
const TOP_SHIFT: &str = "0.0";
const MIDDLE_SHIFT: &str = "0.5";
const BOTTOM_SHIFT: &str = "1.0";
/// The line breaks in Typst's raw text, with CRLF counting as one break.
const RAW_BREAKS: [char; 7] = [
    '\n', '\u{b}', '\u{c}', '\r', '\u{85}', '\u{2028}', '\u{2029}',
];
/// Space for complete frames and unwrapped code lines beyond the width and height of the page.
const UNCUT: Length = Length::from_millipoints(1_000_000_000_000);
const THOUSAND: i64 = 1000;
const HALVES: i64 = 2;
/// The heading levels of a slide title and of a section heading, which the PDF outline nests.
const TITLE_LEVEL: u8 = 1;
const SECTION_LEVEL: u8 = 2;
/// How many translucent bands a soft shadow is built from, each a third of the way out and a third as opaque.
const SHADOW_BANDS: i64 = 3;
/// The whole of a box, as Typst spells a relative length.
const FULL: &str = "100%";
/// The scrim at its clear end.
const CLEAR: Thousandths = Thousandths(0);

/// One bound region to place.
#[derive(Clone, Copy)]
struct Placement<'a> {
    slide: &'a Slide,
    region: &'a BoundRegion<'a, 'a>,
    at: (SlideIndex, RegionIndex),
}

fn lit(text: &str) -> String {
    string_literal(text).as_str().into()
}

fn half(length: Length) -> Length {
    Length::from_millipoints(length.0.checked_div(HALVES).unwrap_or(0))
}

/// A multiple of the font size, such as `1.250em`.
fn em(value: Thousandths) -> String {
    let whole = value.0.checked_div(THOUSAND).unwrap_or(0);
    let fraction = value.0.checked_rem(THOUSAND).unwrap_or(0).unsigned_abs();
    format!("{whole}.{fraction:03}em")
}

fn measure(value: Measure) -> String {
    match value {
        Measure::Points(length) => format!("{length}"),
        Measure::Em(value) => em(value),
    }
}

const fn align_name(align: Align) -> &'static str {
    match align {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
    }
}

/// The words of `pattern` around `number`, which is the page of its slide because no slide takes two pages.
fn page_number(pattern: &str, number: usize) -> String {
    let words = pattern.replace(PAGE_NUMBER_PATTERN, &number.to_string());
    format!("text({})", lit(&words))
}

const fn column_alignment(alignment: Alignment) -> &'static str {
    match alignment {
        Alignment::Unset => "auto",
        Alignment::Left => "left",
        Alignment::Center => "center",
        Alignment::Right => "right",
    }
}

const fn shift_factor(valign: VerticalAlign) -> &'static str {
    match valign {
        VerticalAlign::Top => TOP_SHIFT,
        VerticalAlign::Middle => MIDDLE_SHIFT,
        VerticalAlign::Bottom => BOTTOM_SHIFT,
    }
}

fn rule_width(theme: &Theme) -> Length {
    theme.tables.rule_width.unwrap_or(DEFAULT_TABLE_RULE)
}

/// A shape can extend beyond its box by the reach of a mark or half a table rule.
#[must_use]
pub fn bleed(theme: &Theme) -> Length {
    mark_reach(theme).max(half(rule_width(theme)))
}

/// Preserve the original allowance for shapes in paragraphs and cells.
pub(crate) fn inline_bleed(theme: &Theme) -> Length {
    mark_reach(theme).max(half(DEFAULT_TABLE_RULE))
}

fn mark_reach(theme: &Theme) -> Length {
    let InlineStyles {
        emphasis,
        strong,
        code,
        link,
        mark,
    } = &theme.inline;
    let mut reach = Length::ZERO;
    for style in [emphasis, strong, code, link, mark] {
        if let Some(marker) = &style.marker {
            reach = reach.max(marker.extent);
        }
        if let Some(underline) = &style.underline {
            reach = reach.max(underline.extent);
        }
    }
    reach
}

fn is_field_below_foreground(decor: &Decor, slots: &[Slot]) -> bool {
    let Decor::Field { region, .. } = decor else {
        return false;
    };
    slots
        .iter()
        .filter(|slot| slot.layer == Layer::Front)
        .all(|slot| {
            slot.region
                .bottom()
                .is_some_and(|end| end <= region.origin.y)
        })
}

struct Emitter<'a> {
    theme: &'a Theme,
    deck: &'a Deck,
    source: String,
    expected: Expected,
    shown_fields: Vec<Field>,
    assets: Vec<AssetUse>,
    files: Vec<GeneratedFile>,
    errors: Vec<Diagnostic>,
}

impl Emitter<'_> {
    fn push(&mut self, text: &str) {
        self.source.push_str(text);
    }

    fn internal(&mut self, message: String) {
        self.errors.push(Diagnostic::new(Code::Internal, message));
    }

    /// Promises the adapter one more box and returns the label that its content goes down under.
    fn promise(&mut self, placed: ExpectedBox) -> BoxLabel {
        let label = BoxLabel::new(BoxIndex(self.expected.boxes.len()));
        self.expected.boxes.push(placed);
        label
    }

    /// `content` over the whole width around it, under the label of the box `placed`.
    fn held(&mut self, placed: ExpectedBox, content: &str) -> String {
        let label = self.promise(placed);
        format!("[#block(width: {FULL}, {content}) <{label}>]")
    }

    /// The color `name` as Typst spells it, or black after recording that the theme lacks it.
    fn rgb(&mut self, name: &StyleName) -> String {
        let theme = self.theme;
        theme.color(name).map_or_else(
            || {
                self.internal(format!("the theme names the color `{name}` but lacks it"));
                String::from("black")
            },
            |color| {
                format!(
                    "rgb(\"#{:02x}{:02x}{:02x}\")",
                    color.red, color.green, color.blue
                )
            },
        )
    }

    /// The font list of `stack`, continuing with the theme's fallback families it does not already name.
    fn families(&self, stack: &FontStack) -> String {
        let mut listed: Vec<String> = stack
            .families()
            .map(|family| lit(family.as_str()))
            .collect();
        for family in &self.theme.typography.fallback {
            if !stack.names(family) {
                listed.push(lit(family.as_str()));
            }
        }
        format!("({},)", listed.join(", "))
    }

    /// The set rules that put a block in `style`, aligned by `align` when it overrides the style.
    fn settings(&mut self, style: &TextStyle, align: Option<Align>) -> String {
        let leading = spacing(style.size, style.line_height, Measure::Points(Length::ZERO));
        let fill = self.rgb(&style.color);
        format!(
            "set text(font: {}, size: {}, weight: {}, fill: {}); set par(leading: {leading}, justify: false); set align({});",
            self.families(&style.font),
            style.size,
            style.weight.value(),
            fill,
            align_name(align.unwrap_or(style.align))
        )
    }

    fn styled(&mut self, style: &TextStyle, align: Option<Align>, inner: &str) -> String {
        format!("{{ {} {inner} }}", self.settings(style, align))
    }

    fn preamble(&mut self) {
        let theme = self.theme;
        let fill = self.rgb(&theme.page.background);
        self.push(&format!(
            "#set page(width: {}, height: {}, margin: 0pt, fill: {fill})\n",
            theme.page.size.width, theme.page.size.height
        ));
        let first = theme
            .typography
            .fallback
            .first()
            .cloned()
            .map(FontStack::single)
            .or_else(|| theme.text.first().map(|(_, style)| style.font.clone()));
        let lang = self.deck.head.lang.as_ref().map_or(String::new(), |lang| {
            let region = lang
                .as_str()
                .split_once('-')
                .map_or(String::new(), |(_, region)| {
                    format!(", region: {}", lit(region))
                });
            format!(", lang: {}{region}", lit(lang.primary()))
        });
        if let Some(stack) = first {
            self.push(&format!(
                "#set text(font: {}, fallback: false, overhang: false, {LINE_EDGES}{lang})\n",
                self.families(&stack)
            ));
        }
        self.push("#set par(justify: false, spacing: 0pt)\n");
        self.push("#show quote.where(block: true): set pad(x: 0pt)\n");
        if let Some(title) = &self.deck.head.title {
            self.push(&format!("#set document(title: {})\n", lit(title.as_str())));
        }
        if let Some(author) = &self.deck.head.author {
            self.push(&format!(
                "#set document(author: {})\n",
                lit(author.as_str())
            ));
        }
        self.push("#set document(date: auto)\n");
        self.push("#set heading(numbering: none, outlined: true, bookmarked: true)\n");
        let highlight = if theme.code.highlight {
            ""
        } else {
            ", theme: none"
        };
        self.push(&format!(
            "#set raw(tab-size: {}{highlight})\n",
            theme.code.tab_width
        ));
        self.push(&format!(
            "#show raw: set text(font: {})\n",
            self.families(&theme.code.font)
        ));
    }

    fn marker(&mut self, index: SlideIndex) {
        self.push(&format!(
            "#metadata(({SLIDE_KEY}: {})) <{}>\n",
            index.0,
            SlideLabel::new(index)
        ));
    }

    fn slide(&mut self, bound: &BoundSlide<'_, '_>) {
        let master = bound.master();
        let slide = bound.source();
        let first_trailing_field = master
            .decor
            .iter()
            .rposition(|decor| !is_field_below_foreground(decor, &master.slots))
            .map_or(0, |index| index.saturating_add(1));
        let mut byline = String::new();
        for layer in [Layer::Back, Layer::Front] {
            if layer == Layer::Front {
                let mut decor = master.decor.iter().enumerate();
                for (order, item) in decor.by_ref().take(first_trailing_field) {
                    self.decor(bound.index, order, item, slide.number);
                }
                let start = self.source.len();
                for (order, item) in decor {
                    self.decor(bound.index, order, item, slide.number);
                }
                byline = self.source.split_off(start);
            }
            for (number, region) in bound.regions.iter().enumerate() {
                let Ok(index) = u32::try_from(number) else {
                    self.internal(format!("slide {} has too many regions", slide.number));
                    continue;
                };
                if region.slot().layer != layer {
                    continue;
                }
                self.region(Placement {
                    slide,
                    region,
                    at: (bound.index, RegionIndex(index)),
                });
            }
        }
        self.push(&byline);
    }

    /// The value of a head field, when the deck sets it.
    fn field(&self, field: Field) -> Option<String> {
        let head = &self.deck.head;
        match field {
            Field::Title => head
                .title
                .as_ref()
                .map(|title| String::from(title.as_str())),
            Field::Author => head
                .author
                .as_ref()
                .map(|author| String::from(author.as_str())),
            Field::Date => head.date.map(|date| format!("{date}")),
        }
    }

    /// A line of the decor, at the edge that `align` names whatever its text style says.
    fn line(&mut self, style: &StyleName, align: Align, content: &str) -> String {
        let Some(style) = self.theme.text_style(style) else {
            self.internal(format!(
                "a decor names the style `{style}`, which the theme lacks"
            ));
            return String::from("none");
        };
        self.styled(style, Some(align), &format!("par({content})"))
    }

    /// Puts `drawn` down over the middle of the area of `placed`, under the label of its box.
    fn place(&mut self, placed: ExpectedBox, drawn: &str, artifact: Option<&str>) {
        let Rect { origin, size } = placed.bounds;
        let label = self.promise(placed);
        let tag = artifact.map_or_else(String::new, |kind| {
            format!("  drawn = pdf.artifact(kind: {}, drawn)\n", lit(kind))
        });
        self.push(&format!(
            "#place(top + left, dx: {}, dy: {}, block(width: {width}, height: {UNCUT}, {{\n  let drawn = {drawn}\n{tag}  context {{\n    let shift = calc.max(0pt, ({height} - measure(width: {width}, drawn).height) * {MIDDLE_SHIFT})\n    place(top + left, dy: shift, [#block(width: {width}, drawn) <{label}>])\n  }}\n}}))\n",
            origin.x,
            origin.y,
            width = size.width,
            height = size.height
        ));
    }

    fn decor(&mut self, slide: SlideIndex, order: usize, decor: &Decor, number: usize) {
        let placed = ExpectedBox {
            slide,
            holds: Held::Decor(order),
            bounds: decor.region(),
        };
        let Size { width, height } = placed.bounds.size;
        let drawn = match decor {
            Decor::Rect { color, .. } => {
                let fill = self.rgb(color);
                format!("rect(width: {width}, height: {height}, fill: {fill}, stroke: none)")
            }
            Decor::Image { path, .. } => {
                let virtual_path = format!("{THEME_ASSET_PREFIX}{path}");
                self.assets.push(AssetUse {
                    path: virtual_path.clone(),
                    origin: AssetOrigin::Theme(path.clone()),
                });
                format!(
                    "image({}, width: {width}, height: {height}, fit: \"contain\")",
                    lit(&virtual_path)
                )
            }
            Decor::PageNumber {
                text,
                align,
                format: pattern,
                ..
            } => self.line(text, *align, &page_number(pattern, number)),
            Decor::Field {
                text, align, field, ..
            } => {
                let Some(value) = self.field(*field) else {
                    return;
                };
                self.line(text, *align, &format!("text({})", lit(&value)))
            }
        };
        let artifact = match decor {
            Decor::PageNumber { .. } => Some("page-number"),
            Decor::Image { .. } | Decor::Rect { .. } => Some("other"),
            Decor::Field { field, .. } if self.shown_fields.contains(field) => {
                Some("pagination-other")
            }
            Decor::Field { field, .. } => {
                self.shown_fields.push(*field);
                None
            }
        };
        self.place(placed, &drawn, artifact);
    }

    /// A backdrop: the slot's one image, placed behind the content.
    fn backdrop(&mut self, placement: Placement<'_>) {
        let Placement {
            slide,
            region,
            at: (slide_index, region_index),
        } = placement;
        let slot = region.slot();
        let Some(BlockBody::Image(image)) = region.blocks().first().map(|block| &block.body) else {
            self.internal(format!(
                "slide {} binds the backdrop `{}` to something other than one image",
                slide.number, slot.name
            ));
            return;
        };
        let bounds = slot.region;
        let picture = self.image(image, &slot.image, bounds, true);
        let placed = ExpectedBox {
            slide: slide_index,
            holds: Held::Backdrop(region_index),
            bounds,
        };
        self.place(placed, &picture, None);
    }

    fn region(&mut self, placement: Placement<'_>) {
        if placement.region.slot().layer == Layer::Back {
            self.backdrop(placement);
            return;
        }
        let Placement {
            region,
            at: (slide_index, region_index),
            ..
        } = placement;
        let slot = region.slot();
        let sole = region.blocks().len() == 1;
        let mut parts = Vec::new();
        let mut pictures = 0_usize;
        for &block in region.blocks() {
            let placed = ExpectedBox {
                slide: slide_index,
                holds: Held::Block(region_index, parts.len()),
                bounds: slot.region,
            };
            if let Some(content) = self.part(placed, slot, block, sole) {
                if !sole && matches!(block.body, BlockBody::Image(_)) {
                    pictures = pictures.saturating_add(1);
                }
                parts.push(self.held(placed, &content));
            }
        }
        if parts.is_empty() {
            return;
        }
        let bounds: Rect = slot.region;
        let (width, height) = (bounds.size.width, bounds.size.height);
        let (size, gap) = self.theme.slot_size_and_spacing(slot);
        let (parameter, layout) = if pictures == 0 {
            (
                "",
                format!(
                    "let body = stack(dir: ttb, spacing: {gap}, ..parts)\n    let required = measure(width: {width}, body).height"
                ),
            )
        } else {
            (
                "(picture-height)",
                format!(
                    "let all(h) = stack(dir: ttb, spacing: {gap}, ..parts(h))\n    let base = measure(width: {width}, all({size})).height\n    let required = calc.max({height}, base)\n    let body = all({size} + (required - base) / {pictures})"
                ),
            )
        };
        let label = MeasureLabel::new(slide_index, region_index);
        let factor = shift_factor(slot.valign);
        let held = self.promise(ExpectedBox {
            slide: slide_index,
            holds: Held::Region(region_index),
            bounds,
        });
        self.push(&format!(
            "#place(top + left, dx: {}, dy: {}, block(width: {width}, height: {UNCUT}, {{\n  let parts{parameter} = ({},)\n  context {{\n    {layout}\n    let shift = calc.max(0pt, ({height} - required) * {factor})\n    [#metadata(({REQUIRED_KEY}: required)) <{label}>]\n    place(top + left, dy: shift, [#block(width: {width}, body) <{held}>])\n  }}\n}}))\n",
            bounds.origin.x,
            bounds.origin.y,
            parts.join(", ")
        ));
        self.expected.regions.push(ExpectedRegion {
            slide: slide_index,
            region: region_index,
        });
    }

    fn part(
        &mut self,
        outer: ExpectedBox,
        slot: &Slot,
        block: &Block,
        sole: bool,
    ) -> Option<String> {
        let theme = self.theme;
        let name = if let BlockBody::Heading(heading) = &block.body
            && heading.level == HeadingLevel::Section
        {
            slot.heading_style.as_ref().unwrap_or(&slot.text)
        } else {
            &slot.text
        };
        let Some(style) = theme.text_style(name) else {
            self.internal(format!(
                "slot `{}` names the text style `{name}`, which the theme lacks",
                slot.name
            ));
            return None;
        };
        let code = match &block.body {
            BlockBody::Heading(heading) => self.heading(slot, style, heading),
            BlockBody::Paragraph(paragraph) => {
                let inner = self.paragraph(paragraph);
                self.styled(style, slot.align, &inner)
            }
            BlockBody::List(list) => {
                let gap = spacing(style.size, style.line_height, theme.lists.gap);
                let inner = self.list(outer, list, gap);
                self.styled(style, slot.align, &inner)
            }
            BlockBody::Code(code) => self.code(outer, style, code),
            BlockBody::Quote(paragraph) => self.quote(outer, style, slot.align, paragraph),
            BlockBody::Image(image) => self.image(image, &slot.image, slot.region, sole),
            BlockBody::Table(table) => {
                let inner = self.table(outer, table);
                let Some(table_style) = theme.text_style(&theme.tables.text) else {
                    self.internal(format!(
                        "the tables name the text style `{}`, which the theme lacks",
                        theme.tables.text
                    ));
                    return None;
                };
                self.styled(table_style, slot.align, &inner)
            }
        };
        Some(code)
    }

    fn heading(&mut self, slot: &Slot, style: &TextStyle, heading: &Heading) -> String {
        let level = match heading.level {
            HeadingLevel::Title => TITLE_LEVEL,
            HeadingLevel::Section => SECTION_LEVEL,
        };
        let inner = self.inlines(&heading.inlines);
        let fill = self.rgb(&style.color);
        let leading = spacing(style.size, style.line_height, Measure::Points(Length::ZERO));
        let rules = format!(
            "show heading: set text(font: {}, size: {}, weight: {}, fill: {fill}); show heading: set block(above: 0pt, below: 0pt); show heading: set par(leading: {leading}, justify: false);",
            self.families(&style.font),
            style.size,
            style.weight.value()
        );
        self.styled(
            style,
            slot.align,
            &format!("{rules} heading(level: {level}, {inner})"),
        )
    }

    fn paragraph(&mut self, paragraph: &Paragraph) -> String {
        format!("par({})", self.inlines(&paragraph.inlines))
    }

    /// A quotation behind its bar, whose center the outset moves from the edge of the block to half the width of the bar inside.
    fn quote(
        &mut self,
        outer: ExpectedBox,
        style: &TextStyle,
        align: Option<Align>,
        paragraph: &Paragraph,
    ) -> String {
        let quotes = &self.theme.quotes;
        let (indent, width) = (quotes.indent, quotes.bar_width);
        let outset = Length::ZERO.saturating_sub(half(width));
        let bar = self.rgb(&quotes.bar);
        let inner = self.paragraph(paragraph);
        let Held::Block(region, part) = outer.holds else {
            self.internal(String::from("a quotation has no enclosing block"));
            return String::new();
        };
        let inset = ExpectedBox {
            holds: Held::Quote(region, part),
            ..outer
        };
        let inner = self.held(inset, &inner);
        self.styled(
            style,
            align,
            &format!(
                "block(width: 100%, inset: (left: {indent}), outset: (left: {outset}), stroke: (left: {width} + {bar}), quote(block: true, quotes: false, {inner}))"
            ),
        )
    }

    /// Reserve consecutive labels for the lines of a single raw block.
    fn code_labels(&mut self, outer: ExpectedBox, text: &str) {
        let Held::Block(region, part) = outer.holds else {
            self.internal(String::from("a code line has no enclosing block"));
            return;
        };
        let count = text
            .split(RAW_BREAKS)
            .count()
            .saturating_sub(text.matches("\r\n").count());
        self.expected
            .boxes
            .extend((0..count).map(|line| ExpectedBox {
                holds: Held::CodeLine(region, part, line),
                ..outer
            }));
    }

    fn code(&mut self, outer: ExpectedBox, style: &TextStyle, code: &CodeBlock) -> String {
        let theme = self.theme;
        let layout = theme.code.spacing();
        let leading = layout.leading;
        // A scheme brings its own background and foreground, and the theme file the highlighter reads.
        let (fill, background, scheme_rule) = match &theme.code.theme {
            Some(scheme) => {
                let path = self.scheme_file(scheme);
                (
                    format!("rgb({})", lit(&scheme.foreground().to_string())),
                    format!("rgb({})", lit(&scheme.background().to_string())),
                    format!(" set raw(theme: {});", lit(&path)),
                )
            }
            None => (
                self.rgb(&style.color),
                self.rgb(&theme.code.background),
                String::new(),
            ),
        };
        let lang = code.language.as_ref().map_or(String::new(), |language| {
            format!(", lang: {}", lit(language))
        });
        // The raw element sets its own font, so only a show-set rule reaches it.
        let first = self.expected.boxes.len();
        let rules = format!(
            "show raw: set text(font: {}, size: {}, fill: {fill}); set par(leading: {leading}, justify: false); set align(left); \
             show raw.line: it => {{ \
             let part = if it.text == \"\" {{ box(width: 0pt, hide(sym.space.nobreak)) }} else {{ box(it) }}; \
             [#part#label(\"{BOX_PREFIX}\" + str({first} + it.number - 1))] }};{scheme_rule}",
            self.families(&theme.code.font),
            theme.code.size
        );
        let text = code
            .text
            .split('\n')
            .map(|line| line.trim_end_matches([' ', '\t']))
            .collect::<Vec<_>>()
            .join("\n");
        self.code_labels(outer, &text);
        let raw = format!("raw(block: true{lang}, {})", lit(&text));
        format!(
            "{{ {rules} block(width: 100%, fill: {background}, inset: {}, block(width: {UNCUT}, {raw})) }}",
            layout.inset
        )
    }

    /// The virtual path of the scheme's theme file, written once for the world to serve.
    fn scheme_file(&mut self, scheme: &Scheme) -> String {
        let file = scheme.theme_file();
        if !self.files.iter().any(|known| known.path == file.path()) {
            self.files.push(GeneratedFile {
                path: String::from(file.path()),
                bytes: file.text().as_bytes().to_vec(),
            });
        }
        String::from(file.path())
    }

    /// An image: styled in a box the size of its region when it fills the slot alone, or at the region's width in a stack.
    fn image(&mut self, image: &Image, style: &ImageStyle, bounds: Rect, sole: bool) -> String {
        let virtual_path = format!("{DECK_ASSET_PREFIX}{}", image.path.as_str());
        if !self.assets.iter().any(|asset| asset.path == virtual_path) {
            self.assets.push(AssetUse {
                path: virtual_path.clone(),
                origin: AssetOrigin::Deck(image.path.clone()),
            });
        }
        let source = lit(&virtual_path);
        let alt = lit(image.alt.as_str());
        if !sole {
            return format!(
                "image({source}, alt: {alt}, width: {FULL}, height: picture-height, fit: \"contain\")"
            );
        }
        self.framed(style, bounds, &source, &alt)
    }

    /// The box of a sole image: the shadow's bands behind a clipped, rounded box that holds the image and its scrim.
    fn framed(&mut self, style: &ImageStyle, bounds: Rect, source: &str, alt: &str) -> String {
        let (width, height) = (bounds.size.width, bounds.size.height);
        // The shadow reaches right and down inside the region, so the box gives up that much.
        let reach = style
            .shadow
            .as_ref()
            .map_or(Length::ZERO, |shadow| shadow.offset);
        let inner_width = width.saturating_sub(reach).max(Length::ZERO);
        let inner_height = height.saturating_sub(reach).max(Length::ZERO);
        let radius = style.radius;
        let mut pieces: Vec<String> = Vec::new();
        if let Some(shadow) = &style.shadow {
            let band_opacity = Thousandths(shadow.opacity.0.checked_div(SHADOW_BANDS).unwrap_or(0));
            let fill = self.rgba(&shadow.color, band_opacity);
            for band in 1..=SHADOW_BANDS {
                let step = Length::from_millipoints(
                    reach
                        .0
                        .saturating_mul(band)
                        .checked_div(SHADOW_BANDS)
                        .unwrap_or(0),
                );
                pieces.push(format!(
                    "place(top + left, dx: {step}, dy: {step}, rect(width: {inner_width}, height: {inner_height}, radius: {radius}, fill: {fill}, stroke: none)); "
                ));
            }
        }
        let scrim = style.scrim.as_ref().map_or_else(String::new, |scrim| {
            let solid = self.rgba(&scrim.color, scrim.opacity);
            let clear = self.rgba(&scrim.color, CLEAR);
            let (first, last) = match scrim.from {
                ScrimEdge::Bottom => (clear, solid),
                ScrimEdge::Top => (solid, clear),
            };
            format!(
                "; place(top + left, rect(width: {FULL}, height: {FULL}, fill: gradient.linear(dir: ttb, {first}, {last}), stroke: none))"
            )
        });
        pieces.push(format!(
            "block(width: {inner_width}, height: {inner_height}, clip: true, radius: {radius}, {{ image({source}, alt: {alt}, width: {FULL}, height: {FULL}, fit: {}){scrim} }})",
            lit(style.fit.name())
        ));
        format!(
            "block(width: {width}, height: {height}, {{ {} }})",
            pieces.concat()
        )
    }

    fn list(&mut self, outer: ExpectedBox, list: &List, gap: Length) -> String {
        let Held::Block(region, part) = outer.holds else {
            self.internal(String::from("a list has no enclosing block"));
            return String::new();
        };
        let theme = self.theme;
        let mut items = Vec::new();
        for item in &list.items {
            let placed = ExpectedBox {
                holds: Held::ListItem(region, part, item.span),
                ..outer
            };
            let text = self.inlines(&item.inlines);
            let body = if let Some(nested) = &item.nested {
                let label = self.promise(placed);
                let child = self.list(outer, nested, gap);
                format!("[#box(width: {FULL}, {text}) <{label}>] + {child}")
            } else {
                self.held(placed, &text)
            };
            items.push(body);
        }
        let spacing = format!(
            "indent: 0pt, body-indent: {}, spacing: {gap}, tight: true",
            measure(theme.lists.indent)
        );
        match list.kind {
            ListKind::Bullet => {
                let markers: Vec<String> = theme
                    .lists
                    .bullets
                    .iter()
                    .map(|bullet| format!("text({})", lit(bullet)))
                    .collect();
                let items: Vec<String> = items
                    .into_iter()
                    .map(|body| format!("list.item({body})"))
                    .collect();
                format!(
                    "list(marker: ({},), {spacing}, {})",
                    markers.join(", "),
                    items.join(", ")
                )
            }
            ListKind::Ordered { start } => {
                let items: Vec<String> = items
                    .into_iter()
                    .map(|body| format!("enum.item({body})"))
                    .collect();
                format!(
                    "enum(start: {start}, numbering: {}, {spacing}, {})",
                    lit(&theme.lists.ordered),
                    items.join(", ")
                )
            }
        }
    }

    fn cell(&mut self, outer: ExpectedBox, row: usize, content: &str) -> String {
        let Held::Block(region, part) = outer.holds else {
            self.internal(String::from("a table cell has no enclosing block"));
            return String::new();
        };
        let label = self.promise(ExpectedBox {
            holds: Held::Cell(region, part, row),
            ..outer
        });
        format!("[#block({content}) <{label}>]")
    }

    fn table(&mut self, outer: ExpectedBox, table: &Table) -> String {
        let theme = self.theme;
        let thickness = rule_width(theme);
        let line = (thickness != Length::ZERO).then(|| {
            let rule = self.rgb(&theme.tables.rule);
            format!("table.hline(stroke: {thickness} + {rule})")
        });
        let columns = alloc::vec!["auto"; table.header.cells.len()].join(", ");
        let padding = theme.tables.padding;
        let gutter = theme
            .tables
            .gutter
            .unwrap_or_else(|| padding.saturating_add(padding));
        let alignments: Vec<&str> = table
            .alignments
            .iter()
            .map(|alignment| column_alignment(*alignment))
            .collect();
        let mut header = Vec::new();
        for cell in &table.header.cells {
            let inner = self.inlines(cell);
            let weight = theme.tables.header_weight.value();
            let content = format!("text(weight: {weight}, {inner})");
            header.push(self.cell(outer, 0, &content));
        }
        let mut cells: Vec<String> = line.iter().cloned().collect();
        for (index, row) in table.rows.iter().enumerate() {
            for cell in &row.cells {
                let content = self.inlines(cell);
                cells.push(self.cell(outer, index.saturating_add(1), &content));
            }
            cells.extend(line.iter().cloned());
        }
        format!(
            "grid(columns: (auto, 1fr), table(columns: ({columns},), align: ({},), column-gutter: {gutter}, inset: (x: 0pt, y: {padding}), stroke: none, table.header({},), {}), [])",
            alignments.join(", "),
            header.join(", "),
            cells.join(", ")
        )
    }

    /// Wraps `inner` in the text changes of `mark`.
    fn marked(&mut self, mark: &Mark, inner: String) -> String {
        let mut arguments = Vec::new();
        if mark.italic {
            arguments.push(String::from("style: \"italic\""));
        }
        if let Some(weight) = mark.weight {
            arguments.push(format!("weight: {}", weight.value()));
        }
        if let Some(color) = &mark.color {
            arguments.push(format!("fill: {}", self.rgb(color)));
        }
        if let Some(font) = &mark.font {
            arguments.push(format!("font: {}", self.families(font)));
        }
        let mut content = if arguments.is_empty() {
            inner
        } else {
            format!("text({}, {inner})", arguments.join(", "))
        };
        if let Some(background) = &mark.background {
            content = format!(
                "highlight(fill: {}, {LINE_EDGES}, {content})",
                self.rgb(background)
            );
        }
        if let Some(marker) = &mark.marker {
            content = format!(
                "highlight(fill: {}, top-edge: \"{}\", bottom-edge: \"{}\", extent: {}, radius: {}, {content})",
                self.rgba(&marker.color, marker.opacity),
                marker.top.name(),
                marker.bottom.name(),
                marker.extent,
                marker.radius
            );
        }
        if let Some(underline) = &mark.underline {
            let prefix = self.underline_arguments(underline);
            content = format!("underline({prefix}{content})");
        }
        content
    }

    /// The arguments of `underline` before its body, each followed by a comma, or nothing for the plain line.
    fn underline_arguments(&mut self, underline: &Underline) -> String {
        let mut pieces: Vec<String> = Vec::new();
        let color = underline
            .color
            .as_ref()
            .map(|name| self.rgba(name, underline.opacity));
        let stroke = match (underline.thickness, color) {
            (Some(thickness), Some(color)) => Some(format!("{thickness} + {color}")),
            (Some(thickness), None) => Some(format!("{thickness}")),
            (None, Some(color)) => Some(color),
            (None, None) => None,
        };
        if let Some(stroke) = stroke {
            pieces.push(format!("stroke: {stroke}, "));
        }
        if let Some(offset) = underline.offset {
            pieces.push(format!("offset: {offset}, "));
        }
        if underline.extent != Length::ZERO {
            pieces.push(format!("extent: {}, ", underline.extent));
        }
        if underline.behind {
            pieces.push(String::from("background: true, evade: false, "));
        }
        pieces.concat()
    }

    /// The color `name` at `opacity`, as `rgb("#rrggbbaa")`.
    fn rgba(&mut self, name: &StyleName, opacity: Thousandths) -> String {
        let Some(alpha) = mark_rules::alpha(opacity) else {
            self.internal(format!(
                "the theme sets the opacity {} thousandths, which leaves clear to solid",
                opacity.0
            ));
            return self.rgb(name);
        };
        if alpha == mark_rules::OPAQUE {
            return self.rgb(name);
        }
        let theme = self.theme;
        theme.color(name).map_or_else(
            || {
                self.internal(format!("the theme names the color `{name}` but lacks it"));
                String::from("black")
            },
            |color| {
                format!(
                    "rgb(\"#{:02x}{:02x}{:02x}{alpha:02x}\")",
                    color.red, color.green, color.blue
                )
            },
        )
    }

    fn link(&mut self, dest: &LinkDest, inner: String) -> String {
        match dest {
            LinkDest::Url(url) => format!("link({}, {inner})", lit(url)),
            LinkDest::Slide(id) => {
                let target = self
                    .deck
                    .slides
                    .iter()
                    .position(|slide| slide.id.as_ref() == Some(id));
                let Some(position) = target else {
                    self.internal(format!(
                        "a link names the slide `{id}`, which the deck lacks"
                    ));
                    return inner;
                };
                let Ok(index) = u32::try_from(position) else {
                    self.internal(format!(
                        "the slide `{id}` lies beyond the slides the adapter counts"
                    ));
                    return inner;
                };
                format!(
                    "link(label({}), {inner})",
                    lit(SlideLabel::new(SlideIndex(index)).as_str())
                )
            }
        }
    }

    /// The space a soft break becomes between `inlines[..index]` and the rest, or nothing between East Asian characters.
    fn soft_break(inlines: &[Inline], index: usize) -> Option<String> {
        let before = inlines
            .get(..index)
            .map(ir::plain_text)
            .and_then(|text| text.as_str().chars().last());
        let after = inlines
            .get(index.saturating_add(1)..)
            .map(ir::plain_text)
            .and_then(|text| text.as_str().chars().next());
        if let (Some(before), Some(after)) = (before, after)
            && joiner(before, after) == Joiner::Nothing
        {
            return None;
        }
        Some(format!("text({})", lit(" ")))
    }

    /// The content of inlines as one Typst expression.
    fn inlines(&mut self, inlines: &[Inline]) -> String {
        self.inline_run(inlines, true)
    }

    /// Only the last run of the paragraph can discard a trailing blank.
    fn inline_run(&mut self, inlines: &[Inline], ends_line: bool) -> String {
        let theme = self.theme;
        let mut pieces = Vec::new();
        for (index, inline) in inlines.iter().enumerate() {
            let last = ends_line && index.saturating_add(1) == inlines.len();
            let text = |value: &str| {
                let visible = if last {
                    value.trim_end_matches([' ', '\t', '\u{a0}'])
                } else {
                    value
                };
                format!("text({})", lit(visible))
            };
            let piece = match inline {
                Inline::Text(value) => text(value),
                Inline::Emph(inner) => {
                    let inner = self.inline_run(inner, last);
                    self.marked(&theme.inline.emphasis, inner)
                }
                Inline::Strong(inner) => {
                    let inner = self.inline_run(inner, last);
                    self.marked(&theme.inline.strong, inner)
                }
                Inline::Code(value) => self.marked(&theme.inline.code, text(value)),
                Inline::Strike(inner) => format!("strike({})", self.inline_run(inner, last)),
                Inline::Mark(inner) => {
                    let inner = self.inline_run(inner, last);
                    self.marked(&theme.inline.mark, inner)
                }
                Inline::Link {
                    dest,
                    inlines: inner,
                } => {
                    let inner = self.inline_run(inner, last);
                    let marked = self.marked(&theme.inline.link, inner);
                    self.link(dest, marked)
                }
                Inline::SoftBreak => match Self::soft_break(inlines, index) {
                    Some(space) => space,
                    None => continue,
                },
            };
            pieces.push(piece);
        }
        if pieces.is_empty() {
            format!("text({})", lit(""))
        } else {
            pieces.join(" + ")
        }
    }
}

/// Bind a deck and emit the corresponding source from the parsed theme alone.
///
/// # Errors
///
/// Returns the diagnostics of the first stage that fails.
pub fn compose<'deck, 'theme>(
    deck: &'deck Deck,
    theme: &'theme Theme,
) -> Result<(BoundDeck<'deck, 'theme>, Emitted), Vec<Diagnostic>> {
    let bound = crate::bind::bind(deck, theme)?;
    let emitted = bound.typst_source()?;
    Ok((bound, emitted))
}

impl BoundDeck<'_, '_> {
    /// Emit the Typst source, expected measurements, and assets for the bound slides.
    ///
    /// # Errors
    ///
    /// Returns internal diagnostics if the emitter cannot place the binding or a count exceeds the adapter's range.
    pub fn typst_source(&self) -> Result<Emitted, Vec<Diagnostic>> {
        self.layouts().typst_source()
    }
}

impl SlideLayouts<'_, '_> {
    /// Emit a marker for every slide and content for each successful binding.
    ///
    /// # Errors
    ///
    /// Returns diagnostics for invalid placements or counts beyond the adapter's range.
    pub fn typst_source(&self) -> Result<Emitted, Vec<Diagnostic>> {
        let mut emitter = Emitter {
            theme: self.theme(),
            deck: self.deck(),
            source: String::new(),
            expected: Expected::default(),
            shown_fields: Vec::new(),
            assets: Vec::new(),
            files: Vec::new(),
            errors: Vec::new(),
        };
        emitter.preamble();
        match u32::try_from(self.deck().slides.len()) {
            Ok(slides) => emitter.expected.slides = slides,
            Err(_beyond) => emitter.internal(String::from(
                "the deck holds more slides than the adapter counts",
            )),
        }
        for position in 0..emitter.expected.slides {
            if position > 0 {
                emitter.push("#pagebreak()\n");
            }
            let index = SlideIndex(position);
            emitter.marker(index);
            if let Some(slide) = self.selected(index) {
                emitter.slide(slide);
            }
        }
        if emitter.errors.is_empty() {
            Ok(Emitted {
                source: TypstSource(emitter.source),
                expected: emitter.expected,
                assets: emitter.assets,
                files: emitter.files,
            })
        } else {
            Err(emitter.errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AssetOrigin, DECK_ASSET_PREFIX, bleed};
    use crate::bind::bind;
    use crate::diagnostic::Diagnostic;
    use crate::ir::{
        Alignment, AssetRef, Block, BlockBody, CodeBlock, Deck, Head, Heading, HeadingLevel, Image,
        Inline, LinkDest, List, ListItem, ListKind, Paragraph, PlainText, Slide, Table, TableRow,
    };
    use crate::length::{Length, Point, Rect, Size};
    use crate::measure::Held;
    use crate::protocol::{BoxIndex, RegionIndex, SlideIndex};
    use crate::span::Span;
    use crate::syntax_theme::Scheme;
    use crate::text::{Identifier, Lang};
    use crate::theme::fixture::{family, slot, style, tiny};
    use crate::theme::{
        Align, Binding, BlockKindSet, BottomEdge, Color, Decor, InlineStyles, Mark, Marker, Slot,
        Theme, Thousandths, TopEdge, Underline,
    };
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    const WIDTH_MILLIPOINTS: i64 = 400_000;
    const HEIGHT_MILLIPOINTS: i64 = 100_000;

    fn region(y: i64) -> Rect {
        Rect::new(
            Point {
                x: Length::ZERO,
                y: Length::from_millipoints(y),
            },
            Size {
                width: Length::from_millipoints(WIDTH_MILLIPOINTS),
                height: Length::from_millipoints(HEIGHT_MILLIPOINTS),
            },
        )
    }

    /// The theme `tiny` with a master `page`: a title, a body of paragraphs, lists, and images, and a page number.
    fn theme() -> Theme {
        let mut theme = tiny();
        theme.typography.fallback = vec![family()];
        theme.quotes.bar_width = Length::from_millipoints(3_000);
        theme.quotes.indent = Length::from_millipoints(24_000);
        let mut page = crate::theme::fixture::master("page", &[]);
        page.slots = vec![
            Slot {
                binds: Binding::Title,
                accepts: BlockKindSet::EMPTY,
                region: region(0),
                ..slot("title")
            },
            Slot {
                accepts: BlockKindSet::EMPTY
                    .with(crate::ir::BlockKind::Paragraph)
                    .with(crate::ir::BlockKind::List)
                    .with(crate::ir::BlockKind::Image),
                region: region(HEIGHT_MILLIPOINTS),
                align: Some(Align::Center),
                ..slot("body")
            },
        ];
        page.decor = vec![Decor::PageNumber {
            region: region(2 * HEIGHT_MILLIPOINTS),
            text: style("meta"),
            align: Align::Right,
            format: String::from("p. {n}"),
        }];
        theme.masters.push(page);
        theme
    }

    fn block(body: BlockBody) -> Block {
        Block {
            body,
            span: Span::line(1, 1),
        }
    }

    fn slide(number: usize, id: Option<&str>, blocks: Vec<Block>) -> Slide {
        Slide {
            master: Some(Identifier::new("page").unwrap()),
            id: id.map(|name| Identifier::new(name).unwrap()),
            ..Slide::with_blocks(number, blocks)
        }
    }

    /// Two slides: a title with a paragraph of soft breaks, marks, and a slide link, then a list; and twice the same image.
    fn sample() -> Deck {
        Deck {
            head: Head {
                lang: Some(Lang::new("ja").unwrap()),
                ..Head::default()
            },
            slides: vec![
                slide(
                    1,
                    Some("first"),
                    vec![
                        block(BlockBody::Heading(Heading {
                            level: HeadingLevel::Title,
                            inlines: vec![Inline::Text(String::from("say \"hi\" #no"))],
                        })),
                        block(BlockBody::Paragraph(Paragraph {
                            inlines: vec![
                                Inline::Text(String::from("猫")),
                                Inline::SoftBreak,
                                Inline::Text(String::from("犬")),
                                Inline::SoftBreak,
                                Inline::Emph(vec![Inline::Text(String::from("x"))]),
                                Inline::Link {
                                    dest: LinkDest::Slide(Identifier::new("second").unwrap()),
                                    inlines: vec![Inline::Text(String::from("go"))],
                                },
                            ],
                        })),
                        block(BlockBody::List(List {
                            kind: ListKind::Ordered { start: 3 },
                            items: vec![ListItem {
                                span: Span::line(1, 1),
                                inlines: vec![Inline::Code(String::from("c"))],
                                nested: None,
                            }],
                        })),
                    ],
                ),
                slide(
                    2,
                    Some("second"),
                    vec![
                        block(BlockBody::Image(Image {
                            path: AssetRef::new("pics/a.svg").unwrap(),
                            alt: PlainText::default(),
                        })),
                        block(BlockBody::Image(Image {
                            path: AssetRef::new("pics/a.svg").unwrap(),
                            alt: PlainText::default(),
                        })),
                    ],
                ),
            ],
        }
    }

    #[test]
    fn a_slot_adds_its_own_gap_to_the_leading_between_blocks_only() {
        use crate::theme::Measure;
        let mut theme = theme();
        theme.text[0].1.line_height = Thousandths(1450);
        for gap in [
            Measure::Points(Length::from_millipoints(6000)),
            Measure::Em(Thousandths(250)),
        ] {
            theme.masters.last_mut().unwrap().slots[1].gap = Some(gap);
            let (_, emitted) = super::compose(&sample(), &theme).unwrap();
            let source = emitted.source.as_str();
            for part in [
                "stack(dir: ttb, spacing: 16.800pt, ..parts)",
                "stack(dir: ttb, spacing: 16.800pt, ..parts(h))",
                "spacing: 19.200pt, tight: true",
                "set par(leading: 10.800pt, justify: false); set align(center);",
            ] {
                assert!(source.contains(part));
            }
            assert!(source.contains("stack(dir: ttb, spacing: 25.200pt, ..parts)"));
        }
    }

    #[test]
    fn headings_and_paragraphs_share_leading_but_lists_add_their_own_gap() {
        let mut theme = theme();
        theme.text[0].1.line_height = Thousandths(1450);
        theme.inline.code.background = Some(style("paper"));
        let (_, emitted) = super::compose(&sample(), &theme).unwrap();
        let source = emitted.source.as_str();
        for fragment in [
            "show heading: set par(leading: 10.800pt, justify: false)",
            "set par(leading: 10.800pt, justify: false); set align(center);",
            "spacing: 19.200pt, tight: true",
            "stack(dir: ttb, spacing: 25.200pt, ..parts)",
            r##"highlight(fill: rgb("#ffffff"), top-edge: 0.88em, bottom-edge: -0.12em, text("c"))"##,
        ] {
            assert!(source.contains(fragment), "missing {fragment} in {source}");
        }
    }

    #[test]
    fn only_images_in_a_stack_share_the_remaining_height() {
        let image = block(BlockBody::Image(Image {
            path: AssetRef::new("pics/a.svg").unwrap(),
            alt: PlainText::default(),
        }));
        let text = block(BlockBody::Paragraph(Paragraph {
            inlines: vec![Inline::Text(String::from("Caption"))],
        }));
        let theme = theme();
        for (blocks, divisor) in [
            (vec![image.clone()], None),
            (vec![text.clone(), text.clone()], None),
            (vec![image.clone(), text.clone()], Some("1")),
            (vec![image.clone(), text, image], Some("2")),
        ] {
            let deck = Deck {
                head: Head::default(),
                slides: vec![slide(1, None, blocks)],
            };
            let (_, emitted) = super::compose(&deck, &theme).unwrap();
            let source = emitted.source.as_str();
            assert_eq!(
                source.contains("let parts(picture-height)"),
                divisor.is_some()
            );
            let share = source
                .split_once("(required - base) / ")
                .and_then(|(_, rest)| rest.split_once(')'))
                .map(|(count, _)| count);
            assert_eq!(share, divisor);
        }
    }

    #[test]
    fn a_rejected_image_slide_keeps_its_label_and_needs_no_assets() {
        let theme = theme();
        let input = sample();
        let (layouts, errors) = crate::bind::bind_for_preview(&input, &theme, &[1].into());
        assert_eq!(errors, []);
        let emitted = layouts.typst_source().unwrap();
        let source = emitted.source.as_str();
        assert!(source.contains("link(label(\"sivi-slide-1\"), text(\"go\"))"));
        assert!(source.ends_with("#pagebreak()\n#metadata((slide: 1)) <sivi-slide-1>\n"));
        assert_eq!(emitted.assets, []);
        assert_eq!(emitted.expected.slides, 2);
        assert_eq!(emitted.expected.regions.len(), 2);
        assert!(
            emitted
                .expected
                .boxes
                .iter()
                .all(|b| b.slide == SlideIndex(0))
        );
    }

    #[test]
    fn the_source_sets_the_language_the_fonts_the_markers_and_the_page_breaks() {
        let theme = theme();
        let deck = sample();
        let (bound, emitted) = super::compose(&deck, &theme).unwrap();
        assert_eq!(bound, bind(&deck, &theme).unwrap());
        assert_eq!(bound.typst_source().unwrap(), emitted);
        let source = emitted.source.as_str();
        assert!(source.contains("lang: \"ja\""), "{source}");
        assert!(source.contains("<sivi-slide-0>"), "{source}");
        assert!(source.contains("<sivi-m-0-0>") && source.contains("<sivi-m-0-1>"));
        assert!(source.contains("#pagebreak()\n#metadata((slide: 1)) <sivi-slide-1>"));
        assert!(!source.contains("#pagebreak()\n#metadata((slide: 0))"));
        assert!(source.contains("font: (\"BIZ UDPGothic\",)"), "{source}");
        assert!(
            !source.contains("\"BIZ UDPGothic\", \"BIZ UDPGothic\""),
            "{source}"
        );
        assert_eq!(emitted.expected.slides, 2);
        assert_eq!(emitted.expected.regions.len(), 3);
        let measurements = source
            .lines()
            .filter(|line| line.contains("measure(width: ") && !line.contains(", drawn)"));
        assert_eq!(measurements.count(), emitted.expected.regions.len());
        assert!(!source.contains("parts.slice"));
        assert!(!source.contains("prefixes"));
        assert_eq!(emitted.expected.regions[1].slide, SlideIndex(0));
        assert_eq!(emitted.expected.regions[1].region, RegionIndex(1));
        for target in &emitted.expected.regions[1..] {
            let blocks = emitted.expected.boxes.iter().filter(|placed| {
                placed.slide == target.slide
                    && matches!(placed.holds, Held::Block(r, _) if r == target.region)
            });
            assert_eq!(blocks.count(), 2);
        }
        let held = Held::Region(RegionIndex(1));
        let (_, placed) = emitted.expected.find(SlideIndex(0), held).unwrap();
        assert_eq!(placed.bounds, region(HEIGHT_MILLIPOINTS));
        assert_eq!(emitted.assets.len(), 1);
        assert_eq!(
            emitted.assets[0].path,
            alloc::format!("{DECK_ASSET_PREFIX}pics/a.svg")
        );
        assert_eq!(
            emitted.assets[0].origin,
            AssetOrigin::Deck(AssetRef::new("pics/a.svg").unwrap())
        );
    }

    #[test]
    fn composition_returns_the_binding_errors_for_an_unknown_master() {
        let theme = theme();
        let mut deck = sample();
        deck.slides[0].master = Some(Identifier::new("missing").unwrap());
        let errors = super::compose(&deck, &theme).unwrap_err();
        assert_eq!(errors, bind(&deck, &theme).unwrap_err());
    }

    #[test]
    fn a_reused_file_is_independent_of_the_width_of_its_first_slot() {
        let deck = sample();
        let files = |theme: &Theme| {
            let (_, emitted) = super::compose(&deck, theme).unwrap();
            emitted.assets
        };
        let mut page = theme();
        let expected = files(&page);
        assert_eq!(expected.len(), 1);
        page.masters.last_mut().unwrap().slots[1].region.size.width =
            Length::from_millipoints(WIDTH_MILLIPOINTS / 2);
        assert_eq!(files(&page), expected);
    }

    #[test]
    fn a_backdrop_goes_down_first_and_a_framed_image_carries_its_shadow_and_scrim() {
        use crate::theme::{Fit, ImageStyle, Layer, Scrim, ScrimEdge, Shadow};
        let mut theme = theme();
        let mut hero = crate::theme::fixture::master("hero", &[]);
        hero.slots = vec![
            Slot {
                binds: Binding::Title,
                accepts: BlockKindSet::EMPTY,
                region: region(HEIGHT_MILLIPOINTS),
                ..slot("title")
            },
            Slot {
                accepts: BlockKindSet::EMPTY.with(crate::ir::BlockKind::Image),
                region: region(0),
                layer: Layer::Back,
                capacity: crate::theme::Capacity::default().with_max_blocks(Some(1)),
                image: ImageStyle {
                    fit: Fit::Cover,
                    radius: Length::from_millipoints(12_000),
                    shadow: Some(Shadow {
                        color: style("ink"),
                        opacity: Thousandths(300),
                        offset: Length::from_millipoints(6_000),
                    }),
                    scrim: Some(Scrim {
                        color: style("ink"),
                        opacity: Thousandths(600),
                        from: ScrimEdge::Bottom,
                    }),
                },
                ..slot("backdrop")
            },
        ];
        hero.decor = vec![Decor::Rect {
            region: region(2 * HEIGHT_MILLIPOINTS),
            color: style("ink"),
        }];
        theme.masters.push(hero);
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(
                1,
                None,
                vec![
                    block(BlockBody::Heading(Heading {
                        level: HeadingLevel::Title,
                        inlines: vec![Inline::Text(String::from("over"))],
                    })),
                    block(BlockBody::Image(Image {
                        path: AssetRef::new("pics/a.svg").unwrap(),
                        alt: PlainText::default(),
                    })),
                ],
            )],
        };
        let mut hero_deck = deck;
        if let Some(first) = hero_deck.slides.first_mut() {
            first.master = Some(crate::theme::fixture::id("hero"));
        }
        let (_, emitted) = super::compose(&hero_deck, &theme).unwrap();
        let source = emitted.source.as_str();
        let backdrop = source.find("fit: \"cover\"").unwrap();
        let rect = source
            .find("rect(width: 400.000pt, height: 100.000pt, fill:")
            .unwrap();
        let title = source.find("<sivi-m-0-0>").unwrap();
        assert!(backdrop < rect && rect < title, "{source}");
        assert!(
            !source
                .get(backdrop..rect)
                .unwrap()
                .contains("pdf.artifact("),
            "{source}"
        );
        let held = Held::Backdrop(RegionIndex(1));
        let (index, placed) = emitted.expected.find(SlideIndex(0), held).unwrap();
        assert_eq!((index, placed.bounds), (BoxIndex(0), region(0)));
        assert_eq!(emitted.expected.regions.len(), 1);
        assert!(!source.contains("<sivi-m-0-1>"), "{source}");
        assert_eq!(emitted.expected.boxes.len(), 4);
        assert_eq!(source.matches(", drawn) <sivi-b-").count(), 2, "{source}");
        // The box gives up the shadow's offset, and the three bands each take a third of the opacity.
        assert!(
            source.contains("block(width: 394.000pt, height: 94.000pt, clip: true, radius: 12.000pt, { image(\"deck/pics/a.svg\", alt: \"\", width: 100%, height: 100%, fit: \"cover\"); place(top + left, rect(width: 100%, height: 100%, fill: gradient.linear(dir: ttb, rgb(\"#01020300\"), rgb(\"#01020399\")), stroke: none)) })"),
            "{source}"
        );
        assert!(
            source.contains("place(top + left, dx: 2.000pt, dy: 2.000pt, rect(width: 394.000pt, height: 94.000pt, radius: 12.000pt, fill: rgb(\"#0102031a\"), stroke: none)); place(top + left, dx: 4.000pt, dy: 4.000pt,"),
            "{source}"
        );
        assert!(source.contains("dx: 6.000pt, dy: 6.000pt,"), "{source}");
    }

    #[test]
    fn the_source_keeps_author_text_in_literals_and_spells_every_block() {
        let theme = theme();
        let deck = sample();
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let source = emitted.source.as_str();
        assert!(source.contains("text(\"say \\\"hi\\\" #no\")"), "{source}");
        assert!(!source.contains("\n#no"), "{source}");
        assert!(
            source.contains("text(\"猫\") + text(\"犬\") + text(\" \") + "),
            "{source}"
        );
        assert!(
            source.contains("link(label(\"sivi-slide-1\"), text(\"go\"))"),
            "{source}"
        );
        assert!(
            source.contains("enum(start: 3, numbering: \"1.\""),
            "{source}"
        );
        assert!(source.contains("heading(level: 1, text("), "{source}");
        assert!(source.contains("set align(center);"), "{source}");
        assert!(
            source.contains("image(\"deck/pics/a.svg\", alt: \"\", width: 100%, height: picture-height, fit: \"contain\")"),
            "{source}"
        );
    }

    #[test]
    fn the_content_of_each_region_goes_down_under_a_label_where_no_height_cuts_it() {
        let (theme, deck) = (theme(), sample());
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let source = emitted.source.as_str();
        let uncut = "block(width: 400.000pt, height: 1000000000.000pt, {\n  let parts";
        assert_eq!(source.matches(uncut).count(), 3, "{source}");
        let labelled = "place(top + left, dy: shift, [#block(width: 400.000pt, body) <sivi-b-";
        assert_eq!(source.matches(labelled).count(), 3, "{source}");
    }

    #[test]
    fn the_blocks_and_the_list_item_take_the_width_of_their_container() {
        let (theme, deck) = (theme(), sample());
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let source = emitted.source.as_str();
        let blocks = source.matches("[#block(width: 100%, ").count();
        assert_eq!(blocks, 6, "{source}");
        let list = Held::Block(RegionIndex(1), 1);
        let owned = emitted
            .expected
            .boxes
            .iter()
            .filter(|placed| placed.slide == SlideIndex(0) && placed.holds == list);
        assert_eq!(owned.count(), 1);
        let item = Held::ListItem(RegionIndex(1), 1, Span::line(1, 1));
        assert!(emitted.expected.find(SlideIndex(0), item).is_some());
        let labels = source.matches("<sivi-b-").count();
        assert_eq!(emitted.expected.boxes.len(), labels, "{source}");
    }

    #[test]
    fn a_decor_goes_down_under_a_label_over_the_middle_of_its_box() {
        let (theme, deck) = (theme(), sample());
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let source = emitted.source.as_str();
        let uncut =
            "block(width: 400.000pt, height: 1000000000.000pt, {\n  let drawn = { set text(";
        assert_eq!(source.matches(uncut).count(), 2, "{source}");
        let middle = "calc.max(0pt, (100.000pt - measure(width: 400.000pt, drawn).height) * 0.5)";
        assert_eq!(source.matches(middle).count(), 2, "{source}");
        let labelled = "place(top + left, dy: shift, [#block(width: 400.000pt, drawn) <sivi-b-";
        assert_eq!(source.matches(labelled).count(), 2, "{source}");
        assert_eq!(emitted.expected.boxes.len(), 11);
    }

    #[test]
    fn only_repeated_fields_become_artifacts() {
        use crate::theme::Field;

        let (mut theme, mut deck) = (theme(), sample());
        let shared = crate::text::ShortText::new("Local sample").unwrap();
        deck.head.title = Some(shared.clone());
        deck.head.author = Some(shared);
        let page = theme.masters.last_mut().unwrap();
        for field in [Field::Title, Field::Author, Field::Date] {
            page.decor.push(Decor::Field {
                region: region(2 * HEIGHT_MILLIPOINTS),
                text: style("meta"),
                align: Align::Left,
                field,
            });
        }
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let (first, second) = emitted.source.as_str().split_once("#pagebreak()").unwrap();
        for (source, repeats) in [(first, 0), (second, 2)] {
            assert_eq!(source.matches("par(text(\"Local sample\"))").count(), 2);
            assert_eq!(source.matches("kind: \"page-number\"").count(), 1);
            assert_eq!(
                source.matches("kind: \"pagination-other\"").count(),
                repeats
            );
            assert_eq!(source.matches("drawn = pdf.artifact(").count(), repeats + 1);
        }
    }

    #[test]
    fn only_the_last_fields_clear_of_the_foreground_follow_the_content() {
        use crate::theme::{Field, Layer};

        let mut deck = sample();
        deck.head.author = Some(crate::text::ShortText::new("Lee").unwrap());
        let end = 2 * HEIGHT_MILLIPOINTS;
        let byline = |y| Decor::Field {
            region: region(y),
            text: style("meta"),
            align: Align::Left,
            field: Field::Author,
        };
        let line = Decor::Rect {
            region: region(end),
            color: style("ink"),
        };
        let picture = Decor::Image {
            region: region(end),
            path: String::from("tide.svg"),
        };
        let title = Held::Region(RegionIndex(0));
        let body = Held::Region(RegionIndex(1));
        let (first, second, third) = (Held::Decor(0), Held::Decor(1), Held::Decor(2));
        let cases = [
            (vec![byline(end)], vec![title, body, first], 0),
            (vec![byline(end - 1)], vec![first, title, body], 0),
            (
                vec![byline(end), picture],
                vec![first, second, title, body],
                2,
            ),
            (
                vec![byline(end), line, byline(end + 1)],
                vec![first, second, title, body, third],
                2,
            ),
        ];
        for (decor, order, graphics) in cases {
            let mut theme = theme();
            let page = theme.masters.last_mut().unwrap();
            page.decor = decor;
            page.slots.push(Slot {
                region: region(end + 2),
                layer: Layer::Back,
                accepts: BlockKindSet::EMPTY.with(crate::ir::BlockKind::Image),
                ..slot("backdrop")
            });
            let (_, emitted) = super::compose(&deck, &theme).unwrap();
            let label = |held| emitted.expected.find(SlideIndex(0), held).unwrap().0;
            assert_eq!(label(first), BoxIndex(0));
            let positions = order.into_iter().map(|held| {
                let name = crate::protocol::BoxLabel::new(label(held));
                let marker = alloc::format!("<{name}>");
                emitted.source.as_str().find(&marker).unwrap()
            });
            assert!(positions.is_sorted());
            assert_eq!(
                emitted.source.as_str().matches("kind: \"other\"").count(),
                graphics
            );
        }
    }

    #[test]
    fn a_page_number_takes_the_alignment_of_its_decor_and_not_of_its_text_style() {
        let (theme, deck) = (theme(), sample());
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let source = emitted.source.as_str();
        let held = ["1", "2"].map(|number| {
            let line = alloc::format!("set align(right); par(text(\"p. {number}\"))");
            source.matches(line.as_str()).count()
        });
        assert_eq!(held, [1, 1], "{source}");
    }

    #[test]
    fn a_mark_paints_a_translucent_band_and_an_underline_can_lie_behind_the_text() {
        let mut theme = theme();
        theme.inline.mark.marker = Some(Marker {
            color: style("ink"),
            opacity: Thousandths(500),
            top: TopEdge::XHeight,
            bottom: BottomEdge::Baseline,
            extent: Length::from_millipoints(1_000),
            radius: Length::from_millipoints(2_000),
        });
        theme.inline.link.underline = Some(Underline {
            color: Some(style("ink")),
            opacity: Thousandths(300),
            thickness: Some(Length::from_millipoints(3_000)),
            offset: Some(Length::from_millipoints(2_000)),
            extent: Length::from_millipoints(1_000),
            behind: true,
        });
        theme.inline.emphasis.underline = Some(Underline::default());
        theme.inline.strong.underline = Some(Underline {
            color: Some(style("ink")),
            ..Underline::default()
        });
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(
                1,
                None,
                vec![block(BlockBody::Paragraph(Paragraph {
                    inlines: vec![
                        Inline::Mark(vec![Inline::Text(String::from("m"))]),
                        Inline::Link {
                            dest: LinkDest::Url(String::from("https://example.com")),
                            inlines: vec![Inline::Text(String::from("l"))],
                        },
                        Inline::Emph(vec![Inline::Text(String::from("e"))]),
                        Inline::Strong(vec![Inline::Text(String::from("s"))]),
                    ],
                }))],
            )],
        };
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let source = emitted.source.as_str();
        assert!(
            source.contains(
                "highlight(fill: rgb(\"#01020380\"), top-edge: \"x-height\", bottom-edge: \"baseline\", extent: 1.000pt, radius: 2.000pt, text(\"m\"))"
            ),
            "{source}"
        );
        assert!(
            source.contains(
                "underline(stroke: 3.000pt + rgb(\"#0102034d\"), offset: 2.000pt, extent: 1.000pt, background: true, evade: false, text(\"l\"))"
            ),
            "{source}"
        );
        assert!(source.contains("underline(text(\"e\"))"), "{source}");
        assert!(
            source.contains("underline(stroke: rgb(\"#010203\"), text(\"s\"))"),
            "{source}"
        );
        assert_eq!(
            crate::ir::plain_text(&[Inline::Mark(vec![Inline::Text(String::from("m"))])]).as_str(),
            "m"
        );
    }

    #[test]
    fn an_inline_code_span_uses_the_paragraphs_line_breaks() {
        let theme = theme();
        let span = Inline::Code(String::from("one two"));
        let body = block(BlockBody::Paragraph(Paragraph {
            inlines: vec![span],
        }));
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(1, None, vec![body])],
        };
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let source = emitted.source.as_str();
        assert!(source.contains("text(\"one two\")"));
        assert!(!source.contains("show raw.line:"));
    }

    #[test]
    fn a_paragraph_drops_blanks_at_the_end_and_keeps_them_between_runs() {
        let theme = theme();
        let paragraph = |last| {
            block(BlockBody::Paragraph(Paragraph {
                inlines: vec![
                    Inline::Strong(vec![Inline::Code(String::from("first "))]),
                    Inline::Text(String::from("middle ")),
                    Inline::Emph(vec![last]),
                ],
            }))
        };
        let first = paragraph(Inline::Code(String::from("code ")));
        let second = paragraph(Inline::Text(String::from("word\u{a0} ")));
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(1, None, vec![first, second])],
        };
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let source = emitted.source.as_str();
        assert!(source.contains("text(\"first \")"));
        assert!(source.contains("text(\"middle \")"));
        assert!(source.contains("text(\"code\")"));
        assert!(source.contains("text(\"word\")"));
    }

    #[test]
    fn a_fence_has_one_frame_for_each_line_including_the_last() {
        let mut theme = theme();
        let body = &mut theme.masters.last_mut().unwrap().slots[1];
        body.accepts = body.accepts.with(crate::ir::BlockKind::Code);
        for (text, lines) in [
            ("", 1),
            ("first\n\nlast\n", 4),
            ("\r\n\r\n", 3),
            ("a\u{b}b\u{c}c\rd\u{85}e\u{2028}f\u{2029}", 7),
        ] {
            let code = block(BlockBody::Code(CodeBlock {
                language: Some(String::from("rust")),
                text: String::from(text),
            }));
            let deck = Deck {
                head: Head::default(),
                slides: vec![slide(1, None, vec![code])],
            };
            let (_, emitted) = super::compose(&deck, &theme).unwrap();
            let declared = emitted
                .expected
                .boxes
                .iter()
                .filter_map(|item| {
                    let Held::CodeLine(_, _, line) = item.holds else {
                        return None;
                    };
                    Some(line)
                })
                .collect::<Vec<_>>();
            assert_eq!(declared, (0..lines).collect::<Vec<_>>());
            let source = emitted.source.as_str();
            assert!(!source.contains("measure(line)"));
            assert!(!source.contains("widths:"));
        }
    }

    #[test]
    fn code_keeps_indent_and_blank_lines_but_drops_trailing_spaces_and_tabs() {
        let mut theme = theme();
        if let Some(page) = theme.masters.last_mut()
            && let Some(body) = page.slots.get_mut(1)
        {
            body.accepts = body.accepts.with(crate::ir::BlockKind::Code);
        }
        let code = CodeBlock {
            language: None,
            text: String::from("  a b  \t\n \t\n\tc\u{a0}\t\n  "),
        };
        let body = block(BlockBody::Code(code));
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(1, None, vec![body])],
        };
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let content = super::lit("  a b\n\n\tc\u{a0}\n");
        let source = emitted.source.as_str();
        assert!(source.contains(&content));
        assert!(source.contains(
            r#"if it.text == "" { box(width: 0pt, hide(sym.space.nobreak)) } else { box(it) }"#
        ));
        let (BoxIndex(first), _) = emitted
            .expected
            .find(SlideIndex(0), Held::CodeLine(RegionIndex(0), 0, 0))
            .unwrap();
        let label = alloc::format!(r#"label("sivi-b-" + str({first} + it.number - 1))"#);
        assert!(source.contains(&label), "{source}");
    }

    #[test]
    fn a_code_scheme_colors_the_block_and_writes_its_theme_file_once() {
        let mut theme = theme();
        theme.code.padding = Length::from_millipoints(12_000);
        theme.code.line_height = Thousandths(1350);
        if let Some(page) = theme.masters.last_mut()
            && let Some(body) = page.slots.get_mut(1)
        {
            body.accepts = body.accepts.with(crate::ir::BlockKind::Code);
        }
        let mut palette = [Color {
            red: 0x28,
            green: 0x2a,
            blue: 0x36,
        }; crate::syntax_theme::PALETTE_SIZE];
        palette[crate::syntax_theme::FOREGROUND] = Color {
            red: 0xf8,
            green: 0xf8,
            blue: 0xf2,
        };
        theme.code.theme = Some(Scheme {
            slug: String::from("dracula"),
            name: String::from("Dracula"),
            author: String::new(),
            variant: crate::syntax_theme::Variant::Dark,
            palette,
        });
        let code = || {
            block(BlockBody::Code(CodeBlock {
                language: Some(String::from("rust")),
                text: String::from("fn main() {}"),
            }))
        };
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(1, None, vec![code(), code()])],
        };
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let source = emitted.source.as_str();
        assert!(
            source.contains("fill: rgb(\"#f8f8f2\")); set par(leading: 6.300pt, "),
            "{source}"
        );
        assert!(
            source.contains("set raw(theme: \"code/dracula.tmTheme\");"),
            "{source}"
        );
        assert!(
            source.contains("block(width: 100%, fill: rgb(\"#282a36\"), inset: 12.000pt, "),
            "{source}"
        );
        assert_eq!(emitted.files.len(), 1);
        assert_eq!(emitted.files[0].path, "code/dracula.tmTheme");
        assert!(
            String::from_utf8(emitted.files[0].bytes.clone())
                .unwrap()
                .contains("<key>name</key><string>Dracula</string>")
        );
    }

    /// The labels and source of a single block.
    fn emit_block(body: BlockBody) -> Result<super::Emitted, Vec<Diagnostic>> {
        let mut theme = theme();
        for slot in theme.masters.iter_mut().flat_map(|page| &mut page.slots) {
            slot.accepts = slot.accepts.with(body.kind());
        }
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(1, None, vec![block(body)])],
        };
        super::compose(&deck, &theme).map(|(_, emitted)| emitted)
    }

    fn source_of(body: BlockBody) -> Result<String, Vec<Diagnostic>> {
        Ok(String::from(emit_block(body)?.source.as_str()))
    }

    #[test]
    fn an_indented_quotation_contributes_one_block_to_the_split() {
        let emitted = emit_block(BlockBody::Quote(Paragraph {
            inlines: vec![Inline::Text(String::from("Words"))],
        }))
        .unwrap();
        let boxes = &emitted.expected.boxes;
        assert!(
            emitted
                .source
                .as_str()
                .contains("quote(block: true, quotes: false, ")
        );
        assert!(
            boxes
                .iter()
                .any(|item| matches!(item.holds, Held::Quote(_, 0)))
        );
        let count = boxes
            .iter()
            .filter(|item| matches!(item.holds, Held::Block(_, 0)))
            .count();
        assert_eq!(count, 1, "{boxes:?}");
    }

    #[test]
    fn punctuation_at_the_end_of_a_line_stays_inside_the_line() {
        let source = source_of(BlockBody::Paragraph(Paragraph {
            inlines: vec![Inline::Text(String::from("p."))],
        }));
        assert_eq!(source.unwrap().matches("overhang: false").count(), 1);
    }

    #[test]
    fn each_list_body_and_the_paragraph_inside_a_quote_keep_their_own_width() {
        let words = || vec![Inline::Text(String::from("words"))];
        let list = |kind, nested| List {
            kind,
            items: vec![ListItem {
                span: Span::line(1, 1),
                inlines: words(),
                nested,
            }],
        };
        let inner = list(ListKind::Bullet, None);
        let outer = list(ListKind::Ordered { start: 1 }, Some(inner));
        let source = source_of(BlockBody::List(outer)).unwrap();
        for (marker, container) in [("list", "block"), ("enum", "box")] {
            let column = alloc::format!("{marker}.item([#{container}(width: 100%, ");
            assert_eq!(source.matches(&column).count(), 1);
        }
        let quote = source_of(BlockBody::Quote(Paragraph { inlines: words() })).unwrap();
        assert!(quote.contains("[#block(width: 100%, par(text(\"words\"))) <sivi-b-"));
    }

    #[test]
    fn the_bar_of_a_quotation_starts_where_its_region_starts() {
        let source = source_of(BlockBody::Quote(Paragraph {
            inlines: vec![Inline::Text(String::from("q"))],
        }));
        let wanted = "block(width: 100%, inset: (left: 24.000pt), outset: (left: -1.500pt), stroke: (left: 3.000pt + rgb(";
        assert_eq!(source.unwrap().matches(wanted).count(), 1);
    }

    fn two_column_table() -> String {
        let row = || TableRow {
            span: Span::line(1, 1),
            cells: vec![vec![Inline::Text(String::from("c"))], Vec::new()],
        };
        source_of(BlockBody::Table(Table {
            alignments: vec![Alignment::Left, Alignment::Right],
            header: row(),
            rows: vec![row()],
        }))
        .unwrap()
    }

    #[test]
    fn the_table_gutter_and_the_rules_can_change_without_moving_the_rows() {
        let mut theme = theme();
        theme.tables.padding = Length::from_millipoints(6000);
        theme.tables.gutter = Some(Length::from_millipoints(3125));
        let slot = &mut theme.masters.last_mut().unwrap().slots[1];
        slot.accepts = slot.accepts.with(crate::ir::BlockKind::Table);
        let row = || TableRow {
            span: Span::line(1, 1),
            cells: vec![vec![Inline::Text(String::from("A"))], Vec::new()],
        };
        let table = Table {
            alignments: vec![Alignment::Left, Alignment::Right],
            header: row(),
            rows: vec![row()],
        };
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(1, None, vec![block(BlockBody::Table(table))])],
        };
        for width in [1500, 0] {
            theme.tables.rule_width = Some(Length::from_millipoints(width));
            let (_, emitted) = super::compose(&deck, &theme).unwrap();
            let source = emitted.source.as_str();
            assert!(source.contains("column-gutter: 3.125pt, inset: (x: 0pt, y: 6.000pt)"));
            if width == 0 {
                assert!(!source.contains("table.hline("));
            } else {
                assert_eq!(source.matches("table.hline(stroke: 1.500pt").count(), 2);
            }
        }
    }

    #[test]
    fn a_table_draws_one_rule_under_each_row_and_no_other_line() {
        let source = two_column_table();
        assert!(source.contains("stroke: none, table.header("));
        let line = "table.hline(stroke: 0.500pt + rgb(\"#010203\"))";
        assert_eq!(source.matches(line).count(), 2);
    }

    #[test]
    fn the_spare_width_belongs_to_the_grid_outside_the_table() {
        let source = two_column_table();
        assert!(source.contains("grid(columns: (auto, 1fr), table(columns: (auto, auto,)"));
        assert!(source.contains("align: (left, right,), column-gutter: 0.000pt"));
    }

    #[test]
    fn each_table_cell_keeps_its_text_and_row_between_the_gutters() {
        let mut theme = theme();
        theme.tables.padding = Length::from_millipoints(6000);
        let body = &mut theme.masters.last_mut().unwrap().slots[1];
        body.accepts = body.accepts.with(crate::ir::BlockKind::Table);
        let rows = [["City", "Count"], ["Hilo", "5"], ["Oslo", "9"]];
        let make_row = |line, values: [&str; 2]| TableRow {
            span: Span::line(line, 14),
            cells: values.map(|s| vec![Inline::Text(String::from(s))]).into(),
        };
        let table = Table {
            alignments: vec![Alignment::Left, Alignment::Right],
            header: make_row(1, rows[0]),
            rows: vec![make_row(3, rows[1]), make_row(4, rows[2])],
        };
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(1, None, vec![block(BlockBody::Table(table))])],
        };
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let mut source = emitted.source.as_str();
        assert!(source.contains("column-gutter: 12.000pt, inset: (x: 0pt, y: 6.000pt)"));
        let mut cells = emitted
            .expected
            .boxes
            .iter()
            .enumerate()
            .filter(|(_, item)| matches!(item.holds, Held::Cell(..)));
        for (row, values) in rows.iter().enumerate() {
            for text in values {
                let (index, item) = cells.next().unwrap();
                assert_eq!(item.holds, Held::Cell(RegionIndex(0), 0, row));
                let mut content = alloc::format!(r#"text("{text}")"#);
                if row == 0 {
                    content = alloc::format!("text(weight: 700, {content})");
                }
                let cell = alloc::format!("[#block({content}) <sivi-b-{index}>]");
                source = source.split_once(&cell).unwrap().1;
            }
        }
        assert_eq!(cells.next(), None);
    }

    #[test]
    fn a_shape_bleeds_by_the_widest_reach_of_a_mark_and_by_at_least_half_a_table_rule() {
        let marks: [fn(&mut InlineStyles) -> &mut Mark; 5] = [
            |inline| &mut inline.emphasis,
            |inline| &mut inline.strong,
            |inline| &mut inline.code,
            |inline| &mut inline.link,
            |inline| &mut inline.mark,
        ];
        for mark in marks {
            let mut theme = theme();
            assert_eq!(bleed(&theme), Length::from_millipoints(250));
            mark(&mut theme.inline).underline = Some(Underline {
                extent: Length::from_millipoints(1_000),
                ..Underline::default()
            });
            assert_eq!(bleed(&theme), Length::from_millipoints(1_000));
            mark(&mut theme.inline).marker = Some(Marker {
                color: style("ink"),
                opacity: Thousandths(500),
                top: TopEdge::XHeight,
                bottom: BottomEdge::Baseline,
                extent: Length::from_millipoints(2_000),
                radius: Length::ZERO,
            });
            assert_eq!(bleed(&theme), Length::from_millipoints(2_000));
        }
    }

    #[test]
    fn a_sole_image_fills_its_region() {
        let theme = theme();
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(
                1,
                None,
                vec![block(BlockBody::Image(Image {
                    path: AssetRef::new("pics/a.svg").unwrap(),
                    alt: PlainText::default(),
                }))],
            )],
        };
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        assert!(
            emitted
                .source
                .as_str()
                .contains("block(width: 400.000pt, height: 100.000pt, clip: true, radius: 0.000pt, { image(\"deck/pics/a.svg\", alt: \"\", width: 100%, height: 100%, fit: \"contain\") })"),
            "{}",
            emitted.source
        );
    }

    #[test]
    fn a_section_style_changes_the_heading_alone() {
        let mut theme = theme();
        let section = &mut theme.masters.last_mut().unwrap().slots[1];
        section.binds = Binding::Section(1);
        section.heading_style = Some(style("meta"));
        let heading = |level| {
            block(BlockBody::Heading(Heading {
                level,
                inlines: vec![Inline::Text(String::from("Label"))],
            }))
        };
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(
                1,
                None,
                vec![
                    heading(HeadingLevel::Title),
                    heading(HeadingLevel::Section),
                    block(BlockBody::Paragraph(Paragraph {
                        inlines: vec![Inline::Text(String::from("Answer"))],
                    })),
                ],
            )],
        };
        let (_, emitted) = super::compose(&deck, &theme).unwrap();
        let sizes = emitted
            .source
            .as_str()
            .split("show heading: set text(")
            .skip(1)
            .map(|part| {
                part.split_once(", size: ")
                    .unwrap()
                    .1
                    .split_once(',')
                    .unwrap()
                    .0
            })
            .collect::<Vec<_>>();
        assert_eq!(sizes, ["24.000pt", "18.000pt"]);
        let paragraph = emitted
            .source
            .as_str()
            .split_once("text(\"Answer\")")
            .unwrap()
            .0;
        assert!(
            paragraph
                .rsplit_once(", size: ")
                .unwrap()
                .1
                .starts_with("24.000pt,")
        );
        theme.masters.last_mut().unwrap().slots[1].heading_style = Some(style("absent"));
        let bound = bind(&deck, &theme).unwrap();
        let errors = bound.typst_source().unwrap_err();
        assert_eq!(errors[0].code, crate::diagnostic::Code::Internal);
    }

    #[test]
    fn a_slot_without_its_text_style_is_an_internal_error() {
        let mut theme = theme();
        theme.text.clear();
        let deck = Deck {
            head: Head::default(),
            slides: vec![slide(
                1,
                None,
                vec![block(BlockBody::Paragraph(Paragraph {
                    inlines: Vec::new(),
                }))],
            )],
        };
        let bound = bind(&deck, &theme).unwrap();
        let errors = bound.typst_source().unwrap_err();
        assert_eq!(errors[0].code, crate::diagnostic::Code::Internal);
    }
}
