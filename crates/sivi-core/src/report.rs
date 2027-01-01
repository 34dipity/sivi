//! The verdicts over a measured deck: which region its content overflows and by how much, which slide spilled, and what change would make it fit.
//!
//! Every number in a diagnostic comes from the adapter's measurement; the report never guesses a layout.

use crate::bind::{self, BoundDeck, BoundRegion, BoundSlide};
use crate::binder::{self, BindState, Step};
use crate::diagnostic::{Code, Diagnostic, SlideRef};
use crate::emit::{bleed, inline_bleed};
use crate::fit_rules::{Fit, PageVerdict, fit, overrun, pages};
use crate::image::{self, MIN_PIXELS_PER_INCH};
use crate::ir::{self, Block, BlockBody, BlockKind, Slide};
use crate::length::{EPSILON, Length, Point, Rect, Size};
use crate::measure::{
    Expected, Held, ItemKind, Leaf, Measurement, PageNumber, Prefixes, PrintedRaster, RegionMeasure,
};
use crate::protocol::{BoxIndex, MeasureLabel, RegionIndex, SlideIndex};
use crate::span::Span;
use crate::split_rules::{SplitVerdict, split_point};
use crate::theme::{CodeSpacing, Decor, Master, Slot, Theme, VerticalAlign};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Where the catalog of diagnostics explains each code.
pub const DIAGNOSTICS_DOC: &str = "docs/diagnostics.md";
/// What a person does about a layout that no deck and no theme explains.
const DEFECT: &str = "this is a defect of sivi or of the pinned Typst; report it with the deck";
/// What the adapter measured and what it was asked to measure.
#[derive(Clone, Copy, Debug)]
pub struct Measured<'a> {
    pub expected: &'a Expected,
    pub measurement: &'a Measurement,
}

impl PrintedRaster {
    /// The warning for an image that prints below the resolution threshold.
    #[must_use]
    fn resolution_warning(self, shown: &str) -> Option<Diagnostic> {
        let Self { pixels, width } = self;
        let per_inch = image::pixels_per_inch(pixels.width, width)?;
        if !image::is_coarse(per_inch) {
            return None;
        }
        let unit = if per_inch == 1 { "pixel" } else { "pixels" };
        Some(
            Diagnostic::new(
                Code::LowResolution,
                format!(
                    "the image `{shown}` prints at {per_inch} {unit} per inch, below {MIN_PIXELS_PER_INCH}"
                ),
            )
            .note(format!(
                "the image is {} × {} pixels, shown {width:#} wide",
                pixels.width, pixels.height
            ))
            .help(String::from(
                "use an image with more pixels or reduce its printed size",
            )),
        )
    }
}

/// One measured region with everything the diagnostics name about it.
struct Site<'a> {
    slide: &'a Slide,
    master: &'a Master,
    slot: &'a Slot,
    region: &'a BoundRegion<'a, 'a>,
    bounds: Rect,
    measure: &'a RegionMeasure,
    /// The frame that the content got on the page.
    frame: Rect,
    boxes: Vec<BlockFrame<'a>>,
}

#[derive(Clone, Copy)]
enum BlockContent<'a> {
    Whole,
    Quote,
    ListItem(&'a Span),
    TableCell(usize),
    CodeLine(usize),
}

struct BlockFrame<'a> {
    part: usize,
    content: BlockContent<'a>,
    frame: Rect,
    items: Vec<&'a Leaf>,
}

struct Excess<'a> {
    by: Length,
    content: BlockContent<'a>,
}

fn ink_edge(items: &[&Leaf], room: Rect) -> (Length, &'static str) {
    let (above, below) = Leaf::ink_edges(items, room);
    if above >= below {
        (above, "top")
    } else {
        (below, "bottom")
    }
}

#[derive(Default)]
struct DecorExcess {
    size: Size,
    ink: Option<&'static str>,
}

impl DecorExcess {
    fn message(&self, shown: &str) -> String {
        let Size { width, height } = self.size;
        if let Some(edge) = self.ink {
            let ink =
                format!("the {shown} in the decor extends {height:#} past the {edge} of its box");
            if width > EPSILON {
                return format!("{ink} and exceeds its width by {width:#}");
            }
            return ink;
        }
        let excess = if height <= EPSILON {
            format!("{width:#} wider")
        } else if width <= EPSILON {
            format!("{height:#} taller")
        } else {
            format!("{height:#} taller and {width:#} wider")
        };
        format!("the {shown} in the decor is {excess} than its box")
    }
}

impl Site<'_> {
    fn reference(&self) -> SlideRef {
        SlideRef {
            number: self.slide.number,
            id: self.slide.id.clone(),
            master: Some(self.master.name.clone()),
        }
    }

    /// Align the frame within the spare height and start taller content at the top.
    const fn expected_top(&self) -> Length {
        let spare = self
            .bounds
            .size
            .height
            .saturating_sub(self.measure.required)
            .max(Length::ZERO);
        let shift = match self.slot.valign {
            VerticalAlign::Top => Length::ZERO,
            VerticalAlign::Middle => Length::from_millipoints(spare.millipoints().midpoint(0)),
            VerticalAlign::Bottom => spare,
        };
        self.bounds.origin.y.saturating_add(shift)
    }

    /// Check placement as well as size, even when the frame stays inside its region.
    fn astray(&self) -> bool {
        let required = self.measure.required;
        let height = self.frame.size.height;
        let apart = height.max(required).saturating_sub(height.min(required));
        let expected = self.expected_top();
        let actual = self.frame.origin.y;
        let offset = expected.max(actual).saturating_sub(expected.min(actual));
        let mut room = self.bounds;
        room.size.height = room.size.height.max(required);
        let past = overrun(self.frame, room);
        let sides = past.width.max(overrun(room, self.frame).width);
        fit(
            apart.max(offset).max(past.height).max(sides),
            Length::ZERO,
            EPSILON,
        ) != Fit::Fits
    }

    /// A placement includes the gaps above each block and the shift of the whole stack.
    fn block_bottoms(&self) -> Option<Prefixes> {
        let mut edges = Vec::with_capacity(self.region.blocks().len());
        for item in &self.boxes {
            if !matches!(item.content, BlockContent::Whole) {
                continue;
            }
            if item.part != edges.len() {
                return None;
            }
            edges.push(item.frame.bottom()?.checked_sub(self.frame.origin.y)?);
        }
        if edges.len() != self.region.blocks().len() {
            return None;
        }
        Prefixes::new(edges).ok()
    }

    fn fitted(&self, edges: Vec<Length>, unit: &str) -> Option<String> {
        let total = edges.len();
        let bottoms = Prefixes::new(edges).ok()?;
        let count = match split_point(bottoms.bottoms(), self.bounds.size.height, EPSILON) {
            SplitVerdict::AllFit => return None,
            SplitVerdict::SplitAfter(last) => last.checked_add(1)?,
            SplitVerdict::NothingFits => 0,
        };
        let plural = if total == 1 { "" } else { "s" };
        let verb = if count == 1 { "fits" } else { "fit" };
        Some(format!("{count} of {total} {unit}{plural} {verb}"))
    }

    fn fit_note(&self, part: usize, theme: &Theme) -> Option<String> {
        match &self.block(part)?.body {
            BlockBody::List(list) => self.list_fit(part, list),
            BlockBody::Code(_) => self.code_fit(part, theme.code.spacing()),
            BlockBody::Table(table) => self.table_fit(part, table.rows.len(), theme.tables.padding),
            BlockBody::Heading(_)
            | BlockBody::Paragraph(_)
            | BlockBody::Quote(_)
            | BlockBody::Image(_) => None,
        }
    }

    fn table_fit(&self, part: usize, rows: usize, padding: Length) -> Option<String> {
        let mut ends = Vec::with_capacity(rows);
        for item in self.boxes.iter().filter(|item| item.part == part) {
            let BlockContent::TableCell(row) = item.content else {
                continue;
            };
            if row == 0 {
                continue;
            }
            let edge = item
                .frame
                .bottom()?
                .checked_sub(self.frame.origin.y)?
                .checked_add(padding)?;
            if row.checked_sub(1)? == ends.len() {
                ends.push(edge);
            } else if row == ends.len() {
                let bottom = ends.last_mut()?;
                *bottom = (*bottom).max(edge);
            } else {
                return None;
            }
        }
        if ends.len() != rows {
            return None;
        }
        let note = self.fitted(ends, "table row")?;
        Some(format!("{note} below the header"))
    }

    fn code_fit(&self, part: usize, spacing: CodeSpacing) -> Option<String> {
        let mut ends = Vec::new();
        for item in self.boxes.iter().filter(|item| item.part == part) {
            let BlockContent::CodeLine(line) = item.content else {
                continue;
            };
            if line != ends.len() {
                return None;
            }
            let edge = item.frame.bottom()?.checked_sub(self.frame.origin.y)?;
            ends.push(edge.checked_add(spacing.inset)?);
        }
        self.fitted(ends, "code line")
    }

    fn list_fit(&self, part: usize, list: &ir::List) -> Option<String> {
        let mut parents = list.items.iter().peekable();
        let mut ends = Vec::with_capacity(list.items.len());
        for item in self.boxes.iter().filter(|item| item.part == part) {
            let BlockContent::ListItem(span) = item.content else {
                continue;
            };
            let edge = item.frame.bottom()?.checked_sub(self.frame.origin.y)?;
            if parents.next_if(|parent| parent.span == *span).is_some() {
                ends.push(edge);
            } else {
                let parent = ends.last_mut()?;
                *parent = (*parent).max(edge);
            }
        }
        if parents.len() != 0 {
            return None;
        }
        self.fitted(ends, "list item")
    }

    /// How far each block passes the two sides of its box together.
    ///
    /// A row rule belongs to the enclosing table, outside its individual cells.
    fn excesses(&self, theme: &Theme) -> BTreeMap<usize, Excess<'_>> {
        let room = theme.code.spacing().room(self.bounds.size.width);
        let table = bleed(theme);
        let marks = inline_bleed(theme);
        let mut widest = BTreeMap::new();
        for item in &self.boxes {
            let part = item.part;
            let outer_table = matches!(item.content, BlockContent::Whole)
                && self
                    .block(part)
                    .is_some_and(|b| matches!(b.body, BlockBody::Table(_)));
            let reach = if outer_table { table } else { marks };
            let drawn = Leaf::excess(&item.items, item.frame, reach);
            let (by, content) = match item.content {
                BlockContent::TableCell(_) => {
                    let outside = overrun(item.frame, self.bounds).width;
                    if outside > drawn {
                        (outside, BlockContent::Whole)
                    } else {
                        (drawn, item.content)
                    }
                }
                BlockContent::CodeLine(_) => (
                    drawn.max(item.frame.size.width.saturating_sub(room)),
                    item.content,
                ),
                BlockContent::Whole | BlockContent::Quote | BlockContent::ListItem(_) => {
                    (drawn, item.content)
                }
            };
            if fit(by, Length::ZERO, EPSILON) != Fit::Fits {
                let known = widest.entry(part).or_insert(Excess { by, content });
                if by > known.by {
                    *known = Excess { by, content };
                }
            }
        }
        widest
    }

    fn block(&self, part: usize) -> Option<&Block> {
        self.region.blocks().get(part).copied()
    }

    fn first_span(&self) -> Span {
        self.block(0).map_or(self.slide.span, |block| block.span)
    }

    fn last_span(&self) -> Option<Span> {
        (self.region.blocks().len() > 1)
            .then(|| self.block(self.region.blocks().len().saturating_sub(1)))
            .flatten()
            .map(|block| block.span)
    }

    /// Replay the blocks as a slide and keep their measurement only if they stay together.
    fn alternative<'a>(&self, master: &'a Master) -> Option<&'a Slot> {
        let slots = bind::grammar(master);
        let mut state = BindState::default();
        for &block in self.region.blocks() {
            if matches!(block.body, BlockBody::Image(_)) {
                return None;
            }
            let Step::Bound { slot, state: next } =
                binder::step(&slots, state, bind::input(block).ok()?)
            else {
                return None;
            };
            if state.last.is_some_and(|last| last != slot) {
                return None;
            }
            state = next;
        }
        let slot = master.slots.get(state.last?)?;
        (binder::unfilled(&slots, state).is_none()
            && slot.binds == self.slot.binds
            && slot.layer == self.slot.layer
            && slot.text == self.slot.text
            && slot.heading_style == self.slot.heading_style
            && slot.align == self.slot.align
            && slot.region.size.width == self.bounds.size.width)
            .then_some(slot)
    }
}

