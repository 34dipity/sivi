//! Binding every slide of a deck to the slots of its master, block by block through the binder.
//!
//! The result names, for each slide, its master and the blocks each slot holds, which the emitter places and the report reads.

use crate::binder::{self, BindState, Input, Phase, Refusal, Step};
use crate::diagnostic::{Code, Diagnostic, SlideRef};
use crate::ir::{Block, BlockBody, BlockKind, Deck, Slide};
use crate::master_rules::{self, Resolution};
use crate::protocol::SlideIndex;
use crate::slot_rules::{BlockFacts, SlotGrammar, admits};
use crate::span::Span;
use crate::text::Identifier;
use crate::theme::{Binding, Master, Slot, Theme};
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// A deck whose every slide is bound to a master of the theme.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundDeck<'deck, 'theme> {
    slides: SlideLayouts<'deck, 'theme>,
}

/// The slides that can enter layout, at their original positions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SlideLayouts<'deck, 'theme> {
    deck: &'deck Deck,
    theme: &'theme Theme,
    slides: Vec<BoundSlide<'deck, 'theme>>,
}

impl<'deck, 'theme> SlideLayouts<'deck, 'theme> {
    /// The original deck, including slides without a layout.
    #[must_use]
    pub const fn deck(&self) -> &'deck Deck {
        self.deck
    }

    /// The source of the selected masters.
    #[must_use]
    pub const fn theme(&self) -> &'theme Theme {
        self.theme
    }

    /// The successful bindings in deck order.
    #[must_use]
    pub const fn bindings(&self) -> &[BoundSlide<'deck, 'theme>] {
        self.slides.as_slice()
    }

    /// Drop the bindings for slides with unavailable inputs.
    /// Return whether any binding changed so a caller can stop retrying.
    pub fn omit(&mut self, unavailable: &BTreeSet<SlideIndex>) -> bool {
        let before = self.slides.len();
        self.slides
            .retain(|slide| !unavailable.contains(&slide.index));
        self.slides.len() != before
    }

    pub(crate) fn selected(&self, index: SlideIndex) -> Option<&BoundSlide<'deck, 'theme>> {
        let position = self
            .slides
            .binary_search_by_key(&index, |slide| slide.index)
            .ok()?;
        self.slides.get(position)
    }
}

impl<'deck, 'theme> BoundDeck<'deck, 'theme> {
    pub(crate) const fn layouts(&self) -> &SlideLayouts<'deck, 'theme> {
        &self.slides
    }

    /// The deck whose blocks the binder placed.
    #[must_use]
    pub const fn deck(&self) -> &'deck Deck {
        self.slides.deck()
    }

    /// The theme that supplies the masters and slots.
    #[must_use]
    pub const fn theme(&self) -> &'theme Theme {
        self.slides.theme()
    }

    /// The slides in the order the deck gives them.
    ///
    /// Callers cannot reorder the binding.
    ///
    /// ```compile_fail,E0616
    /// use sivi_core::bind::BoundDeck;
    ///
    /// fn reorder(bound: &mut BoundDeck<'_, '_>) {
    ///     bound.slides.reverse();
    /// }
    /// ```
    ///
    /// The deck keeps its order for as long as the binding needs it.
    ///
    /// ```compile_fail,E0502
    /// use sivi_core::{bind::bind, ir::Deck, theme::Theme};
    ///
    /// fn reorder(deck: &mut Deck, theme: &Theme) {
    ///     if let Ok(bound) = bind(deck, theme) {
    ///         deck.slides.reverse();
    ///         drop(bound);
    ///     }
    /// }
    /// ```
    #[must_use]
    pub const fn slides(&self) -> &[BoundSlide<'deck, 'theme>] {
        self.slides.bindings()
    }
}

/// One slide bound to its master.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundSlide<'deck, 'theme> {
    pub index: SlideIndex,
    source: &'deck Slide,
    master: &'theme Master,
    /// The regions in the order their first block appears.
    pub regions: Vec<BoundRegion<'deck, 'theme>>,
}

impl<'deck, 'theme> BoundSlide<'deck, 'theme> {
    /// The slide that supplies the content.
    #[must_use]
    pub const fn source(&self) -> &'deck Slide {
        self.source
    }

    /// The master that sets the layout for the slide.
    #[must_use]
    pub const fn master(&self) -> &'theme Master {
        self.master
    }
}

/// The blocks a slot holds, in reading order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundRegion<'deck, 'theme> {
    slot: &'theme Slot,
    blocks: Vec<&'deck Block>,
}

impl<'deck, 'theme> BoundRegion<'deck, 'theme> {
    /// The slot that holds the blocks.
    #[must_use]
    pub const fn slot(&self) -> &'theme Slot {
        self.slot
    }

    /// The blocks from the slide in the order they fill the slot.
    #[must_use]
    pub const fn blocks(&self) -> &[&'deck Block] {
        self.blocks.as_slice()
    }
}

/// A list depth outside the range of the binder's counter.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Overflow;

/// The slot grammar of a master, with `follows` as the index of the slot it names.
#[must_use]
pub fn grammar(master: &Master) -> Vec<SlotGrammar> {
    master
        .slots
        .iter()
        .map(|slot| SlotGrammar {
            binds: slot.binds,
            accepts: slot.accepts,
            required: slot.required,
            follows: slot
                .follows
                .as_ref()
                .and_then(|name| master.slots.iter().position(|other| other.name == *name)),
            capacity: slot.capacity,
        })
        .collect()
}

fn count(measure: usize) -> Result<u32, Overflow> {
    u32::try_from(measure).map_err(|_beyond| Overflow)
}

/// What the binder reads of a block.
///
/// # Errors
///
/// Returns `Overflow` when the list depth exceeds the range of the binder's counter.
pub fn input(block: &Block) -> Result<Input, Overflow> {
    let depth = match &block.body {
        BlockBody::Heading(heading) => return Ok(Input::Heading(heading.level)),
        BlockBody::List(list) => count(list.depth())?,
        BlockBody::Paragraph(_)
        | BlockBody::Code(_)
        | BlockBody::Quote(_)
        | BlockBody::Image(_)
        | BlockBody::Table(_) => 0,
    };
    Ok(Input::Block(BlockFacts::new(block.body.kind(), depth)))
}

/// Whether a fresh slot on another master can take the block at its current depth.
fn accepts(master: &Master, read: Read<'_>) -> bool {
    let Input::Block(facts) = read.input else {
        return false;
    };
    grammar(master).into_iter().any(|slot| {
        matches!(slot.binds, Binding::Flow | Binding::Section(_)) && admits(slot, 0, facts).is_ok()
    })
}

/// The names in backticks, separated by commas, or `none`.
fn names<'a>(names: impl Iterator<Item = &'a Identifier>) -> String {
    let mut listed = String::new();
    for name in names {
        if !listed.is_empty() {
            listed.push_str(", ");
        }
        listed.push('`');
        listed.push_str(name.as_str());
        listed.push('`');
    }
    if listed.is_empty() {
        String::from("none")
    } else {
        listed
    }
}