struct Reporter<'a> {
    theme: &'a Theme,
    bound: &'a bind::SlideLayouts<'a, 'a>,
    measured: Measured<'a>,
    items: BTreeMap<Option<BoxIndex>, Vec<&'a Leaf>>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Reporter<'a> {
    fn new(bound: &'a BoundDeck<'a, 'a>, measured: Measured<'a>) -> Self {
        Self::from_layouts(bound.layouts(), measured)
    }

    fn from_layouts(bound: &'a bind::SlideLayouts<'a, 'a>, measured: Measured<'a>) -> Self {
        Self {
            theme: bound.theme(),
            bound,
            items: measured.measurement.by_owner(),
            measured,
            diagnostics: Vec::new(),
        }
    }

    fn selected(&self, index: SlideIndex) -> Option<&'a BoundSlide<'a, 'a>> {
        self.bound.selected(index)
    }

    fn slide_of(&self, index: SlideIndex) -> Option<&'a Slide> {
        self.selected(index).map(BoundSlide::source)
    }

    fn reference(&self, index: SlideIndex) -> Option<SlideRef> {
        let bound = self.selected(index)?;
        let slide = bound.source();
        Some(SlideRef {
            number: slide.number,
            id: slide.id.clone(),
            master: Some(bound.master().name.clone()),
        })
    }

    fn binding(
        &self,
        slide: SlideIndex,
        region: RegionIndex,
    ) -> Option<(&'a Master, &'a BoundRegion<'a, 'a>)> {
        let bound = self.selected(slide)?;
        let region = bound.regions.get(usize::try_from(region.0).ok()?)?;
        Some((bound.master(), region))
    }

    fn site(&self, measure: &'a RegionMeasure) -> Option<Site<'a>> {
        let slide = self.slide_of(measure.slide)?;
        let (master, region) = self.binding(measure.slide, measure.region)?;
        let slot = region.slot();
        let Measured {
            expected,
            measurement,
        } = self.measured;
        let (index, placed) = expected.find(measure.slide, Held::Region(measure.region))?;
        let drawn = expected.boxes.iter().zip(&measurement.boxes).enumerate();
        let boxes = drawn.filter_map(|(position, (held, drawn))| {
            let (around, part, content) = match held.holds {
                Held::Block(indexed, part) => (indexed, part, BlockContent::Whole),
                Held::Quote(indexed, part) => (indexed, part, BlockContent::Quote),
                Held::ListItem(indexed, part, ref span) => {
                    (indexed, part, BlockContent::ListItem(span))
                }
                Held::CodeLine(indexed, part, line) => {
                    (indexed, part, BlockContent::CodeLine(line))
                }
                Held::Cell(indexed, part, row) => (indexed, part, BlockContent::TableCell(row)),
                Held::Region(_) | Held::Backdrop(_) | Held::Decor(_) => return None,
            };
            let own = held.slide == measure.slide && around == measure.region;
            let items = self.items.get(&Some(BoxIndex(position)));
            own.then(|| BlockFrame {
                part,
                content,
                frame: drawn.frame,
                items: items.cloned().unwrap_or_default(),
            })
        });
        Some(Site {
            slide,
            master,
            slot,
            region,
            bounds: placed.bounds,
            measure,
            frame: measurement.boxes.get(index.0)?.frame,
            boxes: boxes.collect(),
        })
    }

    fn page_spills(&self) -> Option<Vec<(Span, SlideRef, u32)>> {
        let slides = self.measured.expected.slides;
        let measured = self.measured.measurement;
        let markers: BTreeMap<_, _> = measured.slide_pages.iter().copied().collect();
        if markers.len() != measured.slide_pages.len() || u32::try_from(markers.len()) != Ok(slides)
        {
            return None;
        }
        let mut last = measured.pages.0;
        let mut spills = Vec::new();
        for number in (0..slides).rev() {
            let index = SlideIndex(number);
            let first = markers.get(&index)?.0;
            let extra = last.checked_sub(first)?;
            if extra > 0 {
                spills.push((self.slide_of(index)?.span, self.reference(index)?, extra));
            }
            last = first.checked_sub(1)?;
        }
        spills.reverse();
        (last == 0).then_some(spills)
    }

    fn page_count(&mut self) {
        let expected = self.measured.expected;
        let measurement = self.measured.measurement;
        match pages(expected.slides, measurement.pages.0) {
            PageVerdict::Matches => {
                let markers: BTreeMap<_, _> = measurement.slide_pages.iter().copied().collect();
                for (held, drawn) in expected.boxes.iter().zip(&measurement.boxes) {
                    if let Some(page) = markers.get(&held.slide)
                        && *page != drawn.page
                    {
                        let message = format!(
                            "a box appears on page {} but its slide starts on page {}",
                            drawn.page.0, page.0
                        );
                        let found = Diagnostic::new(Code::OracleDisagreement, message);
                        self.show(Some(held.slide), found.help(String::from(DEFECT)));
                        break;
                    }
                }
            }
            PageVerdict::Extra(_) => {
                let Some(spills) = self.page_spills() else {
                    let found = Diagnostic::new(
                        Code::MarkerMissing,
                        String::from("the slide markers do not account for every page"),
                    );
                    self.diagnostics.push(found.help(String::from(DEFECT)));
                    return;
                };
                for (span, slide, extra) in spills {
                    let unit = if extra == 1 { "page" } else { "pages" };
                    let deck_unit = if expected.slides == 1 {
                        "slide"
                    } else {
                        "slides"
                    };
                    let diagnostic = Diagnostic::new(
                        Code::MultiplePages,
                        format!(
                            "the document has {} pages for {} {deck_unit}",
                            measurement.pages.0, expected.slides
                        ),
                    )
                    .at(span, format!("this slide spilled onto {extra} more {unit}"))
                    .on_slide(slide)
                    .help(String::from("shorten the slide to fit on one page"));
                    self.diagnostics.push(diagnostic);
                }
            }
            PageVerdict::Missing(missing) => self.diagnostics.push(Diagnostic::new(
                Code::Internal,
                format!("the document lacks {missing} of the pages its slides need"),
            )),
        }
    }

    /// Suggest a master for the blocks in the measured slot.
    fn roomier(&self, site: &Site<'_>, required: Length) -> Vec<String> {
        let destination = if site.region.blocks().len() == site.slide.blocks.len() {
            String::new()
        } else {
            format!(
                " on a separate slide for the blocks in `{}`",
                site.slot.name
            )
        };
        let mut found = Vec::new();
        for master in &self.theme.masters {
            if master.name != site.master.name
                && let Some(slot) = site.alternative(master)
                && slot.region.size.height >= required
                && (site.region.blocks().len() == 1
                    || self.theme.slot_size_and_spacing(site.slot)
                        == self.theme.slot_size_and_spacing(slot))
            {
                found.push(format!(
                    "try master `{}` with slot `{}` ({:#} high){destination}",
                    master.name, slot.name, slot.region.size.height
                ));
            }
        }
        found
    }

    fn vertical_overflow(
        &mut self,
        site: &Site<'_>,
        bottoms: &Prefixes,
        by: Length,
        roomier: Vec<String>,
    ) {
        let required = site.measure.required;
        let bounds = site.bounds;
        let mut diagnostic = Diagnostic::new(
            Code::VerticalOverflow,
            format!(
                "content bound to slot `{}` is {by:#} taller than its region",
                site.slot.name
            ),
        )
        .at(
            site.first_span(),
            format!("content bound to `{}` starts here", site.slot.name),
        );
        if let Some(last) = site.last_span() {
            diagnostic = diagnostic.also_at(last, String::from("and ends here"));
        }
        diagnostic = diagnostic.note(format!(
            "region {:#} × {:#} at ({:#}, {:#}); content needs {required:#}",
            bounds.size.width, bounds.size.height, bounds.origin.x, bounds.origin.y
        ));
        let blocks = site.region.blocks().len();
        let split = split_point(bottoms.bottoms(), bounds.size.height, EPSILON);
        let part = match split {
            SplitVerdict::AllFit => None,
            SplitVerdict::SplitAfter(last) => last.checked_add(1),
            SplitVerdict::NothingFits => Some(0),
        };
        if let Some(note) = part.and_then(|index| site.fit_note(index, self.theme)) {
            diagnostic = diagnostic.note(note);
        }
        match split {
            SplitVerdict::AllFit => {}
            SplitVerdict::SplitAfter(last) => {
                let moved = blocks.saturating_sub(last.saturating_add(1));
                diagnostic = diagnostic.help(format!(
                    "move the last {moved} of the {blocks} blocks to another slide"
                ));
            }
            SplitVerdict::NothingFits => {
                diagnostic = diagnostic.help(String::from(
                    "shorten the first block, which alone overflows the region",
                ));
            }
        }
        if roomier.is_empty() {
            diagnostic = diagnostic.help(String::from("shorten the content or split the slide"));
        }
        for line in roomier {
            diagnostic = diagnostic.help(line);
        }
        self.diagnostics.push(
            diagnostic
                .note(format!(
                    "sivi never shrinks or splits content; see {DIAGNOSTICS_DOC}#e0401"
                ))
                .on_slide(site.reference()),
        );
    }

    fn code_width(&mut self, site: &Site<'_>, part: usize, by: Length) {
        let Some(block) = site.block(part) else {
            return;
        };
        let mut diagnostic = Diagnostic::new(
            Code::HorizontalOverflow,
            format!(
                "a code line in slot `{}` is {by:#} wider than the space between the insets",
                site.slot.name
            ),
        )
        .at(block.span, String::from("this code block holds the line"));
        let lines = site
            .boxes
            .iter()
            .filter(|item| item.part == part)
            .filter_map(|item| match item.content {
                BlockContent::CodeLine(line) => Some((line, item.frame.size.width)),
                BlockContent::Whole
                | BlockContent::Quote
                | BlockContent::TableCell(_)
                | BlockContent::ListItem(_) => None,
            });
        if let Some((line, width)) = lines.max_by_key(|(_, width)| *width) {
            let room = self.theme.code.spacing().room(site.bounds.size.width);
            diagnostic = diagnostic.note(format!(
                "line {} of the block needs {width:#} and has {room:#} available",
                line.saturating_add(1)
            ));
        }
        self.diagnostics.push(
            diagnostic
                .help(String::from(
                    "break the line, or use a master with a wider slot",
                ))
                .note(format!(
                    "sivi never wraps or shrinks code; see {DIAGNOSTICS_DOC}#e0402"
                ))
                .on_slide(site.reference()),
        );
    }

    /// Visit regions in the order of the requests and reject ambiguous measurements.
    fn regions(&mut self) {
        let mut records = BTreeMap::new();
        for measure in &self.measured.measurement.regions {
            records
                .entry((measure.slide, measure.region))
                .and_modify(|(_, unique)| *unique = false)
                .or_insert((measure, true));
        }
        for expected in &self.measured.expected.regions {
            let (slide, region) = (expected.slide, expected.region);
            let problem = match records.remove(&(slide, region)) {
                Some((measure, true)) => {
                    self.region(measure);
                    continue;
                }
                Some((_, false)) => "occurs more than once",
                None => "is missing",
            };
            let label = MeasureLabel::new(slide, region);
            let slot = self
                .binding(slide, region)
                .map_or_else(String::new, |(_, bound)| {
                    format!(" for slot `{}`", bound.slot().name)
                });
            let message = format!("measurement `{label}`{slot} {problem}");
            let diagnostic = Diagnostic::new(Code::MarkerMissing, message);
            self.show(Some(slide), diagnostic.help(String::from(DEFECT)));
        }
        for (slide, region) in records.into_keys() {
            let label = MeasureLabel::new(slide, region);
            let message = format!("the adapter returned an unexpected measurement `{label}`");
            let diagnostic = Diagnostic::new(Code::Internal, message);
            self.show(Some(slide), diagnostic.help(String::from(DEFECT)));
        }
    }

    fn region(&mut self, measure: &'a RegionMeasure) {
        let Some(site) = self.site(measure) else {
            self.diagnostics.push(Diagnostic::new(
                Code::Internal,
                format!(
                    "the adapter measured region {} of slide {}, which the binding lacks",
                    measure.region.0, measure.slide.0
                ),
            ));
            return;
        };
        let Some(bottoms) = site.block_bottoms() else {
            self.disagreement(&site);
            return;
        };
        if site.astray() {
            self.disagreement(&site);
            return;
        }
        let excesses = site.excesses(self.theme);
        match fit(measure.required, site.bounds.size.height, EPSILON) {
            Fit::Overflows { by } => {
                let roomier = if excesses.is_empty() {
                    self.roomier(&site, measure.required)
                } else {
                    Vec::new()
                };
                self.vertical_overflow(&site, &bottoms, by, roomier);
            }
            Fit::Fits => {
                self.ink_edges(&site);
                self.page_edges(&site, &excesses);
            }
        }
        for (part, Excess { by, content }) in excesses {
            match site.block(part).map(|block| block.body.kind()) {
                Some(BlockKind::Code) => self.code_width(&site, part, by),
                _ => self.item_width(&site, part, by, content),
            }
        }
    }

    /// A slot can contain a baseline even when a letter crosses its top or bottom.
    fn ink_edges(&mut self, site: &Site<'_>) {
        let mut largest = BTreeMap::new();
        for BlockFrame { part, items, .. } in &site.boxes {
            let excess = ink_edge(items, site.bounds);
            if excess.0 > EPSILON {
                let seen = largest.entry(*part).or_insert(excess);
                if excess.0 > seen.0 {
                    *seen = excess;
                }
            }
        }
        for (part, (by, edge)) in largest {
            let span = site
                .block(part)
                .map_or_else(|| site.first_span(), |block| block.span);
            let message = format!(
                "a letter extends {by:#} past the {edge} of slot `{}`",
                site.slot.name
            );
            self.diagnostics.push(
                Diagnostic::new(Code::VerticalOverflow, message)
                    .at(span, String::from("the letters need more space"))
                    .help(String::from(
                        "choose a theme with more space above and below the text",
                    ))
                    .on_slide(site.reference()),
            );
        }
    }

    /// The page must contain the full stroke even where a mark can leave its slot.
    fn page_edges(&mut self, site: &Site<'_>, excesses: &BTreeMap<usize, Excess<'_>>) {
        let page = Rect::new(Point::default(), self.theme.page.size);
        let mut marks = BTreeMap::new();
        for BlockFrame { part, items, .. } in &site.boxes {
            if excesses.contains_key(part) {
                continue;
            }
            for mark in items.iter().filter(|item| item.kind == ItemKind::Shape) {
                let past = overrun(mark.bounds, page);
                let by = past.width.max(past.height);
                if by <= EPSILON {
                    continue;
                }
                let code = if past.width > past.height {
                    Code::HorizontalOverflow
                } else {
                    Code::VerticalOverflow
                };
                let largest = marks.entry(*part).or_insert((by, code));
                if by > largest.0 {
                    *largest = (by, code);
                }
            }
        }
        for (part, (by, code)) in marks {
            let span = site
                .block(part)
                .map_or_else(|| site.first_span(), |block| block.span);
            let message = format!(
                "a mark in slot `{}` extends {by:#} past the edge of the page",
                site.slot.name
            );
            self.diagnostics.push(
                Diagnostic::new(code, message)
                    .at(span, String::from("the page cuts off part of this mark"))
                    .help(String::from(
                        "remove the mark or use a theme with more space around the text",
                    ))
                    .on_slide(site.reference()),
            );
        }
    }

    /// The slide whose marker landed on `page`.
    fn landed_on(&self, page: PageNumber) -> Option<SlideIndex> {
        let mut landed = self.measured.measurement.slide_pages.iter();
        let (index, _) = landed.find(|(_, found)| *found == page)?;
        Some(*index)
    }

    /// Reports `found` at the whole slide that shows it.
    fn show(&mut self, index: Option<SlideIndex>, mut found: Diagnostic) {
        if let Some(slide) = index.and_then(|index| self.slide_of(index)) {
            found = found.at(slide.span, String::from("this slide shows it"));
        }
        found.slide = index.and_then(|index| self.reference(index));
        self.diagnostics.push(found);
    }

    fn image_warning(&self, leaf: &Leaf) -> Option<Diagnostic> {
        let raster = leaf.raster?;
        let held = self.measured.expected.boxes.get(leaf.owner?.0)?;
        let source = |region, part: usize| {
            let (_, bound) = self.binding(held.slide, region)?;
            let block = bound.blocks().get(part)?;
            let BlockBody::Image(image) = &block.body else {
                return None;
            };
            raster
                .resolution_warning(image.path.as_str())
                .map(|warning| warning.at(block.span, String::from("this image names the file")))
        };
        let warning = match held.holds {
            Held::Block(region, part) => source(region, part)?,
            Held::Backdrop(region) => source(region, 0)?,
            Held::Decor(order) => {
                let Decor::Image { path, .. } = self.decor_of(held.slide, order)? else {
                    return None;
                };
                raster
                    .resolution_warning(path)?
                    .note(String::from("the theme names the image"))
            }
            Held::Region(_)
            | Held::Quote(..)
            | Held::Cell(..)
            | Held::CodeLine(..)
            | Held::ListItem(..) => {
                return None;
            }
        };
        Some(warning.on_slide(self.reference(held.slide)?))
    }

    /// The decor at `order` of the master that `slide` takes.
    fn decor_of(&self, slide: SlideIndex, order: usize) -> Option<&'a Decor> {
        self.selected(slide)?.master().decor.get(order)
    }

    /// How far the frame and its contents pass the bounds of the box at `index`.
    fn excess(&self, index: usize, frame: Rect, bounds: Rect) -> DecorExcess {
        let mut size = overrun(frame, bounds);
        let mut ink = None;
        if let Some(items) = self.items.get(&Some(BoxIndex(index))) {
            size.width = size.width.max(Leaf::excess(items, bounds, Length::ZERO));
            let (by, edge) = ink_edge(items, bounds);
            if by > size.height.max(EPSILON) {
                size.height = by;
                ink = Some(edge);
            }
        }
        DecorExcess { size, ink }
    }

    /// Judges each box that no measure covers: the decor, and the pictures behind the content.
    ///
    /// A text of the decor is reported once for the deck by its largest excess.
    /// The emitter cuts a shape or a picture to its box, so one that passes the box is a defect.
    fn unmeasured(&mut self) {
        let mut largest: BTreeMap<_, (DecorExcess, SlideIndex)> = BTreeMap::new();
        let mut displaced = None;
        let expected = self.measured.expected.boxes.iter();
        let boxes = expected.zip(&self.measured.measurement.boxes).enumerate();
        for (index, (held, placed)) in boxes {
            let decor = match held.holds {
                Held::Region(_)
                | Held::Block(..)
                | Held::Cell(..)
                | Held::Quote(..)
                | Held::CodeLine(..)
                | Held::ListItem(..) => continue,
                Held::Backdrop(_) => None,
                Held::Decor(order) => self.decor_of(held.slide, order),
            };
            let excess = self.excess(index, placed.frame, held.bounds);
            let past = excess.size;
            let key = match decor {
                Some(Decor::Field { field, .. }) => Some(field.key()),
                Some(Decor::PageNumber { .. }) => None,
                Some(Decor::Rect { .. } | Decor::Image { .. }) | None => {
                    let by = past.width.max(past.height);
                    if by > EPSILON {
                        displaced.get_or_insert((held, by));
                    }
                    continue;
                }
            };
            let by = past.width.max(past.height);
            if by > EPSILON {
                let (known, slide) = largest.entry(key).or_default();
                if by > known.size.width.max(known.size.height) {
                    *known = excess;
                    *slide = held.slide;
                }
            }
        }
        for (key, (excess, slide)) in largest {
            let message = excess.message(key.unwrap_or("page number"));
            let mut found = Diagnostic::new(Code::DecorOverflow, message);
            if let Some(key) = key
                && (excess.ink.is_none() || excess.size.width > EPSILON)
            {
                found = found.help(format!("shorten or remove `{key}` in the front matter"));
            }
            let room = String::from("use a theme with more room for it");
            self.show(Some(slide), found.help(room));
        }
        if let Some((held, by)) = displaced {
            let Point { x, y } = held.bounds.origin;
            let message =
                format!("a shape or a picture passes its box at ({x:#}, {y:#}) by {by:#}");
            let found = Diagnostic::new(Code::OracleDisagreement, message);
            self.show(Some(held.slide), found.help(String::from(DEFECT)));
        }
    }

    /// One line can contain several text runs with the same baseline.
    fn baselines(&mut self) {
        let Measured {
            expected,
            measurement,
        } = self.measured;
        let mut reported = BTreeSet::new();
        for text in measurement
            .leaves
            .iter()
            .filter(|item| item.kind == ItemKind::Text)
        {
            let Some(index) = text.owner else { continue };
            let (Some(held), Some(placed)) =
                (expected.boxes.get(index.0), measurement.boxes.get(index.0))
            else {
                continue;
            };
            if matches!(held.holds, Held::Region(_)) {
                continue;
            }
            let by = overrun(text.extent, placed.frame).height;
            let y = text.extent.origin.y;
            if by > EPSILON && reported.insert((index, y)) {
                let message = format!("a text baseline at y = {y:#} lies {by:#} outside its frame");
                let found = Diagnostic::new(Code::OracleDisagreement, message);
                self.show(Some(held.slide), found.help(String::from(DEFECT)));
            }
        }
    }

    /// Reports the first item that belongs to no block and to no decor, because the emitter labels each of them.
    fn unowned(&mut self) {
        let Measured {
            expected,
            measurement,
        } = self.measured;
        let stray = measurement.leaves.iter().find(|item| {
            let held = item.owner.and_then(|index| expected.boxes.get(index.0));
            held.is_none_or(|held| matches!(held.holds, Held::Region(_)))
        });
        let Some(item) = stray else {
            return;
        };
        let Point { x, y } = item.bounds.origin;
        let message = format!("an item at ({x:#}, {y:#}) belongs to no block and to no decor");
        let found = Diagnostic::new(Code::MarkerMissing, message).help(String::from(DEFECT));
        self.show(self.landed_on(item.page), found);
    }

    fn disagreement(&mut self, site: &Site<'_>) {
        self.diagnostics.push(
            Diagnostic::new(
                Code::OracleDisagreement,
                format!(
                    "the frame of slot `{}` disagrees with its measured layout",
                    site.slot.name
                ),
            )
            .at(site.first_span(), String::from("the content measured here"))
            .note(format!(
                "the frame is {:#} wide at x = {:#} and the region is {:#} wide at x = {:#}",
                site.frame.size.width,
                site.frame.origin.x,
                site.bounds.size.width,
                site.bounds.origin.x
            ))
            .note(format!(
                "content needs {:#} in height, the frame is {:#} tall at y = {:#} and the region is {:#} tall at y = {:#}",
                site.measure.required,
                site.frame.size.height,
                site.frame.origin.y,
                site.bounds.size.height,
                site.bounds.origin.y
            ))
            .note(format!("expected y = {:#} for the slot's vertical alignment", site.expected_top()))
            .help(String::from(DEFECT))
            .on_slide(site.reference()),
        );
    }

    fn item_width(&mut self, site: &Site<'_>, part: usize, by: Length, content: BlockContent<'_>) {
        let span = site.block(part).map_or_else(
            || site.first_span(),
            |block| match (&block.body, content) {
                (BlockBody::List(_), BlockContent::ListItem(span)) => *span,
                (BlockBody::Table(table), BlockContent::TableCell(index)) => {
                    core::iter::once(&table.header)
                        .chain(&table.rows)
                        .nth(index)
                        .map_or(block.span, |line| line.span)
                }
                _ => block.span,
            },
        );
        let (subject, help) = match content {
            BlockContent::ListItem(_) => (
                "a list item",
                "shorten the item or use a master with a wider slot",
            ),
            BlockContent::TableCell(_) => (
                "a table cell",
                "shorten the entry or use a master with a wider slot",
            ),
            BlockContent::Whole | BlockContent::Quote | BlockContent::CodeLine(_) => (
                "content",
                "shorten the text, resize the image, or use a master with a wider slot",
            ),
        };
        self.diagnostics.push(
            Diagnostic::new(
                Code::HorizontalOverflow,
                format!(
                    "{subject} in slot `{}` exceeds its available width by {by:#}",
                    site.slot.name
                ),
            )
            .at(span, String::from("the content is too wide here"))
            .help(String::from(help))
            .on_slide(site.reference()),
        );
    }

    fn missing_glyphs(&mut self) {
        let measurement = self.measured.measurement;
        let mut seen: Vec<char> = Vec::new();
        for glyph in &measurement.missing_glyphs {
            if seen.contains(&glyph.character) {
                continue;
            }
            seen.push(glyph.character);
            let index = self.landed_on(glyph.page);
            let shown = index.and_then(|index| self.slide_of(index));
            let span = shown.map_or(Span::line(1, 1), |slide| {
                let mut blocks = slide.blocks.iter();
                blocks
                    .find(|block| ir::block_text(block).as_str().contains(glyph.character))
                    .map_or(slide.span, |block| block.span)
            });
            let fonts: Vec<String> = self
                .theme
                .text
                .iter()
                .map(|(_, style)| format!("`{}`", style.font))
                .chain(
                    self.theme
                        .typography
                        .fallback
                        .iter()
                        .map(|family| format!("`{family}`")),
                )
                .collect::<Vec<_>>();
            let mut fonts_listed: Vec<String> = Vec::new();
            for font in fonts {
                if !fonts_listed.contains(&font) {
                    fonts_listed.push(font);
                }
            }
            let mut diagnostic = Diagnostic::new(
                Code::MissingGlyph,
                format!(
                    "no font of the theme has a glyph for `{}` (U+{:04X})",
                    glyph.character,
                    u32::from(glyph.character)
                ),
            )
            .at(span, String::from("this text shows the character"))
            .note(format!("the fonts tried: {}", fonts_listed.join(", ")))
            .help(String::from(
                "replace the character, or add a font that has it under `[[fonts]]`",
            ));
            diagnostic.slide = index.and_then(|index| self.reference(index));
            self.diagnostics.push(diagnostic);
        }
    }
}

impl BoundDeck<'_, '_> {
    /// Check the measured pages against the bound slides and their slots.
    #[must_use]
    pub fn diagnose(&self, measured: Measured<'_>) -> Vec<Diagnostic> {
        Reporter::new(self, measured).diagnose()
    }
}

impl bind::SlideLayouts<'_, '_> {
    /// Check measurements at their original positions, including any gaps in the bindings.
    #[must_use]
    pub fn diagnose(&self, measured: Measured<'_>) -> Vec<Diagnostic> {
        Reporter::from_layouts(self, measured).diagnose()
    }
}

impl Reporter<'_> {
    fn diagnose(mut self) -> Vec<Diagnostic> {
        self.page_count();
        self.regions();
        self.unmeasured();
        self.unowned();
        self.baselines();
        for image in &self.measured.measurement.leaves {
            if let Some(warning) = self.image_warning(image) {
                self.diagnostics.push(warning);
            }
        }
        self.missing_glyphs();
        self.diagnostics
    }
}

#[cfg(test)]
mod tests {
    use super::{DIAGNOSTICS_DOC, Measured};
    use crate::bind::{BoundDeck, bind};
    use crate::diagnostic::{Code, Diagnostic};
    use crate::emit::compose;
    use crate::ir::{
        Block, BlockBody, BlockKind, CodeBlock, Deck, Head, Heading, HeadingLevel, Inline,
        Paragraph, Slide,
    };
    use crate::length::{Length, Point, Rect, Size};
    use crate::measure::{
        Expected, ExpectedBox, Held, ItemKind, Leaf, Measurement, MissingGlyph, PageCount,
        PageNumber, PlacedBox, RegionMeasure,
    };
    use crate::protocol::{BoxIndex, RegionIndex, SlideIndex};
    use crate::span::Span;
    use crate::text::{Identifier, ShortText};
    use crate::theme::fixture::{master, slot, tiny};
    use crate::theme::{
        Align, Binding, BlockKindSet, Capacity, Decor, Field, Slot, StyleName, Theme, VerticalAlign,
    };
    use alloc::format;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    const PAGE_WIDTH: i64 = 960_000;
    const PAGE_HEIGHT: i64 = 540_000;
    const REGION_HEIGHT: i64 = 100_000;
    const REGION_WIDTH: i64 = 400_000;
    const SHORT_HEIGHT: i64 = 50_000;

    const fn mp(millipoints: i64) -> Length {
        Length::from_millipoints(millipoints)
    }

    fn theme() -> Theme {
        let mut theme = tiny();
        theme.page.size = Size {
            width: mp(PAGE_WIDTH),
            height: mp(PAGE_HEIGHT),
        };
        let region = Rect::new(
            Point { x: mp(0), y: mp(0) },
            Size {
                width: mp(REGION_WIDTH),
                height: mp(REGION_HEIGHT),
            },
        );
        let mut page = master("page", &[]);
        page.slots = vec![Slot {
            accepts: BlockKindSet::EMPTY
                .with(BlockKind::Paragraph)
                .with(BlockKind::Code),
            region,
            valign: VerticalAlign::Middle,
            ..slot("body")
        }];
        theme.masters.push(page);
        let mut wide = master("wide", &[]);
        wide.slots = vec![Slot {
            accepts: BlockKindSet::EMPTY
                .with(BlockKind::Paragraph)
                .with(BlockKind::Code),
            region: Rect::new(
                region.origin,
                Size {
                    width: mp(REGION_WIDTH),
                    height: mp(PAGE_HEIGHT),
                },
            ),
            ..slot("body")
        }];
        theme.masters.push(wide);
        let flow = |name: &str, accepts: BlockKindSet, height: i64| {
            let mut found = master(name, &[]);
            found.slots = vec![Slot {
                accepts,
                region: Rect::new(
                    region.origin,
                    Size {
                        width: mp(REGION_WIDTH),
                        height: mp(height),
                    },
                ),
                ..slot("body")
            }];
            found
        };
        let text = BlockKindSet::EMPTY
            .with(BlockKind::Paragraph)
            .with(BlockKind::Code);
        theme.masters.push(flow(
            "tall-images",
            BlockKindSet::EMPTY.with(BlockKind::Image),
            PAGE_HEIGHT,
        ));
        theme.masters.push(flow("short", text, SHORT_HEIGHT));
        let section = |name: &str, number: u32, height: i64| {
            let mut found = flow(name, text, height);
            if let Some(only) = found.slots.first_mut() {
                only.binds = Binding::Section(number);
            }
            found
        };
        theme.masters.push(section("sectioned", 1, PAGE_HEIGHT));
        theme.masters.push(section("pair", 1, REGION_HEIGHT));
        theme.masters.push(section("twin", 2, PAGE_HEIGHT));
        theme
    }