/// `count` of `noun`, with the plural `nouns` beyond one and `no` for zero.
fn counted(count: usize, noun: &str) -> String {
    match count {
        0 => format!("no {noun}s"),
        1 => format!("1 {noun}"),
        many => format!("{many} {noun}s"),
    }
}

/// What a slot cannot hold of a block, one line per exceeded limit.
fn room(slot: &Slot, filled: u32, facts: BlockFacts) -> Vec<String> {
    let name = &slot.name;
    let blocks = slot.capacity.max_blocks();
    let depth = slot.capacity.depth;
    let mut found = Vec::new();
    if let Some(most) = blocks
        && filled >= most
    {
        found.push(format!(
            "slot `{name}` has reached its `max_blocks` limit of {most}"
        ));
    }
    if facts.kind == BlockKind::List
        && let Some(most) = depth
        && facts.depth > most
    {
        found.push(format!(
            "slot `{name}` sets `max_depth` to {most}, but the list has depth {}",
            facts.depth
        ));
    }
    found
}

/// A block as the binder read it.
#[derive(Clone, Copy)]
struct Read<'a> {
    block: &'a Block,
    input: Input,
}

impl Read<'_> {
    const fn kind(self) -> BlockKind {
        match self.input {
            Input::Heading(_) => BlockKind::Heading,
            Input::Block(facts) => facts.kind,
        }
    }
}

/// One slide against its master, which every diagnostic of the slide names.
struct Scene<'deck, 'theme> {
    theme: &'theme Theme,
    master: &'theme Master,
    slots: Vec<SlotGrammar>,
    slide: &'deck Slide,
}

impl Scene<'_, '_> {
    fn diagnostic(&self, code: Code, message: String) -> Diagnostic {
        Diagnostic::new(code, message).on_slide(SlideRef {
            number: self.slide.number,
            id: self.slide.id.clone(),
            master: Some(self.master.name.clone()),
        })
    }

    fn too_large(&self, block: &Block) -> Diagnostic {
        self.diagnostic(
            Code::LimitExceeded,
            String::from("the nesting depth of the list exceeds the range of the counter"),
        )
        .at(block.span, String::from("this block"))
        .help(String::from("split the block"))
    }

    fn late_title(&self, state: BindState, span: Span) -> Diagnostic {
        let titled = self
            .slots
            .iter()
            .zip(state.filled)
            .any(|(slot, filled)| slot.binds == Binding::Title && filled > 0);
        let help = if titled {
            "merge the two titles into one heading"
        } else {
            "move the heading to the top of the slide"
        };
        self.diagnostic(
            Code::TitlePosition,
            String::from("a `#` heading may only open the slide"),
        )
        .at(span, String::from("this heading comes after other content"))
        .help(String::from(help))
    }

    fn missing_title(&self, span: Span) -> Diagnostic {
        let mut titled = self
            .theme
            .masters
            .iter()
            .filter(|master| master.slots.iter().any(|slot| slot.binds == Binding::Title))
            .map(|master| &master.name)
            .peekable();
        let help = if titled.peek().is_none() {
            String::from("remove the `#` heading")
        } else {
            format!("use a master with a title slot: {}", names(titled))
        };
        self.diagnostic(
            Code::TitlePosition,
            format!(
                "master `{}` has no title slot for a `#` heading",
                self.master.name
            ),
        )
        .at(span, String::from("this heading has no slot"))
        .help(help)
    }

    fn section_count(&self, state: BindState, span: Span) -> Diagnostic {
        let opened = match state.phase {
            Phase::Section(number) => number.saturating_add(1),
            Phase::Start | Phase::Titled | Phase::Flow => 1,
        };
        let available = self
            .master
            .slots
            .iter()
            .filter(|slot| matches!(slot.binds, Binding::Section(_)))
            .count();
        self.diagnostic(
            Code::SectionCount,
            format!(
                "this `##` opens section {opened}, but master `{}` has {}",
                self.master.name,
                counted(available, "section slot")
            ),
        )
        .at(
            span,
            String::from("this heading opens one section too many"),
        )
        .help(String::from(if available == 0 {
            "remove the `##` heading"
        } else {
            "remove the extra `##` heading or move the section to another slide"
        }))
    }

    fn move_within_slide(&self, state: BindState, facts: BlockFacts) -> Option<(String, u32)> {
        let shortest = BlockFacts::new(facts.kind, 1);
        let (slot, _) = self
            .slots
            .iter()
            .zip(state.filled)
            .filter(|(slot, filled)| {
                matches!(slot.binds, Binding::Flow | Binding::Section(_))
                    && admits(**slot, *filled, shortest).is_ok()
            })
            .min_by_key(|(slot, _)| facts.depth_excess(slot.capacity))?;
        let help = match slot.binds {
            Binding::Flow => String::from("move the block before the first `##` heading"),
            Binding::Section(number) => {
                format!("move the block below the `##` heading for section {number}")
            }
            Binding::Title | Binding::Subtitle => return None,
        };
        Some((help, facts.depth_excess(slot.capacity)))
    }

    fn no_slot(&self, state: BindState, read: Read<'_>) -> Diagnostic {
        let kind = read.kind();
        let span = read.block.span;
        let diagnostic =
            if let (Phase::Section(number), Input::Block(facts)) = (state.phase, read.input) {
                let rejected = self
                    .diagnostic(
                        Code::NoSlotForBlock,
                        format!(
                            "section {number} of master `{}` does not accept {} blocks",
                            self.master.name,
                            kind.name()
                        ),
                    )
                    .at(
                        span,
                        format!("this {} block cannot go in section {number}", kind.name()),
                    );
                if let Some((help, excess)) = self.move_within_slide(state, facts) {
                    let moved = rejected.help(help);
                    if excess > 0 {
                        let limit = facts.depth.saturating_sub(excess);
                        return moved.help(format!("reduce the list depth to {limit} or less"));
                    }
                    return moved;
                }
                rejected
            } else {
                self.diagnostic(
                    Code::NoSlotForBlock,
                    format!(
                        "no slot of master `{}` accepts {} blocks",
                        self.master.name,
                        kind.name()
                    ),
                )
                .at(span, format!("this {} block has no slot", kind.name()))
            };
        let accepting: Vec<&Identifier> = self
            .theme
            .masters
            .iter()
            .filter(|master| master.name != self.master.name && accepts(master, read))
            .map(|master| &master.name)
            .collect();
        if accepting.is_empty() {
            diagnostic.help(String::from("remove the block"))
        } else {
            diagnostic.help(format!(
                "use a master whose slots accept {} blocks: {}",
                kind.name(),
                names(accepting.into_iter())
            ))
        }
    }