    fn slide_of(number: usize, master: &str, blocks: Vec<Block>) -> Slide {
        Slide {
            master: Some(Identifier::new(master).unwrap()),
            ..Slide::with_blocks(number, blocks)
        }
    }

    fn deck_of(slides: Vec<Slide>) -> Deck {
        Deck {
            head: Head::default(),
            slides,
        }
    }

    fn deck(blocks: Vec<Block>) -> Deck {
        deck_of(vec![slide_of(1, "page", blocks)])
    }

    fn section_heading(line: usize) -> Block {
        Block {
            body: BlockBody::Heading(Heading {
                level: HeadingLevel::Section,
                inlines: vec![Inline::Text(String::from("h"))],
            }),
            span: Span::line(line, 1),
        }
    }

    fn paragraph(line: usize, text: &str) -> Block {
        Block {
            body: BlockBody::Paragraph(Paragraph {
                inlines: vec![Inline::Text(String::from(text))],
            }),
            span: Span::line(line, 1),
        }
    }

    fn code(line: usize, text: &str) -> Block {
        Block {
            body: BlockBody::Code(CodeBlock {
                language: None,
                text: String::from(text),
            }),
            span: Span::line(line, 1),
        }
    }

    fn region(required: i64) -> RegionMeasure {
        RegionMeasure {
            slide: SlideIndex(0),
            region: RegionIndex(0),
            required: mp(required),
        }
    }

    fn leaf(origin: (i64, i64), size: (i64, i64)) -> Leaf {
        let bounds = Rect::new(
            Point {
                x: mp(origin.0),
                y: mp(origin.1),
            },
            Size {
                width: mp(size.0),
                height: mp(size.1),
            },
        );
        Leaf {
            page: PageNumber(1),
            owner: Some(BoxIndex(0)),
            kind: ItemKind::Text,
            raster: None,
            sample: None,
            bounds,
            extent: bounds,
            text: None,
            fill: None,
            stroke: None,
        }
    }

    fn measurement(regions: Vec<RegionMeasure>, leaves: Vec<Leaf>) -> Measurement {
        Measurement {
            regions,
            pages: PageCount(1),
            slide_pages: vec![(SlideIndex(0), PageNumber(1))],
            leaves,
            ..Measurement::default()
        }
    }

    fn repeated(slides: u32, leaves: Vec<Leaf>) -> Measurement {
        let records = (0..slides).map(|index| RegionMeasure {
            slide: SlideIndex(index),
            ..region(40_000)
        });
        let pages =
            (0..slides).map(|index| (SlideIndex(index), PageNumber(index.saturating_add(1))));
        Measurement {
            pages: PageCount(slides),
            slide_pages: pages.collect(),
            ..measurement(records.collect(), leaves)
        }
    }

    /// Place each region as its slot requires unless the test provides frames.
    fn layout(theme: &Theme, deck: &Deck, measurement: &Measurement) -> (Expected, Measurement) {
        let bound = bind(deck, theme).unwrap();
        bound_layout(&bound, measurement)
    }

    fn bound_layout(
        bound: &BoundDeck<'_, '_>,
        measurement: &Measurement,
    ) -> (Expected, Measurement) {
        let expected = bound.typst_source().unwrap().expected;
        let frame = |placed: &ExpectedBox| {
            let mut frame = placed.bounds;
            for found in &measurement.regions {
                if found.slide == placed.slide && placed.holds == Held::Region(found.region) {
                    let slide = &bound.slides()[usize::try_from(found.slide.0).unwrap()];
                    let region = &slide.regions[usize::try_from(found.region.0).unwrap()];
                    let slot = region.slot();
                    let spare = frame
                        .size
                        .height
                        .saturating_sub(found.required)
                        .max(Length::ZERO);
                    let shift = match slot.valign {
                        VerticalAlign::Top => Length::ZERO,
                        VerticalAlign::Middle => mp(spare.0.midpoint(0)),
                        VerticalAlign::Bottom => spare,
                    };
                    frame.origin.y = frame.origin.y.saturating_add(shift);
                    frame.size.height = found.required;
                }
            }
            let page = PageNumber(placed.slide.0.saturating_add(1));
            PlacedBox { page, frame }
        };
        let mut placed = measurement.clone();
        if placed.boxes.is_empty() {
            placed.boxes = expected.boxes.iter().map(frame).collect();
        }
        (expected, placed)
    }

    fn report_on(theme: &Theme, deck: &Deck, measurement: &Measurement) -> Vec<Diagnostic> {
        let bound = bind(deck, theme).unwrap();
        let (expected, actual) = bound_layout(&bound, measurement);
        let measured = Measured {
            expected: &expected,
            measurement: &actual,
        };
        bound.diagnose(measured)
    }

    fn report(deck: &Deck, measurement: &Measurement) -> Vec<Diagnostic> {
        report_on(&theme(), deck, measurement)
    }

    /// The report on three titled slides that draw `decor`, whose frames are as tall as `heights` say.
    fn report_on_decor(decor: &Decor, heights: [i64; 3], leaves: Vec<Leaf>) -> Vec<Diagnostic> {
        let mut theme = theme();
        for master in &mut theme.masters {
            master.decor = vec![decor.clone()];
        }
        let slide = |number| slide_of(number, "page", vec![paragraph(1, "a")]);
        let mut deck = deck_of((1..=3).map(slide).collect());
        deck.head.title = ShortText::new("a").ok();
        let (expected, mut measured) = layout(&theme, &deck, &repeated(3, leaves));
        for (index, tall) in (0_u32..).zip(heights) {
            let (owner, _) = expected.find(SlideIndex(index), Held::Decor(0)).unwrap();
            measured.boxes[owner.0].frame.size.height = mp(tall);
        }
        report_on(&theme, &deck, &measured)
    }

    #[test]
    fn split_heights_exclude_the_vertical_shift_but_keep_the_gap() {
        let deck = deck(vec![paragraph(1, "a"), paragraph(3, "b")]);
        let theme = theme();
        let requested = measurement(vec![region(40_000)], Vec::new());
        let bound = bind(&deck, &theme).unwrap();
        let (expected, mut actual) = bound_layout(&bound, &requested);
        for (part, top, height) in [(0, 30_000, 9_000), (1, 43_000, 27_000)] {
            let (i, _) = expected
                .find(SlideIndex(0), Held::Block(RegionIndex(0), part))
                .unwrap();
            actual.boxes[i.0].frame.origin.y = mp(top);
            actual.boxes[i.0].frame.size.height = mp(height);
        }
        let reporter = super::Reporter::new(
            &bound,
            Measured {
                expected: &expected,
                measurement: &actual,
            },
        );
        let site = reporter.site(&actual.regions[0]).unwrap();
        assert_eq!(site.frame.origin.y, mp(30_000));
        assert_eq!(
            site.block_bottoms().unwrap().as_slice(),
            [mp(9000), mp(40_000)]
        );
    }

    #[test]
    fn only_visible_ink_that_crosses_the_same_side_of_both_boxes_counts() {
        let room = leaf((0, 0), (100, 100)).bounds;
        let run = |sample_y, sample_height, y, width, height| Leaf {
            sample: Some(leaf((0, sample_y), (0, sample_height)).bounds),
            ..leaf((0, y), (width, height))
        };
        for (text, above, below) in [
            (run(-10, 90, -5, 10, 100), 0, 0),
            (run(20, 90, 5, 10, 100), 0, 0),
            (run(-10, 120, -10, 10, 130), 0, 20),
            (run(-10, 120, -20, 10, 130), 20, 0),
            (run(-10, 120, -20, 10, 140), 20, 20),
            (run(-10, 120, -20, 0, 140), 0, 0),
            (run(-10, 120, 120, 10, 0), 0, 0),
        ] {
            assert_eq!(Leaf::ink_edges(&[&text], room), (mp(above), mp(below)));
        }
        let max = i64::MAX;
        let most = leaf((0, max), (1, 1)).bounds;
        let tail = run(max, 1, max, 1, 2);
        assert_eq!(Leaf::ink_edges(&[&tail], most), (mp(0), mp(1)));
        let head = run(0, 1, i64::MIN, 1, 1);
        assert_eq!(
            Leaf::ink_edges(&[&head, &tail], room),
            (mp(max), mp(i64::MAX - 98))
        );
    }

    #[test]
    fn a_leaf_that_fits_has_no_diagnostic() {
        let deck = deck(vec![paragraph(1, "a"), paragraph(3, "b")]);
        let fits = measurement(
            vec![region(50_000)],
            vec![leaf((0, 25_000), (100_000, 20_000))],
        );
        assert_eq!(report(&deck, &fits), Vec::new());
    }