    fn capacity(&self, state: BindState, read: Read<'_>) -> Diagnostic {
        let Input::Block(facts) = read.input else {
            return self.no_slot(state, read);
        };
        let mut diagnostic = self
            .diagnostic(
                Code::CapacityExceeded,
                format!(
                    "no slot of master `{}` has room for this {} block",
                    self.master.name,
                    facts.kind.name()
                ),
            )
            .at(
                read.block.span,
                String::from("this block exceeds every slot that accepts it"),
            );
        let mut correction: Option<(bool, u32)> = None;
        for (index, slot) in self.master.slots.iter().enumerate() {
            let candidate = match state.phase {
                Phase::Section(number) => slot.binds == Binding::Section(number),
                Phase::Start | Phase::Titled | Phase::Flow => slot.binds == Binding::Flow,
            };
            if !candidate || !slot.accepts.contains(facts.kind) {
                continue;
            }
            let filled = state.filled.get(index).copied().unwrap_or(0);
            let shortest = BlockFacts::new(facts.kind, 1);
            if self
                .slots
                .get(index)
                .is_some_and(|grammar| admits(*grammar, 0, shortest).is_ok())
            {
                let full = !slot.capacity.allows_another(filled);
                let here = (full, facts.depth_excess(slot.capacity));
                correction = Some(correction.map_or(here, |prior| prior.min(here)));
            }
            for line in room(slot, filled, facts) {
                diagnostic = diagnostic.note(line);
            }
        }
        if let Some((full, excess)) = correction {
            if full {
                diagnostic = diagnostic.help(String::from("move a block to another slide"));
            }
            if excess > 0 {
                let limit = facts.depth.saturating_sub(excess);
                diagnostic = diagnostic.help(format!("reduce the list depth to {limit} or less"));
            }
        } else {
            diagnostic = diagnostic.help(String::from("remove the block"));
        }
        diagnostic
    }

    fn under_heading(&self, number: u32, read: Read<'_>) -> Diagnostic {
        let kind = read.kind().name();
        let diagnostic = self
            .diagnostic(
                Code::NoSlotForBlock,
                format!("this {kind} block needs a section heading"),
            )
            .at(
                read.block.span,
                String::from("this block precedes the first section"),
            )
            .help(format!(
                "move the block below the `##` heading for section {number}"
            ));
        if let Input::Block(BlockFacts {
            kind: BlockKind::List,
            depth,
        }) = read.input
            && let Some(limit) = self
                .slots
                .iter()
                .find(|slot| slot.binds == Binding::Section(number))
                .and_then(|slot| slot.capacity.depth)
            && depth > limit
        {
            return diagnostic.help(format!("reduce the list depth to {limit} or less"));
        }
        diagnostic
    }

    fn refusal(&self, state: BindState, read: Read<'_>, reason: Refusal) -> Diagnostic {
        let span = read.block.span;
        match reason {
            Refusal::MissingTitle => self.missing_title(span),
            Refusal::LateTitle => self.late_title(state, span),
            Refusal::SectionCount => self.section_count(state, span),
            Refusal::SectionRequired(number) => self.under_heading(number, read),
            Refusal::SectionKind | Refusal::FlowKind => self.no_slot(state, read),
            Refusal::Capacity => self.capacity(state, read),
        }
    }

    fn empty(&self, index: usize, state: BindState) -> Diagnostic {
        let Some((slot, grammar)) = self.master.slots.get(index).zip(self.slots.get(index)) else {
            return self.diagnostic(
                Code::Internal,
                format!("the binder named slot {index}, which the master lacks"),
            );
        };
        let kinds = names_of_kinds(*grammar);
        let help = match slot.binds {
            Binding::Title => String::from("open the slide with a `#` heading"),
            Binding::Subtitle => String::from("write a paragraph right after the `#` heading"),
            Binding::Section(_) | Binding::Flow if kinds.is_empty() => format!(
                "change slot `{}` in the theme so it can hold at least one content block",
                slot.name
            ),
            Binding::Section(number) => {
                if matches!(state.phase, Phase::Section(open) if open >= number) {
                    format!("add a block ({kinds}) under the `##` heading for section {number}")
                } else {
                    format!("open section {number} with `##` and add a block ({kinds})")
                }
            }
            Binding::Flow => format!("add a block the slot accepts: {kinds}"),
        };
        self.diagnostic(
            Code::RequiredSlotEmpty,
            format!(
                "slot `{}` of master `{}` is required but holds nothing",
                slot.name, self.master.name
            ),
        )
        .at(self.slide.span, String::from("this slide leaves it empty"))
        .help(help)
    }
}

/// The kinds a slot can hold when a list has no nested items.
fn names_of_kinds(slot: SlotGrammar) -> String {
    let mut listed = String::new();
    for kind in BlockKind::ALL {
        if kind != BlockKind::Heading && admits(slot, 0, BlockFacts::new(kind, 1)).is_ok() {
            if !listed.is_empty() {
                listed.push_str(", ");
            }
            listed.push_str(kind.name());
        }
    }
    listed
}

fn missing_master(theme: &Theme, slide: &Slide) -> Diagnostic {
    Diagnostic::new(
        Code::MasterMissing,
        format!(
            "slide {} names no master, and the deck sets no `default_master`",
            slide.number
        ),
    )
    .at(slide.span, String::from("this slide"))
    .help(String::from(
        "write `master: <name>` in the slide's front matter, or `default_master: <name>` in the head of the deck",
    ))
    .note(format!(
        "theme `{}` has the masters {}",
        theme.name,
        names(theme.masters.iter().map(|master| &master.name))
    ))
    .on_slide(SlideRef {
        number: slide.number,
        id: slide.id.clone(),
        master: None,
    })
}

#[derive(Clone, Copy)]
enum MasterSource<'a> {
    Default(&'a Span),
    Slide(&'a Slide),
}

fn unknown_master(theme: &Theme, name: &Identifier, source: MasterSource<'_>) -> Diagnostic {
    let known: Vec<Identifier> = theme
        .masters
        .iter()
        .map(|master| master.name.clone())
        .collect();
    let (span, label) = match source {
        MasterSource::Default(span) => (*span, "the deck's `default_master` names it"),
        MasterSource::Slide(slide) => (
            slide.master_span.unwrap_or(slide.span),
            "this slide names it",
        ),
    };
    let mut diagnostic = Diagnostic::new(
        Code::UnknownMaster,
        format!("theme `{}` has no master `{name}`", theme.name),
    )
    .at(span, String::from(label));
    if let Some(near) = master_rules::closest(name, &known) {
        diagnostic = diagnostic.help(format!("did you mean `{near}`?"));
    }
    if let MasterSource::Slide(slide) = source {
        diagnostic = diagnostic.on_slide(SlideRef {
            number: slide.number,
            id: slide.id.clone(),
            master: Some(name.clone()),
        });
    }
    diagnostic.note(format!(
        "theme `{}` has the masters {}",
        theme.name,
        names(known.iter())
    ))
}

fn find_master<'a>(
    theme: &'a Theme,
    name: &Identifier,
    source: MasterSource<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<&'a Master> {
    let found = theme.masters.iter().find(|master| master.name == *name);
    if found.is_none() {
        diagnostics.push(unknown_master(theme, name, source));
    }
    found
}

/// Group blocks by the slot that took them, even when two slots have equal values.
fn hold<'deck, 'theme>(
    regions: &mut Vec<BoundRegion<'deck, 'theme>>,
    slot: &'theme Slot,
    block: &'deck Block,
) {
    match regions
        .iter_mut()
        .find(|region| core::ptr::eq(region.slot, slot))
    {
        Some(region) => region.blocks.push(block),
        None => regions.push(BoundRegion {
            slot,
            blocks: alloc::vec![block],
        }),
    }
}

fn bind_slide<'deck, 'theme>(
    scene: &Scene<'deck, 'theme>,
    index: SlideIndex,
    diagnostics: &mut Vec<Diagnostic>,
) -> BoundSlide<'deck, 'theme> {
    let mut state = BindState::default();
    let mut regions = Vec::new();
    for block in &scene.slide.blocks {
        let Ok(input) = input(block) else {
            diagnostics.push(scene.too_large(block));
            continue;
        };
        let read = Read { block, input };
        match binder::step(&scene.slots, state, read.input) {
            Step::Bound { slot, state: next } => {
                state = next;
                if let Some(selected) = scene.master.slots.get(slot) {
                    hold(&mut regions, selected, block);
                } else {
                    diagnostics.push(scene.empty(slot, state));
                }
            }
            Step::Refused {
                reason,
                state: same,
            } => {
                state = same;
                diagnostics.push(scene.refusal(state, read, reason));
            }
        }
    }
    if let Some(slot) = binder::unfilled(&scene.slots, state) {
        diagnostics.push(scene.empty(slot, state));
    }
    BoundSlide {
        index,
        source: scene.slide,
        master: scene.master,
        regions,
    }
}

/// Binds every slide of `deck` to a master of `theme`.
///
/// # Errors
///
/// Returns every binding diagnostic when any slide cannot be bound.
pub fn bind<'deck, 'theme>(
    deck: &'deck Deck,
    theme: &'theme Theme,
) -> Result<BoundDeck<'deck, 'theme>, Vec<Diagnostic>> {
    let (slides, diagnostics) = bind_for_preview(deck, theme, &BTreeSet::new());
    if diagnostics.is_empty() {
        Ok(BoundDeck { slides })
    } else {
        Err(diagnostics)
    }
}

/// Bind each slide except the zero-based positions that failed before binding.
/// A failed slide keeps its place in the deck and contributes no regions.
#[must_use]
pub fn bind_for_preview<'deck, 'theme>(
    deck: &'deck Deck,
    theme: &'theme Theme,
    excluded: &BTreeSet<usize>,
) -> (SlideLayouts<'deck, 'theme>, Vec<Diagnostic>) {
    let (slides, diagnostics) = select(deck, theme, excluded);
    let layouts = SlideLayouts {
        deck,
        theme,
        slides,
    };
    (layouts, diagnostics)
}

fn select<'deck, 'theme>(
    deck: &'deck Deck,
    theme: &'theme Theme,
    excluded: &BTreeSet<usize>,
) -> (Vec<BoundSlide<'deck, 'theme>>, Vec<Diagnostic>) {
    let positions = deck.slides.iter().enumerate();
    let active = positions.filter(|(i, _)| !excluded.contains(i));
    let mut diagnostics = Vec::new();
    let mut slides = Vec::new();
    let default = deck.head.default_master.as_ref();
    let inherited = default.and_then(|name| {
        let (_, first) = active.clone().find(|(_, slide)| slide.master.is_none())?;
        let span = deck
            .head
            .default_master_span
            .as_ref()
            .unwrap_or(&first.span);
        find_master(theme, name, MasterSource::Default(span), &mut diagnostics)
    });
    for (position, slide) in active {
        let master = match master_rules::resolve(slide.master.as_ref(), default) {
            Resolution::Named(name) => {
                find_master(theme, name, MasterSource::Slide(slide), &mut diagnostics)
            }
            Resolution::Defaulted(_) => inherited,
            Resolution::Missing => {
                diagnostics.push(missing_master(theme, slide));
                None
            }
        };
        let Some(master) = master else {
            continue;
        };
        let Ok(index) = u32::try_from(position) else {
            diagnostics.push(
                Diagnostic::new(
                    Code::LimitExceeded,
                    format!(
                        "slide {} is beyond the slides the binder counts",
                        slide.number
                    ),
                )
                .at(slide.span, String::from("this slide")),
            );
            continue;
        };
        let scene = Scene {
            theme,
            master,
            slots: grammar(master),
            slide,
        };
        let before = diagnostics.len();
        let bound = bind_slide(&scene, SlideIndex(index), &mut diagnostics);
        if diagnostics.len() == before {
            slides.push(bound);
        }
    }
    (slides, diagnostics)
}

#[cfg(test)]
mod tests {
    use super::{bind, grammar, input, room};
    use crate::binder::Input;
    use crate::diagnostic::Code;
    use crate::ir::{
        Alignment, AssetRef, Block, BlockBody, BlockKind, Deck, Head, Heading, HeadingLevel, Image,
        Inline, List, ListItem, ListKind, Paragraph, PlainText, Slide, Table, TableRow,
    };
    use crate::slot_rules::BlockFacts;
    use crate::span::{LineColumn, Span};
    use crate::text::Identifier;
    use crate::theme::fixture::{id, master, slot, tiny};
    use crate::theme::{Binding, BlockKindSet, Capacity, Slot, Theme};
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    /// A page accepts paragraphs and lists up to two levels deep.
    fn page() -> Theme {
        let mut theme = tiny();
        let mut page = master("page", &["title", "body", "caption", "left"]);
        page.slots = vec![
            Slot {
                binds: Binding::Title,
                accepts: BlockKindSet::EMPTY,
                required: true,
                ..slot("title")
            },
            Slot {
                accepts: BlockKindSet::EMPTY
                    .with(BlockKind::Paragraph)
                    .with(BlockKind::List),
                capacity: Capacity {
                    depth: Some(2),
                    ..Capacity::default()
                },
                ..slot("body")
            },
            Slot {
                follows: Some(id("body")),
                capacity: Capacity::default().with_max_blocks(Some(1)),
                ..slot("caption")
            },
            Slot {
                binds: Binding::Section(1),
                ..slot("left")
            },
        ];
        theme.masters.push(page);
        theme
    }

    fn block(line: usize, body: BlockBody) -> Block {
        Block {
            body,
            span: Span::line(line, 1),
        }
    }

    fn heading(line: usize, level: HeadingLevel) -> Block {
        block(
            line,
            BlockBody::Heading(Heading {
                level,
                inlines: vec![Inline::Text(String::from("t"))],
            }),
        )
    }