    #[test]
    fn a_block_names_the_first_largest_crossing_of_a_line() {
        let theme = theme();
        let deck = deck(vec![code(2, "upper\nlower")]);
        let initial = measurement(vec![region(REGION_HEIGHT)], Vec::new());
        let (labels, mut measured) = layout(&theme, &deck, &initial);
        let run = |line, y, height| {
            let label = Held::CodeLine(RegionIndex(0), 0, line);
            let (owner, _) = labels.find(SlideIndex(0), label).unwrap();
            Leaf {
                owner: Some(owner),
                bounds: leaf((0, y), (1, height)).bounds,
                sample: Some(leaf((0, 0), (1, REGION_HEIGHT)).bounds),
                ..leaf((0, 1), (1, 0))
            }
        };
        measured.leaves = vec![run(0, -10, 20), run(1, 99_990, 20)];
        assert_eq!(report_on(&theme, &deck, &measured), Vec::new());
        for (height, edge, by) in [
            (21, "top", "0.012pt"),
            (22, "top", "0.012pt"),
            (23, "bottom", "0.013pt"),
        ] {
            measured.leaves = vec![run(0, -12, 20), run(1, 99_990, height)];
            let found = report_on(&theme, &deck, &measured);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].code, Code::VerticalOverflow);
            assert_eq!(found[0].primary.as_ref().unwrap().span.start.line, 2);
            assert_eq!(
                found[0].message,
                format!("a letter extends {by} past the {edge} of slot `body`")
            );
        }
    }

    #[test]
    fn a_nested_item_counts_with_its_parent_but_reports_its_own_width() {
        for (edge, count) in [
            (100_010, "1 of 2 list items fits"),
            (100_011, "0 of 2 list items fit"),
        ] {
            let [_, list] = table_and_nested_list();
            let found = measured_items(list, &[60_000, edge, 160_000], &[100, 300, 300]);
            assert_eq!(found.len(), 2);
            assert_eq!(found[0].code, Code::VerticalOverflow);
            assert_eq!(found[0].notes[1], count);
            assert_eq!(found[1].code, Code::HorizontalOverflow);
            assert!(found[1].message.ends_with("0.3pt"));
            assert_eq!(found[1].primary.as_ref().unwrap().span, Span::line(2, 6));
        }
    }

    #[test]
    fn an_accent_on_a_field_needs_room_and_only_excess_width_calls_for_shorter_text() {
        let region = leaf((0, 0), (100_000, 20_000)).bounds;
        let decor = Decor::Field {
            region,
            text: StyleName::new("body").unwrap(),
            align: Align::Center,
            field: Field::Title,
        };
        let report = |width, excess: i64| {
            let run = Leaf {
                bounds: leaf((0, -excess), (1, 1000)).bounds,
                sample: Some(region),
                ..leaf((0, 500), (width, 0))
            };
            report_on_decor(&decor, [20_000; 3], vec![run])
        };
        assert_eq!(report(100_010, 10), Vec::new());
        assert_eq!(
            report(100_011, 10)[0].message,
            "the title in the decor is 0.011pt wider than its box"
        );
        for (width, suffix, count) in [
            (100_010, "", 1),
            (100_011, " and exceeds its width by 0.011pt", 2),
        ] {
            let found = report(width, 12);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].code, Code::DecorOverflow);
            assert_eq!(
                found[0].message,
                format!("the title in the decor extends 0.012pt past the top of its box{suffix}")
            );
            assert_eq!(found[0].helps.len(), count);
            assert_eq!(
                found[0].helps.last().unwrap(),
                "use a theme with more room for it"
            );
        }
    }

    #[test]
    fn a_region_can_fill_its_slot_without_warning() {
        let deck = deck(vec![paragraph(1, "a"), paragraph(3, "b")]);
        for height in [95_000, 96_000, 100_000] {
            let near_edge = measurement(vec![region(height)], Vec::new());
            assert_eq!(report(&deck, &near_edge), Vec::new());
        }
    }

    fn three_blocks_with_bottoms(bottoms: [i64; 3], middle: Held) -> Vec<Diagnostic> {
        let deck = deck(vec![
            paragraph(1, "a"),
            paragraph(3, "b"),
            paragraph(5, "c"),
        ]);
        let theme = theme();
        let tall = measurement(vec![region(182_800)], Vec::new());
        let bound = bind(&deck, &theme).unwrap();
        let (mut expected, mut placed) = bound_layout(&bound, &tall);
        for (part, bottom) in bottoms.into_iter().enumerate() {
            let (index, _) = expected
                .find(SlideIndex(0), Held::Block(RegionIndex(0), part))
                .unwrap();
            placed.boxes[index.0].frame.size.height = mp(bottom);
        }
        let (index, _) = expected
            .find(SlideIndex(0), Held::Block(RegionIndex(0), 1))
            .unwrap();
        expected.boxes[index.0].holds = middle;
        let measured = Measured {
            expected: &expected,
            measurement: &placed,
        };
        bound.diagnose(measured)
    }

    #[test]
    fn split_advice_uses_each_placed_block_once_in_order() {
        let at = |n| Held::Block(RegionIndex(0), n);
        for (second, count) in [(100_010, 1), (100_011, 2)] {
            let found = three_blocks_with_bottoms([100_010, second, 182_800], at(1));
            assert_eq!(found.len(), 1, "{found:?}");
            let note = format!("move the last {count} of the 3 blocks to another slide");
            let moved = found[0].helps.iter().find(|h| h.starts_with("move "));
            assert_eq!(moved, Some(&note));
        }
        for (second, label) in [
            (50_000, at(1)),
            (80_000, at(0)),
            (80_000, Held::Quote(RegionIndex(0), 1)),
        ] {
            let found = three_blocks_with_bottoms([60_000, second, 182_800], label);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].code, Code::OracleDisagreement);
        }
    }

    #[test]
    fn a_taller_content_names_the_excess_and_the_split() {
        let found =
            three_blocks_with_bottoms([60_000, 120_000, 182_800], Held::Block(RegionIndex(0), 1));
        assert_eq!(found.len(), 1, "{found:?}");
        let overflow = &found[0];
        assert_eq!(overflow.code, Code::VerticalOverflow);
        assert_eq!(
            overflow.message,
            "content bound to slot `body` is 82.8pt taller than its region"
        );
        assert_eq!(overflow.primary.as_ref().unwrap().span, Span::line(1, 1));
        assert_eq!(overflow.secondary[0].span, Span::line(5, 1));
        assert!(
            overflow.notes[0].contains("content needs 182.8pt"),
            "{:?}",
            overflow.notes
        );
        assert!(overflow.notes.iter().all(|note| !note.contains("lines")));
        assert!(
            overflow
                .helps
                .iter()
                .all(|help| !help.starts_with("remove "))
        );
        assert!(
            overflow.helps.contains(&String::from(
                "move the last 2 of the 3 blocks to another slide"
            )),
            "{:?}",
            overflow.helps
        );
        assert!(
            overflow
                .helps
                .iter()
                .any(|help| help == "try master `wide` with slot `body` (540pt high)"),
            "{:?}",
            overflow.helps
        );
        assert!(overflow.notes[1].contains(DIAGNOSTICS_DOC));
        assert_eq!(
            overflow
                .slide
                .as_ref()
                .unwrap()
                .master
                .as_ref()
                .unwrap()
                .as_str(),
            "page"
        );
    }

    fn code_frames(theme: &Theme, deck: &Deck, widths: &[i64]) -> Measurement {
        let initial = measurement(vec![region(50_000)], Vec::new());
        let (expected, mut measured) = layout(theme, deck, &initial);
        for (item, placed) in expected.boxes.iter().zip(&mut measured.boxes) {
            if let Held::CodeLine(_, _, line) = item.holds {
                placed.frame.size.width = mp(widths[line]);
            }
        }
        measured
    }

    fn table_and_nested_list() -> [BlockBody; 2] {
        use crate::ir::{Alignment, List, ListItem, ListKind, Table, TableRow};
        let words = || vec![Inline::Text(String::from("text"))];
        let row = |line| TableRow {
            span: Span::line(line, 8),
            cells: vec![words(), words()],
        };
        let item = |line, nested| ListItem {
            span: Span::line(line, 6),
            inlines: words(),
            nested,
        };
        let list = |items| List {
            kind: ListKind::Bullet,
            items,
        };
        let child = list(vec![item(2, None)]);
        [
            BlockBody::Table(Table {
                alignments: vec![Alignment::Left, Alignment::Right],
                header: row(1),
                rows: vec![row(3), row(4)],
            }),
            BlockBody::List(list(vec![item(1, Some(child)), item(3, None)])),
        ]
    }

    fn measured_items(body: BlockBody, bottoms: &[i64], excess: &[i64]) -> Vec<Diagnostic> {
        let mut theme = theme();
        theme.tables.padding = mp(4_000);
        for slot in theme.masters.iter_mut().flat_map(|page| &mut page.slots) {
            slot.accepts = slot.accepts.with(body.kind());
        }
        let block = Block {
            span: Span::new(Span::line(1, 1).start, Span::line(4, 8).end),
            body,
        };
        let deck = deck(vec![block]);
        let initial = measurement(vec![region(160_000)], Vec::new());
        let (labels, mut measured) = layout(&theme, &deck, &initial);
        assert_eq!(bottoms.len(), excess.len());
        let mut frames = bottoms.iter().zip(excess);
        for (index, item) in labels.boxes.iter().enumerate() {
            let frame = &mut measured.boxes[index].frame;
            match item.holds {
                Held::Block(..) => frame.size.height = mp(160_000),
                Held::ListItem(..) | Held::Cell(..) => {
                    let (&bottom, &by) = frames.next().unwrap();
                    frame.size.height = mp(bottom);
                    measured.leaves.push(Leaf {
                        owner: Some(BoxIndex(index)),
                        ..leaf((0, 0), (REGION_WIDTH.checked_add(by).unwrap(), 0))
                    });
                }
                Held::Region(_)
                | Held::Quote(..)
                | Held::CodeLine(..)
                | Held::Backdrop(_)
                | Held::Decor(_) => {}
            }
        }
        assert_eq!(frames.next(), None);
        report_on(&theme, &deck, &measured)
    }

    #[test]
    fn each_table_row_includes_its_deepest_cell_and_padding() {
        for (edge, count) in [
            (96_010, "1 of 2 table rows fits"),
            (96_011, "0 of 2 table rows fit"),
        ] {
            let [table, _] = table_and_nested_list();
            let found = measured_items(
                table,
                &[20_000, 20_000, 70_000, edge, 150_000, 156_000],
                &[100, 100, 200, 300, 300, 100],
            );
            assert_eq!(found.len(), 2);
            assert_eq!(found[0].code, Code::VerticalOverflow);
            assert_eq!(found[0].notes[1], format!("{count} below the header"));
            assert_eq!(found[1].code, Code::HorizontalOverflow);
            assert!(found[1].message.ends_with("0.3pt"));
            assert_eq!(found[1].primary.as_ref().unwrap().span, Span::line(3, 8));
        }
    }

    #[test]
    fn code_line_bottoms_include_the_inset_before_applying_the_tolerance() {
        let mut theme = theme();
        theme.code.padding = mp(12_000);
        let deck = deck(vec![code(1, "first\nnext")]);
        let initial = measurement(vec![region(100_011)], Vec::new());
        let (labels, mut measured) = layout(&theme, &deck, &initial);
        for (item, placed) in labels.boxes.iter().zip(&mut measured.boxes) {
            if let Held::Block(..) = item.holds {
                placed.frame.size.height = mp(100_011);
            } else if let Held::CodeLine(_, _, line) = item.holds {
                placed.frame.size.height = mp([88_010, 88_011][line]);
            }
        }
        let found = report_on(&theme, &deck, &measured);
        assert_eq!(found[0].code, Code::VerticalOverflow);
        assert_eq!(found[0].notes[1], "1 of 2 code lines fits");
    }

    #[test]
    fn equal_code_widths_name_the_last_widest_line_after_a_blank_line() {
        let deck = deck_of(vec![slide_of(1, "wide", vec![code(1, "first\n\nthird\n")])]);
        let frames = code_frames(&theme(), &deck, &[510_000, 0, 510_000, 0]);
        let found = report(&deck, &frames);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, Code::HorizontalOverflow);
        assert_eq!(
            found[0].notes[0],
            "line 3 of the block needs 510pt and has 400pt available"
        );
    }

    #[test]
    fn the_code_must_fit_between_the_two_insets() {
        let mut theme = theme();
        theme.code.padding = mp(12_000);
        let deck = deck(vec![code(1, "text")]);
        let check = |width| {
            let measured = code_frames(&theme, &deck, &[width]);
            report_on(&theme, &deck, &measured)
        };
        assert_eq!(check(376_010), []);
        let overflow = check(376_011);
        assert_eq!(overflow.len(), 1);
        assert_eq!(overflow[0].code, Code::HorizontalOverflow);
        assert!(
            overflow[0]
                .message
                .contains("0.011pt wider than the space between the insets")
        );
    }

    #[test]
    fn a_code_error_names_the_widest_line_even_when_it_has_fewer_characters() {
        let deck = deck(vec![code(1, "more characters\n幅広")]);
        let lines = code_frames(&theme(), &deck, &[190_000, 800_000]);
        let (expected, mut wide) = layout(&theme(), &deck, &lines);
        let (second, _) = expected
            .find(SlideIndex(0), Held::CodeLine(RegionIndex(0), 0, 1))
            .unwrap();
        wide.leaves.push(Leaf {
            owner: Some(second),
            ..leaf((10_000, 30_000), (780_000, 0))
        });
        let found = report(&deck, &wide);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, Code::HorizontalOverflow);
        assert!(
            found[0].message.contains("400pt wider"),
            "{}",
            found[0].message
        );
        assert_eq!(
            found[0].notes[0],
            "line 2 of the block needs 800pt and has 400pt available"
        );
    }

    #[test]
    fn each_block_answers_for_the_widest_item_of_its_own_box() {
        let deck = deck(vec![paragraph(1, "a"), paragraph(3, "b")]);
        let found = |items: Vec<Leaf>| {
            let content = region(50_000);
            let found = report(&deck, &measurement(vec![content], items));
            let seen = found.iter().map(|found| {
                assert_eq!(found.code, Code::HorizontalOverflow);
                (found.message.clone(), found.primary.as_ref().unwrap().span)
            });
            seen.collect::<Vec<_>>()
        };
        let wider = |by: &str, line: usize| {
            let message = format!("content in slot `body` exceeds its available width by {by}");
            (message, Span::line(line, 1))
        };
        let line = |block: usize, left: i64, right: i64| Leaf {
            owner: Some(BoxIndex(block)),
            ..leaf((left, 35_000), (right - left, 0))
        };
        let rule = |left: i64, right: i64| Leaf {
            kind: ItemKind::Shape,
            ..line(0, left, right)
        };
        let three = vec![
            line(0, 0, 410_000),
            line(0, -60_000, 460_000),
            line(1, -100_000, 400_000),
        ];
        assert_eq!(found(three), vec![wider("120pt", 1), wider("100pt", 3)]);
        assert_eq!(found(vec![line(0, 0, 400_010)]), Vec::new());
        let barely = found(vec![line(0, 0, 400_011)]);
        assert_eq!(barely, vec![wider("0.011pt", 1)]);
        assert_eq!(found(vec![rule(0, 400_250)]), Vec::new());
        let bled = found(vec![rule(-1_250, 401_250)]);
        assert_eq!(bled, vec![wider("2pt", 1)]);
    }

    #[test]
    fn a_paragraph_keeps_the_same_shape_tolerance_at_every_rule_width() {
        let deck = deck(vec![paragraph(1, "inline")]);
        for width in [None, Some(mp(0)), Some(mp(4000))] {
            let mut theme = theme();
            theme.tables.rule_width = width;
            let report = |extra| {
                let mark = Leaf {
                    kind: ItemKind::Shape,
                    ..leaf((0, 0), (REGION_WIDTH.strict_add(extra), 1_000))
                };
                report_on(
                    &theme,
                    &deck,
                    &measurement(vec![region(20_000)], vec![mark]),
                )
            };
            assert_eq!(report(260), Vec::<Diagnostic>::new());
            let outside = report(261);
            assert_eq!(outside.len(), 1);
            assert_eq!(outside[0].code, Code::HorizontalOverflow);
        }
    }

    #[test]
    fn a_gutter_can_push_an_empty_cell_past_the_slot_without_a_rule() {
        let mut theme = theme();
        theme.tables.rule_width = Some(Length::ZERO);
        for slot in theme
            .masters
            .iter_mut()
            .flat_map(|master| &mut master.slots)
        {
            slot.accepts = slot.accepts.with(BlockKind::Table);
        }
        let [body, _] = table_and_nested_list();
        let span = Span::line(1, 8);
        let deck = deck(vec![Block { body, span }]);
        let examine = |by| {
            let initial = measurement(vec![region(80_000)], Vec::new());
            let (expected, mut measured) = layout(&theme, &deck, &initial);
            let (cell, _) = expected
                .find(SlideIndex(0), Held::Cell(RegionIndex(0), 0, 1))
                .unwrap();
            let frame = &mut measured.boxes[cell.0].frame;
            frame.origin.x = mp(REGION_WIDTH.strict_add(by));
            frame.size.width = Length::ZERO;
            report_on(&theme, &deck, &measured)
        };
        assert_eq!(examine(10), Vec::<Diagnostic>::new());
        for excess in [11, 160_000] {
            let found = examine(excess);
            assert_eq!(found.len(), 1, "{found:?}");
            let error = &found[0];
            assert_eq!(error.code, Code::HorizontalOverflow);
            assert_eq!(error.primary.as_ref().unwrap().span, span);
            assert!(
                error.message.ends_with(&format!("{:#}", mp(excess))),
                "{error:?}"
            );
        }
    }

    #[test]
    fn only_the_outer_table_box_has_room_for_the_rule() {
        let mut theme = theme();
        theme.tables.rule_width = Some(mp(4000));
        for slot in theme
            .masters
            .iter_mut()
            .flat_map(|master| &mut master.slots)
        {
            slot.accepts = slot.accepts.with(BlockKind::Table);
        }
        let examine = |body, held, extra| {
            let deck = deck(vec![Block {
                span: Span::line(1, 8),
                body,
            }]);
            let mut initial = measurement(vec![region(80_000)], Vec::new());
            let (expected, _) = layout(&theme, &deck, &initial);
            let (owner, _) = expected.find(SlideIndex(0), held).unwrap();
            let shape = Leaf {
                kind: ItemKind::Shape,
                owner: Some(owner),
                ..leaf((0, 0), (REGION_WIDTH.strict_add(extra), 1000))
            };
            initial.leaves.push(shape);
            report_on(&theme, &deck, &initial)
        };
        let outer = || Held::Block(RegionIndex(0), 0);
        let table = || {
            let [table, _] = table_and_nested_list();
            table
        };
        assert_eq!(examine(table(), outer(), 2010), Vec::<Diagnostic>::new());
        for overflow in [
            examine(table(), outer(), 2011),
            examine(table(), Held::Cell(RegionIndex(0), 0, 1), 2000),
            examine(paragraph(1, "body").body, outer(), 2000),
        ] {
            assert_eq!(overflow.len(), 1, "{overflow:?}");
            assert_eq!(overflow[0].code, Code::HorizontalOverflow);
        }
    }

    #[test]
    fn a_mark_uses_the_page_tolerance_for_the_full_stroke() {
        let deck = deck(vec![paragraph(1, "marked")]);
        let found = |left, top| {
            let mark = Leaf {
                kind: ItemKind::Shape,
                bounds: leaf((left, top), (30_000, 500)).bounds,
                ..leaf((0, 0), (30_000, 0))
            };
            let content = region(20_000);
            report(&deck, &measurement(vec![content], vec![mark]))
        };
        assert_eq!(found(-10, -10), Vec::new());
        for (left, top, code) in [
            (-11, 0, Code::HorizontalOverflow),
            (0, -11, Code::VerticalOverflow),
            (PAGE_WIDTH - 29_750, 0, Code::HorizontalOverflow),
            (0, PAGE_HEIGHT - 250, Code::VerticalOverflow),
        ] {
            let diagnostics = found(left, top);
            assert_eq!(diagnostics.len(), 1);
            assert_eq!(diagnostics[0].code, code);
        }
    }

    #[test]
    fn a_mark_can_leave_its_column_but_must_stay_on_the_page() {
        let mut theme = theme();
        theme.inline.mark.underline = Some(crate::theme::Underline {
            extent: mp(5_000),
            ..crate::theme::Underline::default()
        });
        let deck = deck(vec![paragraph(1, "first"), paragraph(3, "marked")]);
        let mark = |left, top, bottom| Leaf {
            owner: Some(BoxIndex(1)),
            kind: ItemKind::Shape,
            bounds: leaf((left, top), (30_000, bottom - top)).bounds,
            ..leaf((left, top), (30_000, 0))
        };
        let found = |items: Vec<Leaf>| {
            let content = region(50_000);
            report_on(&theme, &deck, &measurement(vec![content], items))
        };
        let low = mark(0, PAGE_HEIGHT - 1_000, PAGE_HEIGHT + 2_000);
        let high = mark(0, -1_000, 1_000);
        let side = mark(-4_000, 0, 2_000);
        for (item, code, by) in [
            (low.clone(), Code::VerticalOverflow, "2pt"),
            (high, Code::VerticalOverflow, "1pt"),
            (side, Code::HorizontalOverflow, "4pt"),
        ] {
            let result = found(vec![item]);
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].code, code);
            assert!(result[0].message.contains(by));
            assert_eq!(result[0].primary.as_ref().unwrap().span, Span::line(3, 1));
        }
        assert_eq!(found(vec![mark(-10, 0, PAGE_HEIGHT + 10)]), Vec::new());
        assert_eq!(found(vec![mark(372_000, 0, 2_000)]), Vec::new());
        assert_eq!(found(vec![low.clone(), low]).len(), 1);
    }

    #[test]
    fn a_centered_line_counts_both_ends_even_when_different_runs_draw_them() {
        let deck = deck(vec![paragraph(1, "ab")]);
        let content = region(40_000);
        let runs = vec![
            leaf((-7_000, 0), (207_000, 0)),
            leaf((200_000, 0), (207_000, 0)),
        ];
        let found = report(&deck, &measurement(vec![content], runs));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, Code::HorizontalOverflow);
        assert!(found[0].message.contains("14pt"));

        let decor = Decor::PageNumber {
            region: leaf((0, 0), (400_000, 20_000)).bounds,
            text: StyleName::new("body").unwrap(),
            align: Align::Center,
            format: String::from("{n}"),
        };
        let digits = vec![
            leaf((120_000, 0), (287_000, 0)),
            leaf((-7_000, 0), (127_000, 0)),
        ];
        let number = report_on_decor(&decor, [20_000; 3], digits);
        assert_eq!(number.len(), 1);
        assert_eq!(number[0].code, Code::DecorOverflow);
        assert!(number[0].message.contains("14pt"));
    }

    #[test]
    fn a_frame_must_match_both_sides_of_the_declared_box() {
        let deck = deck(vec![paragraph(1, "a")]);
        let found = |x, width| {
            let mut measured = measurement(vec![region(40_000)], Vec::new());
            let frame = leaf((x, 30_000), (width, 40_000)).bounds;
            let page = PageNumber(1);
            measured.boxes = vec![PlacedBox { page, frame }; 2];
            report(&deck, &measured)
        };
        assert_eq!(found(10, REGION_WIDTH), Vec::new());
        for (x, width) in [
            (11, REGION_WIDTH),
            (-11, REGION_WIDTH),
            (0, 399_989),
            (0, 400_011),
        ] {
            let result = found(x, width);
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].code, Code::OracleDisagreement);
            assert!(result[0].notes[0].contains("400pt wide"));
        }
    }

    #[test]
    fn a_frame_note_preserves_negative_coordinates_and_each_millipoint() {
        let deck = deck(vec![paragraph(1, "a")]);
        let mut measured = measurement(vec![region(40_129)], Vec::new());
        let frame = leaf((-20, 30_000), (399_010, 40_123)).bounds;
        let page = PageNumber(1);
        measured.boxes = vec![PlacedBox { page, frame }; 2];
        let found = report(&deck, &measured);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, Code::OracleDisagreement);
        assert_eq!(
            found[0].notes[0],
            "the frame is 399.01pt wide at x = -0.02pt and the region is 400pt wide at x = 0pt"
        );
        assert_eq!(
            found[0].notes[1],
            "content needs 40.129pt in height, the frame is 40.123pt tall at y = 30pt and the region is 100pt tall at y = 0pt"
        );
        assert_eq!(
            found[0].notes[2],
            "expected y = 29.935pt for the slot's vertical alignment"
        );
    }

    #[test]
    fn a_frame_uses_the_vertical_alignment_of_its_slot() {
        let deck = deck(vec![paragraph(1, "a")]);
        for (align, height, shift) in [
            (VerticalAlign::Middle, 40_000, 30_000),
            (VerticalAlign::Middle, 40_001, 29_999),
            (VerticalAlign::Bottom, 40_001, 59_999),
            (VerticalAlign::Top, 40_000, 0),
            (VerticalAlign::Top, 120_000, 0),
            (VerticalAlign::Middle, 120_000, 0),
            (VerticalAlign::Bottom, 120_000, 0),
        ] {
            let mut theme = theme();
            let master = theme
                .masters
                .iter_mut()
                .find(|m| m.name.as_str() == "page")
                .unwrap();
            let slot = &mut master.slots[0];
            slot.valign = align;
            slot.region.origin.y = mp(17_000);
            for delta in [-11_i64, -10, 0, 10, 11] {
                let mut actual = measurement(vec![region(height)], Vec::new());
                let frame = leaf((0, 17_000 + shift + delta), (REGION_WIDTH, height)).bounds;
                actual.boxes = vec![
                    PlacedBox {
                        page: PageNumber(1),
                        frame
                    };
                    2
                ];
                let found = report_on(&theme, &deck, &actual);
                if delta.abs() > 10 {
                    assert_eq!(
                        found.first().map(|d| d.code),
                        Some(Code::OracleDisagreement)
                    );
                    assert!(found[0].message.contains("slot `body`"));
                    assert_eq!(found[0].slide.as_ref().unwrap().number, 1);
                    assert!(found[0].notes.iter().any(|note| {
                        note.contains(&format!("expected y = {:#}", mp(17_000 + shift)))
                    }));
                } else if height > REGION_HEIGHT {
                    assert_eq!(found[0].code, Code::VerticalOverflow);
                } else {
                    assert_eq!(found, Vec::new());
                }
            }
        }
    }

    #[test]
    fn a_frame_apart_from_the_measure_is_a_defect() {
        let deck = deck(vec![paragraph(1, "a")]);
        let codes = |required: i64, top: i64, height: i64| {
            let content = region(required);
            let mut measured = measurement(vec![content], Vec::new());
            let frame = leaf((0, top), (REGION_WIDTH, height)).bounds;
            let page = PageNumber(1);
            measured.boxes = vec![PlacedBox { page, frame }; 2];
            let found = report(&deck, &measured);
            found.iter().map(|found| found.code).collect::<Vec<_>>()
        };
        for height in [40_011, 39_989] {
            assert_eq!(
                codes(40_000, 30_000, height),
                vec![Code::OracleDisagreement]
            );
        }
        assert_eq!(codes(40_000, 30_000, 40_010), Vec::new());
        assert_eq!(
            codes(40_000, 60_011, 40_000),
            vec![Code::OracleDisagreement]
        );
        assert_eq!(codes(40_000, -11, 40_000), vec![Code::OracleDisagreement]);
        assert_eq!(codes(120_000, 0, 120_000), vec![Code::VerticalOverflow]);
        assert_eq!(codes(120_000, 11, 120_000), vec![Code::OracleDisagreement]);
    }

    #[test]
    fn each_baseline_stays_inside_its_labelled_frame_within_tolerance() {
        let slides = (1..=2).map(|n| slide_of(n, "page", vec![paragraph(n, "Égj")]));
        let deck = deck_of(slides.collect());
        let (expected, mut measured) = layout(&theme(), &deck, &repeated(2, Vec::new()));
        let (owner, _) = expected
            .find(SlideIndex(1), Held::Block(RegionIndex(0), 0))
            .unwrap();
        let frame = &mut measured.boxes[owner.0].frame;
        frame.origin.y = mp(50_000);
        frame.size.height = mp(10_000);
        for (y, outside) in [
            (49_989, true),
            (49_990, false),
            (50_000, false),
            (58_800, false),
            (60_000, false),
            (60_010, false),
            (60_011, true),
        ] {
            let item = |x, kind| Leaf {
                page: PageNumber(2),
                owner: Some(owner),
                kind,
                bounds: leaf((x, y - 9_930), (1_000, 11_920)).bounds,
                ..leaf((x, y), (1_000, 0))
            };
            measured.leaves = vec![item(0, ItemKind::Text), item(1_000, ItemKind::Text)];
            let found = report(&deck, &measured);
            let actual: Vec<_> = found
                .iter()
                .map(|d| (d.code, d.slide.as_ref().map(|s| s.number)))
                .collect();
            let wanted = if outside {
                vec![(Code::OracleDisagreement, Some(2))]
            } else {
                Vec::new()
            };
            assert_eq!(actual, wanted);
            measured.leaves = vec![item(0, ItemKind::Shape), item(1_000, ItemKind::Image)];
            assert_eq!(report(&deck, &measured), Vec::new());
        }
    }

    #[test]
    fn an_item_that_belongs_to_no_block_is_a_defect_wherever_it_lies() {
        let shown = [1, 2].map(|number| slide_of(number, "page", vec![paragraph(number, "a")]));
        let deck = deck_of(shown.to_vec());
        let contents = [0, 1].map(|index| RegionMeasure {
            slide: SlideIndex(index),
            ..region(40_000)
        });
        let (whole_region, unknown) = (Some(BoxIndex(3)), Some(BoxIndex(4)));
        for (owner, x, y) in [
            (None, 0, 30_000),
            (None, 500_000, 300_000),
            (whole_region, -20_000, 0),
            (unknown, 0, 600_000),
        ] {
            let stray = Leaf {
                page: PageNumber(2),
                owner,
                ..leaf((x, y), (10_000, 10_000))
            };
            let mut measured = measurement(contents.to_vec(), vec![stray.clone(), stray]);
            measured.pages = PageCount(2);
            measured.slide_pages.push((SlideIndex(1), PageNumber(2)));
            let found = report(&deck, &measured);
            assert_eq!(found.len(), 1, "{owner:?}: {found:?}");
            assert_eq!(found[0].code, Code::MarkerMissing);
            let (x, y) = (mp(x), mp(y));
            let message = format!("an item at ({x:#}, {y:#}) belongs to no block and to no decor");
            assert_eq!(found[0].message, message);
            assert_eq!(found[0].slide.as_ref().map(|slide| slide.number), Some(2));
        }
    }

    #[test]
    fn no_verdict_hides_another() {
        let deck = deck(vec![paragraph(1, "a")]);
        let wide = leaf((0, 30_000), (500_000, 0));
        let stray = Leaf {
            owner: None,
            ..wide.clone()
        };
        let measured = measurement(vec![region(120_000)], vec![wide, stray]);
        let found = report(&deck, &measured);
        assert_eq!(
            found.iter().map(|found| found.code).collect::<Vec<_>>(),
            [
                Code::VerticalOverflow,
                Code::HorizontalOverflow,
                Code::MarkerMissing,
            ]
        );
    }

    #[test]
    fn a_head_field_taller_than_its_decor_is_reported_once_by_its_largest_excess() {
        let decor = Decor::Field {
            region: leaf((500_000, 500_000), (100_000, 20_000)).bounds,
            text: StyleName::new("body").unwrap(),
            align: Align::Right,
            field: Field::Title,
        };
        let report = |heights| report_on_decor(&decor, heights, Vec::new());
        assert_eq!(report([20_000, 20_010, 19_000]), Vec::new());
        let found = report([20_000, 44_000, 32_000]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code.as_str(), "E0404");
        assert_eq!(
            found[0].message,
            "the title in the decor is 24pt taller than its box"
        );
        assert_eq!(found[0].slide.as_ref().map(|slide| slide.number), Some(2));
        assert_eq!(
            found[0].helps,
            [
                "shorten or remove `title` in the front matter",
                "use a theme with more room for it"
            ]
        );
    }

    #[test]
    fn the_field_uses_both_dimensions_of_its_worst_occurrence() {
        let decor = Decor::Field {
            region: leaf((0, 0), (100_000, 20_000)).bounds,
            text: StyleName::new("body").unwrap(),
            align: Align::Center,
            field: Field::Title,
        };
        let first = leaf((0, 0), (112_000, 0));
        let second = Leaf {
            owner: Some(BoxIndex(3)),
            page: PageNumber(2),
            ..leaf((-13_000, 0), (126_000, 0))
        };
        let found = report_on_decor(&decor, [44_000, 30_000, 20_000], vec![first, second]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, Code::DecorOverflow);
        assert_eq!(found[0].slide.as_ref().unwrap().number, 2);
        assert_eq!(
            found[0].message,
            "the title in the decor is 10pt taller and 26pt wider than its box"
        );
    }

    #[test]
    fn a_page_number_wider_than_its_decor_is_refused_whichever_side_it_passes() {
        let decor = Decor::PageNumber {
            region: leaf((500_000, 500_000), (100_000, 20_000)).bounds,
            text: StyleName::new("body").unwrap(),
            align: Align::Right,
            format: String::from("{n}"),
        };
        let report = |x, width| {
            let number = Leaf {
                owner: Some(BoxIndex(6)),
                ..leaf((x, 515_000), (width, 0))
            };
            report_on_decor(&decor, [20_000; 3], vec![number])
        };
        assert_eq!(report(500_000, 100_010), Vec::new());
        for x in [488_000, 494_000, 500_000] {
            let found = report(x, 112_000);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].code, Code::DecorOverflow);
            assert_eq!(
                found[0].message,
                "the page number in the decor is 12pt wider than its box"
            );
            assert_eq!(found[0].slide.as_ref().map(|slide| slide.number), Some(3));
            assert_eq!(found[0].helps, ["use a theme with more room for it"]);
        }
    }

    #[test]
    fn a_shape_of_the_decor_past_its_box_is_a_defect_reported_once() {
        let decor = Decor::Rect {
            region: leaf((500_000, 500_000), (100_000, 20_000)).bounds,
            color: StyleName::new("ink").unwrap(),
        };
        let report = |heights| report_on_decor(&decor, heights, Vec::new());
        assert_eq!(report([20_000, 20_010, 19_000]), Vec::new());
        let found = report([20_000, 32_000, 44_000]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, Code::OracleDisagreement);
        assert_eq!(
            found[0].message,
            "a shape or a picture passes its box at (500pt, 500pt) by 12pt"
        );
        assert_eq!(found[0].slide.as_ref().map(|slide| slide.number), Some(2));
    }

    #[test]
    fn an_image_or_a_shape_inside_a_backdrop_belongs_to_it_and_the_text_over_it_still_answers() {
        use crate::ir::Image;
        use crate::measure::ItemKind;
        use crate::theme::Layer;
        let hero_deck = deck_of(vec![slide_of(
            1,
            "hero",
            vec![
                paragraph(1, "a"),
                Block {
                    body: BlockBody::Image(Image {
                        path: crate::ir::AssetRef::new("pics/a.png").unwrap(),
                        alt: crate::ir::PlainText::default(),
                    }),
                    span: Span::line(3, 1),
                },
            ],
        )]);
        let mut hero = master("hero", &[]);
        hero.slots = vec![
            Slot {
                accepts: BlockKindSet::EMPTY.with(BlockKind::Image),
                region: Rect::new(
                    Point { x: mp(0), y: mp(0) },
                    Size {
                        width: mp(PAGE_WIDTH),
                        height: mp(PAGE_HEIGHT),
                    },
                ),
                layer: Layer::Back,
                capacity: Capacity::default().with_max_blocks(Some(1)),
                ..slot("backdrop")
            },
            Slot {
                region: Rect::new(
                    Point { x: mp(0), y: mp(0) },
                    Size {
                        width: mp(REGION_WIDTH),
                        height: mp(REGION_HEIGHT),
                    },
                ),
                ..slot("body")
            },
        ];
        let theme = {
            let mut found = theme();
            found.masters.push(hero);
            found
        };
        let report = |leaves: Vec<Leaf>| {
            let measured = measurement(vec![region(40_000)], leaves);
            report_on(&theme, &hero_deck, &measured)
        };
        // The backdrop's image starts inside the body's region and reaches far below it, as the walker reads it.
        let picture = Leaf {
            kind: ItemKind::Image,
            ..leaf((0, 0), (PAGE_WIDTH, PAGE_HEIGHT))
        };
        let scrim = Leaf {
            kind: ItemKind::Shape,
            ..leaf((0, 0), (PAGE_WIDTH, PAGE_HEIGHT))
        };
        assert_eq!(report(vec![picture.clone(), scrim.clone()]), Vec::new());
        let low = Leaf {
            raster: Some(crate::measure::PrintedRaster {
                pixels: crate::image::Pixels {
                    width: 960,
                    height: 540,
                },
                width: mp(PAGE_WIDTH),
            }),
            ..picture
        };
        let warnings = report(vec![low]);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, Code::LowResolution);
        assert_eq!(warnings[0].primary.as_ref().unwrap().span, Span::line(3, 1));
        assert!(
            warnings[0]
                .message
                .contains("`pics/a.png` prints at 72 pixels per inch")
        );
        let mut wide = scrim;
        wide.extent.size.width = mp(PAGE_WIDTH + 12_000);
        let defect = report(vec![wide]);
        assert_eq!(defect.len(), 1);
        assert_eq!(defect[0].code, Code::OracleDisagreement);
        // The text over it is still held to its region.
        let text = Leaf {
            owner: Some(BoxIndex(1)),
            ..leaf((0, 30_000), (500_000, 10_000))
        };
        assert_eq!(report(vec![text])[0].code, Code::HorizontalOverflow);
    }

    #[test]
    fn extra_pages_and_missing_glyphs_are_reported() {
        let deck = deck(vec![paragraph(1, "a"), paragraph(3, "b🦀")]);
        let mut spilled = measurement(vec![region(50_000)], Vec::new());
        spilled.pages = PageCount(2);
        let spilled_found = report(&deck, &spilled);
        assert_eq!(spilled_found[0].code, Code::MultiplePages);
        assert_eq!(
            spilled_found[0].message,
            "the document has 2 pages for 1 slide"
        );
        assert_eq!(
            spilled_found[0]
                .slide
                .as_ref()
                .and_then(|slide| slide.master.as_ref())
                .map(Identifier::as_str),
            Some("page")
        );
        let mut glyph = measurement(vec![region(50_000)], Vec::new());
        glyph.missing_glyphs = vec![
            MissingGlyph {
                page: PageNumber(1),
                character: '🦀',
            },
            MissingGlyph {
                page: PageNumber(1),
                character: '🦀',
            },
        ];
        let glyph_found = report(&deck, &glyph);
        assert_eq!(glyph_found.len(), 1);
        assert_eq!(glyph_found[0].code, Code::MissingGlyph);
        assert!(glyph_found[0].message.contains("U+1F980"));
        assert_eq!(
            glyph_found[0].primary.as_ref().unwrap().span,
            Span::line(3, 1)
        );
        assert_eq!(
            glyph_found[0].notes,
            vec!["the fonts tried: `BIZ UDPGothic`"]
        );
    }

    #[test]
    fn a_region_that_fits_needs_no_line_count_estimate() {
        let deck = deck(vec![paragraph(1, "a"), paragraph(3, "b")]);
        let placed = measurement(vec![region(80_000)], Vec::new());
        assert_eq!(report(&deck, &placed), Vec::new());
    }

    #[test]
    fn a_single_block_overflow_has_no_end_label_and_a_small_excess_no_line_help() {
        let deck = deck(vec![paragraph(1, "a")]);
        let barely = measurement(vec![region(101_000)], Vec::new());
        let found = report(&deck, &barely);
        assert_eq!(found[0].code, Code::VerticalOverflow);
        assert_eq!(found[0].secondary, Vec::new());
        assert!(
            !found[0]
                .helps
                .iter()
                .any(|help| help.starts_with("remove ")),
            "{:?}",
            found[0].helps
        );
    }

    fn masters_suggested(helps: &[String]) -> Vec<String> {
        helps
            .iter()
            .filter_map(|help| {
                help.strip_prefix("try master `")
                    .and_then(|rest| rest.split_once('`'))
                    .map(|(name, _)| String::from(name))
            })
            .collect()
    }

    #[test]
    fn a_taller_slot_needs_the_same_spacing_for_stacked_blocks() {
        use crate::theme::Measure;
        let measured = measurement(vec![region(400_000)], Vec::new());
        let suggested = |gap, blocks| {
            let mut theme = theme();
            let wide = theme
                .masters
                .iter_mut()
                .find(|master| master.name.as_str() == "wide")
                .unwrap();
            wide.slots[0].gap = Some(Measure::Points(mp(gap)));
            let found = report_on(&theme, &deck(blocks), &measured);
            assert_eq!(found[0].code, Code::VerticalOverflow);
            masters_suggested(&found[0].helps)
        };
        let pair = || vec![paragraph(1, "a"), paragraph(3, "b")];
        assert_eq!(suggested(14_401, pair()), Vec::<String>::new());
        assert_eq!(suggested(14_400, pair()), vec!["wide"]);
        assert_eq!(suggested(14_401, vec![paragraph(1, "a")]), vec!["wide"]);
    }

    #[test]
    fn only_suggest_a_slot_that_takes_all_blocks_without_reflow() {
        let deck = deck(vec![paragraph(1, "a"), paragraph(3, "b")]);
        let tall = measurement(vec![region(400_000)], Vec::new());
        let suggested = |change: fn(&mut Vec<Slot>)| {
            let mut theme = theme();
            let wide = theme
                .masters
                .iter_mut()
                .find(|m| m.name.as_str() == "wide")
                .unwrap();
            change(&mut wide.slots);
            masters_suggested(&report_on(&theme, &deck, &tall)[0].helps)
        };
        let none = Vec::<String>::new();
        assert_eq!(
            suggested(|s| s[0].capacity = s[0].capacity.with_max_blocks(Some(1))),
            none
        );
        assert_eq!(
            suggested(|s| s[0].region.size.width = mp(REGION_WIDTH / 2)),
            none
        );
        assert_eq!(
            suggested(|s| s[0].text = StyleName::new("meta").unwrap()),
            none
        );
        assert_eq!(suggested(|s| s[0].align = Some(Align::Right)), none);
        assert_eq!(
            suggested(|s| s.push(Slot {
                required: true,
                ..slot("second")
            })),
            none
        );
        assert_eq!(suggested(|s| s.insert(0, slot("first"))), none);
        assert_eq!(
            suggested(|s| {
                let mut first = slot("first");
                first.capacity = first.capacity.with_max_blocks(Some(1));
                first.region = s[0].region;
                s.insert(0, first);
            }),
            none
        );
    }

    #[test]
    fn suggestions_name_only_masters_whose_slot_binds_accepts_and_holds_the_content() {
        let deck = deck(vec![paragraph(1, "a"), paragraph(3, "b")]);
        let tall = measurement(vec![region(400_000)], Vec::new());
        let found = report(&deck, &tall);
        assert_eq!(found[0].code, Code::VerticalOverflow);
        assert_eq!(masters_suggested(&found[0].helps), vec!["wide"]);
        let sectioned = deck_of(vec![slide_of(
            1,
            "pair",
            vec![section_heading(1), paragraph(3, "a")],
        )]);
        let sectioned_found = report(&sectioned, &tall);
        assert_eq!(sectioned_found[0].code, Code::VerticalOverflow);
        assert_eq!(
            masters_suggested(&sectioned_found[0].helps),
            vec!["sectioned"]
        );
    }

    #[test]
    fn a_different_heading_style_requires_a_new_section_measurement() {
        let mut chosen = theme();
        let deck = deck_of(vec![slide_of(
            1,
            "pair",
            vec![section_heading(1), paragraph(3, "a")],
        )]);
        let measured = measurement(vec![region(400_000)], Vec::new());
        let suggestions = |theme: &Theme| {
            let found = report_on(theme, &deck, &measured);
            assert_eq!(found[0].code, Code::VerticalOverflow);
            masters_suggested(&found[0].helps).len()
        };
        let set = |theme: &mut Theme, master: &str| {
            theme
                .masters
                .iter_mut()
                .find(|m| m.name.as_str() == master)
                .unwrap()
                .slots[0]
                .heading_style = Some(StyleName::new("meta").unwrap());
        };
        set(&mut chosen, "sectioned");
        assert_eq!(suggestions(&chosen), 0);
        set(&mut chosen, "pair");
        assert_eq!(suggestions(&chosen), 1);
    }

    #[test]
    fn each_labelled_box_must_be_on_the_page_of_its_slide() {
        let deck = deck_of(vec![
            slide_of(1, "page", vec![paragraph(1, "first")]),
            slide_of(2, "page", vec![paragraph(3, "second")]),
        ]);
        let (_, measured) = layout(&theme(), &deck, &repeated(2, Vec::new()));
        assert_eq!(report(&deck, &measured), Vec::new());
        for index in [2, 3] {
            let mut measured = measured.clone();
            measured.boxes[index].page = PageNumber(1);
            let result = report(&deck, &measured);
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].code, Code::OracleDisagreement);
            assert_eq!(
                result[0].message,
                "a box appears on page 1 but its slide starts on page 2"
            );
            assert_eq!(result[0].helps, [super::DEFECT]);
            assert_eq!(result[0].slide.as_ref().unwrap().number, 2);
        }
    }

    #[test]
    fn a_block_and_a_page_number_use_the_master_of_their_own_slide() {
        let mut theme = theme();
        let wide = theme
            .masters
            .iter_mut()
            .find(|master| master.name.as_str() == "wide")
            .unwrap();
        wide.decor.push(Decor::PageNumber {
            region: leaf((500_000, 500_000), (100_000, 20_000)).bounds,
            text: StyleName::new("body").unwrap(),
            align: Align::Right,
            format: String::from("{n}"),
        });
        let deck = deck_of(vec![
            slide_of(1, "page", vec![paragraph(1, "first")]),
            slide_of(2, "wide", vec![paragraph(3, "second")]),
        ]);
        let (_, emitted) = compose(&deck, &theme).unwrap();
        let first = region(20_000);
        let mut second = first;
        second.slide = SlideIndex(1);
        let mut measured = measurement(vec![first, second], Vec::new());
        measured.pages = PageCount(2);
        measured.slide_pages.push((SlideIndex(1), PageNumber(2)));
        let block = Held::Block(RegionIndex(0), 0);
        for (held, code) in [
            (block, Code::HorizontalOverflow),
            (Held::Decor(0), Code::DecorOverflow),
        ] {
            let (owner, expected) = emitted.expected.find(SlideIndex(1), held).unwrap();
            let mut item = leaf((0, 0), (expected.bounds.size.width.0 + 12_000, 0));
            item.page = PageNumber(2);
            item.owner = Some(owner);
            item.bounds.origin = expected.bounds.origin;
            item.extent = item.bounds;
            measured.leaves = vec![item];
            let found = report_on(&theme, &deck, &measured);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].code, code);
            assert!(found[0].message.contains("12pt"));
            let slide = found[0].slide.as_ref().unwrap();
            assert_eq!(slide.number, 2);
            assert_eq!(slide.master.as_ref().unwrap().as_str(), "wide");
        }
    }

    #[test]
    fn the_first_largest_mark_sets_the_axis_of_the_overflow() {
        let deck = deck(vec![paragraph(1, "marked")]);
        let mark = |left, top| Leaf {
            kind: ItemKind::Shape,
            bounds: leaf((left, top), (30_000, 5_000)).bounds,
            ..leaf((0, 0), (30_000, 0))
        };
        let small = mark(-1_000, 0);
        let corner = mark(-2_000, -2_000);
        let side = mark(-2_000, 0);
        for (items, code) in [
            (
                vec![small.clone(), corner.clone(), side.clone()],
                Code::VerticalOverflow,
            ),
            (vec![side, corner, small], Code::HorizontalOverflow),
        ] {
            let content = region(20_000);
            let found = report(&deck, &measurement(vec![content], items));
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].code, code);
            assert!(found[0].message.contains("2pt"));
        }
    }

    #[test]
    fn low_resolution_reports_density_and_suggests_a_smaller_printed_size() {
        for (width, printed, density) in [
            (1, 144_000, "0 pixels"),
            (1, 72_000, "1 pixel"),
            (2, 72_000, "2 pixels"),
        ] {
            let picture = crate::measure::PrintedRaster {
                pixels: crate::image::Pixels { width, height: 1 },
                width: mp(printed),
            };
            let warning = picture.resolution_warning("tide.png").unwrap();
            assert_eq!(
                warning.message,
                alloc::format!("the image `tide.png` prints at {density} per inch, below 144")
            );
            assert_eq!(
                warning.helps,
                ["use an image with more pixels or reduce its printed size"]
            );
        }
    }

    #[test]
    fn a_theme_image_uses_the_pixel_density_of_each_placement() {
        let picture = leaf((0, 0), (100_000, 50_000));
        let decor = Decor::Image {
            path: String::from("symbol.png"),
            region: picture.bounds,
        };
        let report = |width| {
            let image = Leaf {
                kind: ItemKind::Image,
                raster: Some(crate::measure::PrintedRaster {
                    pixels: crate::image::Pixels { width, height: 100 },
                    width: mp(100_000),
                }),
                ..picture.clone()
            };
            report_on_decor(&decor, [50_000; 3], vec![image])
        };
        assert_eq!(report(200), Vec::new());
        let warnings = report(199);
        assert_eq!(warnings.len(), 1);
        let warning = &warnings[0];
        assert_eq!(warning.code, Code::LowResolution);
        assert_eq!(warning.slide.as_ref().unwrap().number, 1);
        assert!(
            warning
                .message
                .contains("`symbol.png` prints at 143 pixels per inch")
        );
        assert!(warning.notes.iter().any(|note| note.contains("theme")));
    }

    #[test]
    fn image_density_warnings_follow_the_block_on_each_side_of_a_gap() {
        let theme = theme();
        let image = |line, path| Block {
            body: BlockBody::Image(crate::ir::Image {
                path: crate::ir::AssetRef::new(path).unwrap(),
                alt: crate::ir::PlainText::default(),
            }),
            span: Span::line(line, 16),
        };
        let blocks = vec![image(3, "top.png"), image(5, "bottom.png")];
        let deck = deck_of(vec![slide_of(1, "tall-images", blocks)]);
        let measured = measurement(vec![region(120_000)], Vec::new());
        let bound = bind(&deck, &theme).unwrap();
        let (expected, mut actual) = bound_layout(&bound, &measured);
        for (part, top) in [(0, 0), (1, 70_000)] {
            let (index, _) = expected
                .find(SlideIndex(0), Held::Block(RegionIndex(0), part))
                .unwrap();
            actual.leaves.push(Leaf {
                owner: Some(index),
                kind: ItemKind::Image,
                raster: Some(crate::measure::PrintedRaster {
                    pixels: crate::image::Pixels {
                        width: 100,
                        height: 50,
                    },
                    width: mp(100_000),
                }),
                ..leaf((0, top), (100_000, 50_000))
            });
        }
        let found = bound.diagnose(Measured {
            expected: &expected,
            measurement: &actual,
        });
        assert_eq!(found.len(), 2, "{found:?}");
        for (warning, line, path) in [(&found[0], 3, "top.png"), (&found[1], 5, "bottom.png")] {
            assert_eq!(warning.code, Code::LowResolution);
            assert_eq!(warning.primary.as_ref().unwrap().span, Span::line(line, 16));
            assert!(warning.message.contains(path));
        }
    }

    #[test]
    fn equal_page_number_excesses_keep_the_first_slide_and_its_dimensions() {
        let number = Decor::PageNumber {
            region: leaf((0, 0), (100_000, 20_000)).bounds,
            text: StyleName::new("body").unwrap(),
            align: Align::Right,
            format: String::from("{n}"),
        };
        for (height, slide, excess) in [(45_000, 1, "25pt wider"), (45_001, 2, "25.001pt taller")] {
            let first = leaf((0, 0), (125_000, 0));
            let found = report_on_decor(&number, [20_010, height, 20_000], vec![first]);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].code, Code::DecorOverflow);
            assert_eq!(found[0].slide.as_ref().unwrap().number, slide);
            assert_eq!(
                found[0].message,
                format!("the page number in the decor is {excess} than its box")
            );
        }
    }

    #[test]
    fn a_region_cannot_take_the_place_of_another() {
        let deck = deck_of(vec![
            slide_of(1, "page", vec![paragraph(1, "first")]),
            slide_of(2, "wide", vec![paragraph(3, "second")]),
        ]);
        let (_, complete) = layout(&theme(), &deck, &repeated(2, Vec::new()));
        for (records, affected) in [
            (vec![1_usize, 0], vec![]),
            (vec![1], vec![1]),
            (vec![0, 0], vec![1, 2]),
            (vec![1, 1], vec![1, 2]),
            (vec![1, 0, 1], vec![2]),
            (vec![], vec![1, 2]),
        ] {
            let mut actual = complete.clone();
            actual.regions = records
                .into_iter()
                .map(|index| complete.regions[index])
                .collect();
            let problems = report(&deck, &actual);
            let slides: Vec<_> = problems
                .iter()
                .map(|d| d.slide.as_ref().unwrap().number)
                .collect();
            assert_eq!(slides, affected);
            for problem in &problems {
                assert_eq!(problem.code, Code::MarkerMissing);
                assert_eq!(problem.helps, [super::DEFECT]);
                assert!(problem.message.contains("slot `body`"));
                let index = problem.slide.as_ref().unwrap().number.saturating_sub(1);
                assert!(problem.message.contains(&format!("sivi-m-{index}-0")));
            }
        }
    }

    #[test]
    fn two_slots_on_one_slide_need_distinct_measurements() {
        let mut theme = theme();
        let master = theme
            .masters
            .iter_mut()
            .find(|m| m.name.as_str() == "page")
            .unwrap();
        master.slots[0].capacity = master.slots[0].capacity.with_max_blocks(Some(1));
        let mut second = master.slots[0].clone();
        second.name = Identifier::new("right").unwrap();
        second.region.origin.x = mp(460_000);
        master.slots.push(second);
        let deck = deck(vec![paragraph(1, "a"), paragraph(2, "b")]);
        let mut input = repeated(1, Vec::new());
        let mut right = region(30_000);
        right.region = RegionIndex(1);
        input.regions.insert(0, right);
        let (_, mut complete) = layout(&theme, &deck, &input);
        assert_eq!(report_on(&theme, &deck, &complete), Vec::new());

        complete.regions[1] = right;
        let problems = report_on(&theme, &deck, &complete);
        assert_eq!(problems.len(), 2);
        assert_eq!(
            problems[0].message,
            "measurement `sivi-m-0-0` for slot `body` is missing"
        );
        assert_eq!(
            problems[1].message,
            "measurement `sivi-m-0-1` for slot `right` occurs more than once"
        );

        let mut unknown = input.regions[0];
        unknown.region = RegionIndex(2);
        input.regions.push(unknown);
        let unexpected = report_on(&theme, &deck, &input);
        assert_eq!(unexpected.len(), 1);
        assert_eq!(unexpected[0].code, Code::Internal);
        assert!(unexpected[0].message.contains("sivi-m-0-2"));
        assert_eq!(unexpected[0].helps, [super::DEFECT]);
        assert_eq!(unexpected[0].slide.as_ref().unwrap().number, 1);

        input.regions.push(unknown);
        assert_eq!(report_on(&theme, &deck, &input), unexpected);
    }

    #[test]
    fn a_spill_after_two_rejected_slides_names_the_original_slide() {
        let theme = theme();
        let mut deck = deck_of(
            (1..=3)
                .map(|n| slide_of(n, "page", vec![paragraph(n, "word")]))
                .collect(),
        );
        deck.slides[2].span = Span::line(19, 4);
        let (layouts, errors) = crate::bind::bind_for_preview(&deck, &theme, &[0, 1].into());
        assert_eq!(errors, []);
        let expected = layouts.typst_source().unwrap().expected;
        let mut placed = repeated(3, Vec::new());
        placed.regions = vec![RegionMeasure {
            slide: SlideIndex(2),
            ..region(REGION_HEIGHT)
        }];
        placed.boxes = expected
            .boxes
            .iter()
            .map(|b| PlacedBox {
                page: PageNumber(3),
                frame: b.bounds,
            })
            .collect();
        let judge = |actual: &Measurement| {
            layouts.diagnose(Measured {
                expected: &expected,
                measurement: actual,
            })
        };
        assert_eq!(judge(&placed), []);
        placed.pages = PageCount(4);
        let found = judge(&placed);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, Code::MultiplePages);
        assert_eq!(found[0].primary.as_ref().unwrap().span, deck.slides[2].span);
        assert_eq!(found[0].slide.as_ref().unwrap().number, 3);
    }

    #[test]
    fn regions_and_pages_are_matched_slide_by_slide() {
        let mut deck = deck_of(vec![
            slide_of(1, "page", vec![paragraph(1, "a")]),
            slide_of(2, "wide", vec![paragraph(1, "b")]),
        ]);
        deck.slides[1].span = Span::line(7, 6);
        let mut second = region(400_000);
        second.slide = SlideIndex(1);
        let mut fits = measurement(vec![region(50_000), second], Vec::new());
        fits.pages = PageCount(2);
        fits.slide_pages = vec![
            (SlideIndex(0), PageNumber(1)),
            (SlideIndex(1), PageNumber(2)),
        ];
        assert_eq!(report(&deck, &fits), Vec::new());
        let mut spilled = fits;
        let first = &deck.slides[0];
        let following = &deck.slides[1];
        let one = "this slide spilled onto 1 more page";
        let two = "this slide spilled onto 2 more pages";
        for (next, last, spills) in [
            (3, 3, vec![(first, one)]),
            (2, 4, vec![(following, two)]),
            (4, 5, vec![(first, two), (following, one)]),
        ] {
            spilled.pages = PageCount(last);
            spilled.slide_pages = vec![
                (SlideIndex(1), PageNumber(next)),
                (SlideIndex(0), PageNumber(1)),
            ];
            let found = report(&deck, &spilled);
            assert_eq!(found.len(), spills.len());
            for (diagnostic, (slide, text)) in found.iter().zip(spills) {
                assert_eq!(diagnostic.code, Code::MultiplePages);
                assert_eq!(diagnostic.slide.as_ref().unwrap().number, slide.number);
                let label = diagnostic.primary.as_ref().unwrap();
                assert_eq!(label.span, slide.span);
                assert_eq!(label.text, text);
            }
        }
    }

    #[test]
    fn a_missing_slide_marker_cannot_identify_a_spill() {
        let deck = deck(vec![paragraph(1, "a")]);
        let mut measured = measurement(vec![region(50_000)], Vec::new());
        measured.pages = PageCount(2);
        measured.slide_pages.clear();
        assert_eq!(report(&deck, &measured)[0].code, Code::MarkerMissing);
    }

    #[test]
    fn conflicting_markers_do_not_assign_extra_pages_to_a_slide() {
        let deck = deck_of(vec![
            slide_of(1, "page", vec![paragraph(1, "a")]),
            slide_of(2, "wide", vec![paragraph(1, "b")]),
        ]);
        let mut second = region(50_000);
        second.slide = SlideIndex(1);
        let mut measured = measurement(vec![region(50_000), second], Vec::new());
        measured.pages = PageCount(3);
        let marker = |index, page| (SlideIndex(index), PageNumber(page));
        let first = marker(0, 1);
        let last = marker(1, 3);
        for markers in [
            vec![first],
            vec![first, first, last],
            vec![first, marker(2, 3)],
            vec![marker(0, 0), last],
            vec![marker(0, 2), last],
            vec![marker(0, 2), marker(1, 1)],
            vec![first, marker(1, 1)],
            vec![first, marker(1, 4)],
        ] {
            measured.slide_pages = markers;
            let found = report(&deck, &measured);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].code, Code::MarkerMissing);
            assert!(found[0].slide.is_none());
            assert!(found[0].primary.is_none());
            assert_eq!(found[0].helps, [super::DEFECT]);
        }
        measured.pages = PageCount(u32::MAX);
        measured.slide_pages = vec![first, marker(1, u32::MAX)];
        let found = report(&deck, &measured);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, Code::MultiplePages);
        assert_eq!(found[0].slide.as_ref().unwrap().number, 1);
        assert_eq!(
            found[0].primary.as_ref().unwrap().text,
            "this slide spilled onto 4294967293 more pages"
        );
    }

    #[test]
    fn a_measurement_names_the_bound_slide_at_its_position() {
        let theme = theme();
        let mut deck = deck_of(
            (1..=2)
                .map(|n| slide_of(n, "page", vec![paragraph(1, "a")]))
                .collect(),
        );
        deck.slides[1].id = Some(Identifier::new("second").unwrap());
        let bound = bind(&deck, &theme).unwrap();
        let (expected, actual) = bound_layout(&bound, &repeated(2, Vec::new()));
        let reporter = super::Reporter::new(
            &bound,
            Measured {
                expected: &expected,
                measurement: &actual,
            },
        );
        for (index, source) in (0..).zip(&deck.slides) {
            let selected = reporter.slide_of(SlideIndex(index)).unwrap();
            assert!(core::ptr::eq(selected, source));
            let reference = reporter.reference(SlideIndex(index)).unwrap();
            assert_eq!(reference.id, source.id);
            assert_eq!(reference.number, source.number);
        }
        for index in [2, u32::MAX] {
            assert!(reporter.slide_of(SlideIndex(index)).is_none());
            assert!(reporter.reference(SlideIndex(index)).is_none());
        }
    }
}