    fn paragraph(line: usize) -> Block {
        block(
            line,
            BlockBody::Paragraph(Paragraph {
                inlines: vec![Inline::Text(String::from("p"))],
            }),
        )
    }

    fn nested_list(line: usize) -> Block {
        let mut outer = list(line, 1);
        let BlockBody::List(first) = &mut outer.body else {
            panic!("a list");
        };
        for _ in 0..2 {
            first.items[0].nested = Some(first.clone());
        }
        outer
    }

    fn list(line: usize, items: usize) -> Block {
        block(
            line,
            BlockBody::List(List {
                kind: ListKind::Bullet,
                items: (0..items)
                    .map(|_| ListItem {
                        span: Span::line(line, 1),
                        inlines: Vec::new(),
                        nested: None,
                    })
                    .collect(),
            }),
        )
    }

    fn deck(master: Option<&str>, blocks: Vec<Block>) -> Deck {
        Deck {
            head: Head::default(),
            slides: vec![Slide {
                master: master.map(|name| Identifier::new(name).unwrap()),
                ..Slide::with_blocks(1, blocks)
            }],
        }
    }

    fn codes(deck: &Deck, theme: &Theme) -> Vec<Code> {
        match bind(deck, theme) {
            Ok(_) => Vec::new(),
            Err(diagnostics) => diagnostics.iter().map(|d| d.code).collect(),
        }
    }

    #[test]
    fn skipping_unavailable_slides_keeps_the_other_positions() {
        use crate::protocol::SlideIndex;

        let theme = page();
        let mut input = deck(Some("a"), vec![paragraph(1)]);
        for number in 2..=6 {
            input.slides.push(Slide {
                number,
                ..input.slides[0].clone()
            });
        }
        let (mut layouts, errors) = super::bind_for_preview(&input, &theme, &[1].into());
        assert_eq!(errors, Vec::new());
        let missing = [0, 1, 4, 6].map(SlideIndex).into();
        assert!(layouts.omit(&missing));
        let indices: Vec<_> = layouts.bindings().iter().map(|b| b.index.0).collect();
        assert_eq!(indices, [2, 3, 5]);
        assert!(!layouts.omit(&missing));
        assert_eq!(layouts.selected(SlideIndex(4)), None);
        assert_eq!(layouts.selected(SlideIndex(5)).unwrap().source().number, 6);
        assert!(layouts.omit(&[2, 3, 5].map(SlideIndex).into()));
        assert_eq!(layouts.bindings().len(), 0);
        assert_eq!(layouts.deck().slides.len(), 6);
        assert_eq!(bind(&input, &theme).unwrap().slides().len(), 6);
    }

    #[test]
    fn selection_preserves_indices_and_skips_unusable_slides() {
        let theme = page();
        let mut input = deck(Some("a"), vec![paragraph(1)]);
        input.head.default_master = Some(id("absent"));
        for (number, name) in [
            (2, None),
            (3, Some("missing")),
            (4, Some("page")),
            (5, Some("b")),
        ] {
            input.slides.push(Slide {
                number,
                master: name.map(id),
                ..input.slides[0].clone()
            });
        }
        let (kept, errors) = super::select(&input, &theme, &[1].into());
        let sites: Vec<_> = errors
            .iter()
            .map(|d| (d.code, d.slide.as_ref().unwrap().number))
            .collect();
        assert_eq!(
            sites,
            [(Code::UnknownMaster, 3), (Code::RequiredSlotEmpty, 4)]
        );
        let indices: Vec<_> = kept.iter().map(|b| b.index.0).collect();
        assert_eq!(indices, [0, 4]);
        assert!(core::ptr::eq(
            kept[1].source(),
            input.slides.last().unwrap()
        ));
        assert_eq!(bind(&input, &theme).unwrap_err().len(), 3);
    }

    #[test]
    fn a_slide_binds_its_blocks_to_regions_in_order() {
        let theme = page();
        let deck = deck(
            Some("page"),
            vec![
                heading(1, HeadingLevel::Title),
                paragraph(3),
                list(5, 2),
                paragraph(8),
                heading(10, HeadingLevel::Section),
                paragraph(12),
            ],
        );
        let bound = bind(&deck, &theme).unwrap();
        let [slide] = bound.slides() else {
            panic!("one slide");
        };
        assert!(core::ptr::eq(slide.source(), &raw const deck.slides[0]));
        assert!(core::ptr::eq(slide.master(), &raw const theme.masters[2]));
        assert_eq!(slide.regions.len(), 4);
        let positions = [vec![0], vec![1, 2], vec![3], vec![4, 5]];
        for (index, blocks) in positions.into_iter().enumerate() {
            let region = &slide.regions[index];
            assert!(core::ptr::eq(
                region.slot(),
                &raw const slide.master().slots[index]
            ));
            assert_eq!(region.blocks().len(), blocks.len());
            for (&block, position) in region.blocks().iter().zip(blocks) {
                assert!(core::ptr::eq(
                    block,
                    &raw const deck.slides[0].blocks[position]
                ));
            }
        }
    }

    #[test]
    fn a_slide_override_leaves_an_unknown_default_unused() {
        let theme = tiny();
        let mut input = deck(Some("a"), vec![paragraph(8)]);
        input.head.default_master = Some(id("absent"));
        assert_eq!(
            bind(&input, &theme).unwrap().slides()[0].master().name,
            id("a")
        );

        let next = Span::line(12, 8);
        input.slides.push(Slide {
            number: 2,
            master: None,
            span: next,
            ..input.slides[0].clone()
        });
        let errors = bind(&input, &theme).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, Code::UnknownMaster);
        assert_eq!(errors[0].primary.as_ref().unwrap().span, next);
        assert!(errors[0].slide.is_none());
    }

    #[test]
    fn an_unknown_master_labels_its_value_in_the_slide() {
        let theme = page();
        let mut input = deck(Some("pag"), vec![paragraph(1)]);
        let value = Span::new(LineColumn::new(5, 9), LineColumn::new(5, 11));
        input.slides[0].master_span = Some(value);
        let found = bind(&input, &theme).unwrap_err();
        assert_eq!(found[0].primary.as_ref().unwrap().span, value);
        assert_eq!(found[0].slide.as_ref().unwrap().number, 1);
        assert_eq!(
            found[0].slide.as_ref().unwrap().master,
            input.slides[0].master
        );
        assert_eq!(found[0].code, Code::UnknownMaster);
        assert_eq!(found[0].helps, vec!["did you mean `page`?"]);
    }

    #[test]
    fn a_missing_or_unknown_master_is_reported_with_the_known_names() {
        let theme = page();
        assert_eq!(
            codes(&deck(None, vec![paragraph(1)]), &theme),
            vec![Code::MasterMissing]
        );
        let mut input = deck(Some("pag"), vec![paragraph(1)]);
        input.slides[0].span = Span::line(9, 26);
        let unknown = bind(&input, &theme).unwrap_err();
        assert_eq!(
            unknown[0].primary.as_ref().unwrap().span,
            input.slides[0].span
        );
        assert_eq!(unknown[0].code, Code::UnknownMaster);
        assert_eq!(unknown[0].helps, vec!["did you mean `page`?"]);
        assert_eq!(
            unknown[0].notes,
            vec!["theme `tiny` has the masters `a`, `b`, `page`"]
        );
        let mut defaulted = deck(None, vec![paragraph(1)]);
        defaulted.head.default_master = Some(Identifier::new("zz").unwrap());
        let found = bind(&defaulted, &theme).unwrap_err();
        assert!(
            found[0]
                .primary
                .as_ref()
                .unwrap()
                .text
                .contains("default_master")
        );
        assert_eq!(found[0].helps, Vec::<String>::new());
    }

    #[test]
    fn every_refusal_of_the_binder_names_what_the_master_lacks() {
        let theme = page();
        let title = heading(1, HeadingLevel::Title);
        let full = bind(
            &deck(Some("page"), vec![title.clone(), nested_list(3)]),
            &theme,
        )
        .unwrap_err();
        assert_eq!(full[0].code, Code::CapacityExceeded);
        assert_eq!(
            full[0].notes,
            vec!["slot `body` sets `max_depth` to 2, but the list has depth 3"]
        );
        let image = block(
            3,
            BlockBody::Image(Image {
                path: AssetRef::new("a.png").unwrap(),
                alt: PlainText::default(),
            }),
        );
        let homeless = bind(&deck(Some("page"), vec![title.clone(), image]), &theme).unwrap_err();
        assert_eq!(homeless[0].code, Code::NoSlotForBlock);
        assert!(homeless[0].helps[0].contains("remove the block"));
        let sections = bind(
            &deck(
                Some("page"),
                vec![
                    title.clone(),
                    heading(3, HeadingLevel::Section),
                    heading(5, HeadingLevel::Section),
                ],
            ),
            &theme,
        )
        .unwrap_err();
        assert_eq!(sections[0].code, Code::SectionCount);
        assert!(sections[0].message.ends_with("1 section slot"));
        let late = bind(
            &deck(Some("page"), vec![title, heading(3, HeadingLevel::Title)]),
            &theme,
        )
        .unwrap_err();
        assert_eq!(late[0].code, Code::TitlePosition);
        assert_eq!(
            codes(&deck(Some("page"), vec![paragraph(1)]), &theme),
            vec![Code::RequiredSlotEmpty]
        );
        let titleless = bind(
            &deck(Some("a"), vec![heading(1, HeadingLevel::Title)]),
            &theme,
        )
        .unwrap_err();
        assert_eq!(titleless[0].code, Code::TitlePosition);
        assert!(titleless[0].message.contains("has no title slot"));
        assert_eq!(
            titleless[0].helps,
            vec!["use a master with a title slot: `page`"]
        );
    }

    /// A master with one flow slot of paragraphs that holds one block.
    fn narrow() -> Theme {
        let mut theme = tiny();
        let mut narrow = master("narrow", &[]);
        narrow.slots = vec![Slot {
            capacity: Capacity::default().with_max_blocks(Some(1)),
            ..slot("only")
        }];
        theme.masters.push(narrow);
        let mut sectioned = master("sectioned", &[]);
        sectioned.slots = vec![
            Slot {
                binds: Binding::Section(1),
                accepts: BlockKindSet::EMPTY
                    .with(BlockKind::Paragraph)
                    .with(BlockKind::List),
                capacity: Capacity {
                    depth: Some(2),
                    ..Capacity::default()
                },
                ..slot("left")
            },
            Slot {
                accepts: BlockKindSet::EMPTY.with(BlockKind::List),
                capacity: Capacity {
                    depth: Some(2),
                    ..Capacity::default()
                },
                ..slot("body")
            },
        ];
        theme.masters.push(sectioned);
        let mut flow_only = master("flow-only", &[]);
        flow_only.slots = vec![Slot {
            accepts: BlockKindSet::EMPTY
                .with(BlockKind::Paragraph)
                .with(BlockKind::List),
            required: true,
            ..slot("body")
        }];
        theme.masters.push(flow_only);
        theme
    }

    #[test]
    fn a_slot_names_the_block_limit_and_the_depth_of_a_list() {
        let mut body = slot("body");
        body.capacity = body.capacity.with_max_blocks(Some(1));
        body.capacity.depth = Some(1);
        let full = "slot `body` has reached its `max_blocks` limit of 1";
        let deep = "slot `body` sets `max_depth` to 1, but the list has depth 2";
        let list = BlockFacts::new(BlockKind::List, 2);
        assert_eq!(room(&body, 1, list), [full, deep]);
        assert_eq!(room(&body, 0, list), [deep]);
        let at_limit = BlockFacts::new(BlockKind::List, 1);
        assert_eq!(room(&body, 1, at_limit), [full]);
        assert_eq!(room(&body, 0, at_limit), Vec::<String>::new());
        let text = BlockFacts::new(BlockKind::Paragraph, u32::MAX);
        assert_eq!(room(&body, 1, text), [full]);
        assert_eq!(room(&body, 0, text), Vec::<String>::new());
    }

    #[test]
    fn capacity_notes_name_only_the_slots_in_play() {
        let theme = narrow();
        let blocks = bind(
            &deck(Some("narrow"), vec![paragraph(1), paragraph(3)]),
            &theme,
        )
        .unwrap_err();
        assert_eq!(blocks[0].code, Code::CapacityExceeded);
        assert_eq!(
            blocks[0].notes,
            vec!["slot `only` has reached its `max_blocks` limit of 1"]
        );
        let inside = bind(
            &deck(
                Some("sectioned"),
                vec![heading(1, HeadingLevel::Section), nested_list(3)],
            ),
            &theme,
        )
        .unwrap_err();
        assert_eq!(inside[0].code, Code::CapacityExceeded);
        assert_eq!(
            inside[0].notes,
            vec!["slot `left` sets `max_depth` to 2, but the list has depth 3"]
        );
    }

    #[test]
    fn an_empty_required_flow_slot_names_the_kinds_it_accepts() {
        let theme = narrow();
        let empty = bind(&deck(Some("flow-only"), Vec::new()), &theme).unwrap_err();
        assert_eq!(empty[0].code, Code::RequiredSlotEmpty);
        assert_eq!(
            empty[0].helps,
            vec!["add a block the slot accepts: paragraph, list"]
        );
    }

    #[test]
    fn every_block_kind_has_its_name() {
        let names: Vec<&str> = BlockKind::ALL.iter().map(|kind| kind.name()).collect();
        assert_eq!(
            names,
            [
                "heading",
                "paragraph",
                "list",
                "code",
                "quote",
                "image",
                "table"
            ]
        );
    }

    #[test]
    fn list_length_does_not_change_the_input_to_the_binder() {
        let flat = input(&list(1, 1)).unwrap();
        assert_eq!(input(&list(1, 9)).unwrap(), flat);
        assert_ne!(input(&nested_list(1)).unwrap(), flat);
    }

    #[test]
    fn a_depth_counter_overflow_names_the_slide_and_the_whole_list() {
        let theme = page();
        let master = theme.master(&id("page")).unwrap();
        let deck = deck(Some("page"), vec![nested_list(3)]);
        let slide = &deck.slides[0];
        let scene = super::Scene {
            theme: &theme,
            master,
            slots: grammar(master),
            slide,
        };
        let list = &slide.blocks[0];
        let diagnostic = scene.too_large(list);
        assert_eq!(diagnostic.code, Code::LimitExceeded);
        assert_eq!(diagnostic.primary.unwrap().span, list.span);
        assert_eq!(diagnostic.slide.unwrap().number, slide.number);
    }

    #[test]
    fn the_grammar_and_the_input_mirror_the_master_and_the_block() {
        let theme = page();
        let slots = grammar(&theme.masters[2]);
        assert_eq!(slots[2].follows, Some(1));
        assert_eq!(slots[0].binds, Binding::Title);
        assert!(slots[0].required);
        let Input::Block(facts) = input(&list(1, 2)).unwrap() else {
            panic!("a block");
        };
        assert_eq!((facts.kind, facts.depth), (BlockKind::List, 1));
        assert_eq!(
            input(&heading(1, HeadingLevel::Section)).unwrap(),
            Input::Heading(HeadingLevel::Section)
        );
        let row = |line: usize| TableRow {
            span: Span::line(line, 1),
            cells: vec![Vec::new(), Vec::new()],
        };
        let table = block(
            1,
            BlockBody::Table(Table {
                alignments: vec![Alignment::Unset, Alignment::Left],
                header: row(1),
                rows: vec![row(3)],
            }),
        );
        let Input::Block(cells) = input(&table).unwrap() else {
            panic!("a block");
        };
        assert_eq!((cells.kind, cells.depth), (BlockKind::Table, 0));
    }

    #[test]
    fn a_paragraph_before_the_first_section_needs_its_heading() {
        let errors = bind(&deck(Some("sectioned"), vec![paragraph(1)]), &narrow()).unwrap_err();
        assert_eq!(errors[0].code, Code::NoSlotForBlock);
        assert!(errors[0].message.contains("section heading"));
        assert!(errors[0].helps[0].contains("`##`"));
        assert!(errors[0].helps[0].contains("section 1"));
        assert!(!errors[0].helps[0].contains("`sectioned`"));
    }

    #[test]
    fn a_theme_without_title_slots_offers_no_switch_of_master() {
        let mut theme = narrow();
        theme
            .masters
            .retain(|item| item.name.as_str() == "flow-only");
        let blocks = vec![paragraph(1), heading(3, HeadingLevel::Title)];
        let errors = bind(&deck(Some("flow-only"), blocks), &theme).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, Code::TitlePosition);
        assert!(errors[0].message.contains("no title slot"));
        assert_eq!(errors[0].helps, ["remove the `#` heading"]);
    }

    #[test]
    fn a_heading_fix_never_needs_a_missing_slot_or_a_second_title() {
        let theme = page();
        let title = |line| heading(line, HeadingLevel::Title);
        let late = bind(&deck(Some("page"), vec![paragraph(1), title(3)]), &theme).unwrap_err();
        assert_eq!(late[0].helps, ["move the heading to the top of the slide"]);
        let duplicate = bind(&deck(Some("page"), vec![title(1), title(3)]), &theme).unwrap_err();
        assert_eq!(
            duplicate[0].helps,
            ["merge the two titles into one heading"]
        );
        let section = heading(1, HeadingLevel::Section);
        let missing = bind(
            &deck(Some("flow-only"), vec![section, paragraph(2)]),
            &narrow(),
        )
        .unwrap_err();
        assert!(missing[0].message.ends_with("has no section slots"));
        assert_eq!(missing[0].helps, ["remove the `##` heading"]);
    }

    #[test]
    fn an_open_required_section_needs_a_body() {
        let mut theme = narrow();
        let mut pair = master("pair", &[]);
        pair.slots = vec![
            Slot {
                binds: Binding::Section(1),
                required: true,
                accepts: BlockKindSet::EMPTY.with(BlockKind::Paragraph),
                ..slot("left")
            },
            Slot {
                binds: Binding::Section(2),
                required: true,
                accepts: BlockKindSet::EMPTY.with(BlockKind::List),
                ..slot("right")
            },
        ];
        theme.masters.push(pair);
        let section = |line| heading(line, HeadingLevel::Section);
        let missing =
            bind(&deck(Some("pair"), vec![section(1), paragraph(3)]), &theme).unwrap_err();
        let empty = bind(
            &deck(Some("pair"), vec![section(1), section(3), list(5, 2)]),
            &theme,
        )
        .unwrap_err();
        assert!(missing[0].helps[0].contains("section 2"));
        assert!(missing[0].helps[0].contains("list"));
        assert!(empty[0].helps[0].contains("paragraph"));
        assert!(!empty[0].helps[0].contains("add a `##` heading"));
    }

    #[test]
    fn the_section_must_take_the_whole_nesting_depth() {
        let mut theme = narrow();
        let mut page = master("pair", &[]);
        let section = |number, depth| Slot {
            binds: Binding::Section(number),
            accepts: BlockKindSet::EMPTY.with(BlockKind::List),
            capacity: Capacity {
                depth: Some(depth),
                ..Capacity::default()
            },
            ..slot(if number == 1 { "left" } else { "right" })
        };
        page.slots = vec![section(2, 3), section(1, 1)];
        let mut narrow = master("shallow", &[]);
        narrow.slots = vec![section(1, 1), section(2, 2)];
        theme.masters.push(narrow);
        theme.masters.push(page);
        let needed = |block| bind(&deck(Some("pair"), vec![block]), &theme).unwrap_err();
        assert_eq!(
            needed(nested_list(1))[0].helps,
            ["move the block below the `##` heading for section 2"]
        );
        assert!(needed(list(1, 4))[0].helps[0].contains("section 1"));
        let shallow = bind(&deck(Some("shallow"), vec![nested_list(1)]), &theme).unwrap_err();
        assert_eq!(
            shallow[0].helps,
            [
                "move the block below the `##` heading for section 2",
                "reduce the list depth to 2 or less"
            ]
        );
    }

    #[test]
    fn the_open_section_can_refuse_a_block_that_fits_elsewhere() {
        let mut theme = narrow();
        let mut split = master("split", &[]);
        let mut left = slot("left");
        left.binds = Binding::Section(1);
        left.accepts = BlockKindSet::EMPTY.with(BlockKind::Paragraph);
        let mut right = slot("right");
        right.binds = Binding::Section(2);
        right.accepts = BlockKindSet::EMPTY.with(BlockKind::List);
        let mut flow = right.clone();
        flow.binds = Binding::Flow;
        flow.name = id("flow");
        flow.capacity = flow.capacity.with_max_blocks(Some(1));
        split.slots = vec![flow, left, right];
        theme.masters.push(split);
        let section = heading(2, HeadingLevel::Section);
        let error = |blocks| {
            bind(&deck(Some("split"), blocks), &theme)
                .unwrap_err()
                .remove(0)
        };
        let moved = error(vec![section.clone(), nested_list(3)]);
        assert_eq!(moved.code, Code::NoSlotForBlock);
        assert!(moved.message.contains("section 1"));
        assert_eq!(
            moved.helps,
            ["move the block before the first `##` heading"]
        );
        let full = error(vec![list(1, 2), section, nested_list(3)]);
        assert_eq!(
            full.helps,
            ["move the block below the `##` heading for section 2"]
        );
    }

    #[test]
    fn a_different_master_must_admit_the_block_at_its_current_depth() {
        let mut theme = narrow();
        theme
            .masters
            .retain(|m| matches!(m.name.as_str(), "sectioned" | "flow-only"));
        let mut paragraphs = master("plain", &[]);
        let mut section = slot("side");
        section.binds = Binding::Section(1);
        section.accepts = BlockKindSet::EMPTY.with(BlockKind::Paragraph);
        paragraphs.slots.push(section);
        theme.masters.push(paragraphs);
        let blocks = vec![heading(1, HeadingLevel::Section), nested_list(2)];
        let error = |catalog: &Theme| {
            bind(&deck(Some("plain"), blocks.clone()), catalog)
                .unwrap_err()
                .remove(0)
        };
        assert_eq!(
            error(&theme).helps,
            ["use a master whose slots accept list blocks: `flow-only`"]
        );
        theme.masters.retain(|m| m.name.as_str() != "flow-only");
        assert_eq!(error(&theme).helps, ["remove the block"]);
    }

    #[test]
    fn a_full_slot_and_a_deep_list_require_different_changes() {
        let mut theme = narrow();
        let mut limited = master("limited", &[]);
        let mut body = slot("body");
        body.accepts = body.accepts.with(BlockKind::List);
        body.capacity = body.capacity.with_max_blocks(Some(1));
        body.capacity.depth = Some(2);
        limited.slots.push(body);
        theme.masters.push(limited);
        let error = |blocks| {
            bind(&deck(Some("limited"), blocks), &theme)
                .unwrap_err()
                .remove(0)
        };
        let move_block = "move a block to another slide";
        let reduce = "reduce the list depth to 2 or less";
        assert_eq!(error(vec![paragraph(1), list(3, 10)]).helps, [move_block]);
        assert_eq!(error(vec![nested_list(1)]).helps, [reduce]);
        assert_eq!(
            error(vec![paragraph(1), nested_list(3)]).helps,
            [move_block, reduce]
        );
        let other = Slot {
            accepts: BlockKindSet::EMPTY.with(BlockKind::List),
            capacity: Capacity {
                depth: Some(1),
                ..Capacity::default()
            },
            ..slot("other")
        };
        theme.masters.last_mut().unwrap().slots.push(other);
        let both = deck(Some("limited"), vec![paragraph(1), nested_list(2)]);
        assert_eq!(
            bind(&both, &theme).unwrap_err()[0].helps,
            ["reduce the list depth to 1 or less"]
        );
    }

    #[test]
    fn a_zero_block_or_list_limit_offers_no_destination() {
        for (blocks, depth) in [(Some(0), None), (None, Some(0))] {
            let mut theme = narrow();
            let mut only = master("only", &[]);
            let mut target = slot("target");
            target.accepts = BlockKindSet::EMPTY.with(BlockKind::List);
            target.binds = Binding::Section(1);
            target.capacity = target.capacity.with_max_blocks(blocks);
            target.capacity.depth = depth;
            only.slots.push(target);
            theme.masters = vec![only];
            let rejected = |parts| {
                bind(&deck(Some("only"), parts), &theme)
                    .unwrap_err()
                    .remove(0)
            };
            let first = rejected(vec![nested_list(1)]);
            assert_eq!(first.code, Code::NoSlotForBlock);
            assert_eq!(first.helps, ["remove the block"]);
            let after = rejected(vec![heading(1, HeadingLevel::Section), nested_list(2)]);
            assert_eq!(after.code, Code::CapacityExceeded);
            assert_eq!(after.helps, ["remove the block"]);
        }
    }

    #[test]
    fn moving_a_list_can_also_require_reducing_its_depth() {
        let mut theme = narrow();
        let mut first = slot("first");
        first.binds = Binding::Section(1);
        let mut second = slot("second");
        second.binds = Binding::Section(2);
        second.accepts = BlockKindSet::EMPTY.with(BlockKind::List);
        second.capacity.depth = Some(2);
        let mut split = master("split", &[]);
        split.slots = vec![first, second];
        theme.masters.push(split);
        let blocks = vec![heading(1, HeadingLevel::Section), nested_list(2)];
        let error = bind(&deck(Some("split"), blocks), &theme).unwrap_err();
        assert_eq!(
            error[0].helps,
            [
                "move the block below the `##` heading for section 2",
                "reduce the list depth to 2 or less"
            ]
        );
    }

    #[test]
    fn only_reachable_block_kinds_can_fill_an_empty_slot() {
        let mut theme = narrow();
        theme.masters = vec![master("custom", &["body"])];
        let body = &mut theme.masters[0].slots[0];
        body.required = true;
        body.accepts = body.accepts.with(BlockKind::List).with(BlockKind::Heading);
        body.capacity.depth = Some(0);
        let empty = deck(Some("custom"), Vec::new());
        let error = |catalog: &Theme| bind(&empty, catalog).unwrap_err().remove(0);
        assert_eq!(
            error(&theme).helps,
            ["add a block the slot accepts: paragraph"]
        );
        theme.masters[0].slots[0].capacity =
            theme.masters[0].slots[0].capacity.with_max_blocks(Some(0));
        assert_eq!(
            error(&theme).helps,
            ["change slot `body` in the theme so it can hold at least one content block"]
        );
        let section = &mut theme.masters[0].slots[0];
        section.binds = Binding::Section(1);
        section.capacity = section.capacity.with_max_blocks(None);
        section.accepts = BlockKindSet::EMPTY.with(BlockKind::List);
        let diagnosed = error(&theme);
        assert_eq!(diagnosed.code, Code::RequiredSlotEmpty);
        assert!(!diagnosed.helps[0].contains("`##`"));
        assert!(diagnosed.helps[0].contains("change slot `body`"));
    }

    #[test]
    fn the_binding_borrows_both_source_values() {
        let deck = deck(
            Some("page"),
            vec![heading(1, HeadingLevel::Title), paragraph(2)],
        );
        let theme = page();
        let bound = bind(&deck, &theme).unwrap();
        assert!(core::ptr::eq(bound.deck(), &raw const deck));
        assert!(core::ptr::eq(bound.theme(), &raw const theme));
    }
}
