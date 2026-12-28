//! What the Typst adapter reports back about a compiled deck, as values the report rules decide on.

use crate::fit_rules::overrun;
use crate::length::{Length, Rect};
use crate::protocol::{BoxIndex, RegionIndex, SlideIndex};
use crate::span::Span;
use crate::theme::Color;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// A page of the compiled document, counted from one.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct PageNumber(pub u32);

/// How many pages the compiled document has.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct PageCount(pub u32);

/// What the emitter placed on the page and expects the adapter to read back.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Expected {
    /// How many slides the deck has, each on its own page.
    pub slides: u32,
    pub regions: Vec<ExpectedRegion>,
    /// Every box the emitter placed, each at the position that its label spells.
    pub boxes: Vec<ExpectedBox>,
}

/// What a placed box holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Held {
    /// The content bound to a region of the slide.
    Region(RegionIndex),
    /// The block at a position of that content.
    Block(RegionIndex, usize),
    /// The paragraph inside a quotation, which has its own width.
    Quote(RegionIndex, usize),
    /// The paragraph of a list item by region, block, and source span.
    ListItem(RegionIndex, usize, Span),
    /// A table cell by region, block, and row, with the header at row zero.
    Cell(RegionIndex, usize, usize),
    /// A line of fenced code by region, block, and position, starting at zero.
    CodeLine(RegionIndex, usize, usize),
    /// The picture bound to a region behind the content.
    Backdrop(RegionIndex),
    /// The decor at this position of the master.
    Decor(usize),
}

/// One box the emitter placed under a label of its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct ExpectedBox {
    pub slide: SlideIndex,
    pub holds: Held,
    /// The area of the page that the theme gives the box.
    pub bounds: Rect,
}

impl Expected {
    /// The box on `slide` that holds `held`, with its position.
    #[must_use]
    pub fn find(&self, slide: SlideIndex, held: Held) -> Option<(BoxIndex, &ExpectedBox)> {
        let mut boxes = self.boxes.iter().enumerate();
        let (index, placed) =
            boxes.find(|(_, placed)| placed.slide == slide && placed.holds == held)?;
        Some((BoxIndex(index), placed))
    }
}

/// The measurements the emitter requests for a region.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct ExpectedRegion {
    pub slide: SlideIndex,
    pub region: RegionIndex,
}

/// Cumulative heights after each split point of a region's content, which never decrease.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash)]
pub struct Prefixes(Vec<Length>);

/// A prefix list that decreases somewhere, which no layout produces.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NotMonotonic {
    /// The index of the first prefix below its predecessor.
    pub index: usize,
}

impl Prefixes {
    /// The prefixes of `heights`, which must never decrease.
    ///
    /// # Errors
    ///
    /// Returns the index of the first prefix below its predecessor.
    pub fn new(heights: Vec<Length>) -> Result<Self, NotMonotonic> {
        let mut previous = Length::from_millipoints(i64::MIN);
        for (index, height) in heights.iter().enumerate() {
            if *height < previous {
                return Err(NotMonotonic { index });
            }
            previous = *height;
        }
        Ok(Self(heights))
    }

    pub(crate) fn bottoms(&self) -> core::slice::Iter<'_, Length> {
        self.0.iter()
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Length] {
        &self.0
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }
}

/// What the adapter measured for one bound region.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct RegionMeasure {
    pub slide: SlideIndex,
    pub region: RegionIndex,
    /// The height the content needs at the region's width.
    pub required: Length,
}

/// The frame that a placed box got in the layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct PlacedBox {
    pub page: PageNumber,
    /// The whole frame in page coordinates, whatever a clip around it hides.
    pub frame: Rect,
}

/// What kind of laid-out item a leaf is.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ItemKind {
    Text,
    Shape,
    Image,
}

/// A color as the page shows it, with its opacity from 0, invisible, to 255, opaque.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Tint {
    pub color: Color,
    pub alpha: u8,
}

/// What covers an area or draws an outline: one color, or the colors of a gradient's stops in order.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum Paint {
    Solid(Tint),
    Gradient(Vec<Tint>),
}

/// The decoded pixels and the width of the whole image on the page before clipping.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct PrintedRaster {
    pub pixels: crate::image::Pixels,
    pub width: Length,
}

/// Letters for the comparison with the ink of a line.
pub const LINE_SAMPLE: [char; 6] = ['É', 'Å', 'Ç', 'g', 'j', '国'];

/// A laid-out item with its box in page coordinates.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Leaf {
    pub page: PageNumber,
    /// The innermost box around the item, or nothing when no box holds it.
    pub owner: Option<BoxIndex>,
    pub kind: ItemKind,
    pub raster: Option<PrintedRaster>,
    /// The box around the ink, or the part of it that the clips show.
    pub bounds: Rect,
    /// The text sample at the same baseline, size, and weight, in page coordinates.
    pub sample: Option<Rect>,
    /// What counts against a box: the line a text's pen draws up to its last advance, a shape without its stroke, or what the clips show of an image.
    pub extent: Rect,
    /// The text a text item shows, for the checks that read what a line starts with.
    pub text: Option<String>,
    /// The paint of the glyphs or of the area, which an image and a bare outline lack.
    pub fill: Option<Paint>,
    /// The paint of the outline, when the item has one.
    pub stroke: Option<Paint>,
}

impl Leaf {
    /// Excess above and below the slot, only where ink extends past the sample.
    pub(crate) fn ink_edges(items: &[&Self], room: Rect) -> (Length, Length) {
        let bottom = |r: Rect| i128::from(r.origin.y.0).wrapping_add(i128::from(r.size.height.0));
        let (mut above, mut below) = (Length::ZERO, Length::ZERO);
        for item in items {
            let Some(sample) = item.sample else { continue };
            let ink = item.bounds.size;
            if !ink.width.is_positive() || !ink.height.is_positive() {
                continue;
            }
            if item.bounds.origin.y < sample.origin.y {
                above = above.max(room.origin.y.saturating_sub(item.bounds.origin.y));
            }
            if bottom(item.bounds) > bottom(sample) {
                let past = bottom(item.bounds).wrapping_sub(bottom(room)).max(0);
                below = below.max(Length(i64::try_from(past).unwrap_or(i64::MAX)));
            }
        }
        (above, below)
    }

    /// How far the item passes the two sides of `room` together, once a shape has passed each by `bleed`.
    #[must_use]
    pub fn overrun(&self, room: Rect, bleed: Length) -> Length {
        Self::excess(&[self], room, bleed)
    }

    /// Different runs of a centered line can pass opposite sides of the same box.
    pub(crate) fn excess(items: &[&Self], room: Rect, bleed: Length) -> Length {
        let (mut least, mut greatest) = (room.origin, room.origin);
        for item in items {
            let free = match item.kind {
                ItemKind::Shape => bleed,
                ItemKind::Text | ItemKind::Image => Length::ZERO,
            };
            let start = item.extent.origin.x;
            let end = start.saturating_add(item.extent.size.width);
            least.x = least.x.min(start.saturating_add(free));
            greatest.x = greatest.x.max(end.saturating_sub(free));
        }
        overrun(Rect::between(least, greatest), room).width
    }
}

/// A character the bundled and theme fonts cannot show.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct MissingGlyph {
    pub page: PageNumber,
    pub character: char,
}

/// Everything the adapter measured in one compiled deck.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Measurement {
    pub regions: Vec<RegionMeasure>,
    pub pages: PageCount,
    /// The page each slide marker landed on.
    pub slide_pages: Vec<(SlideIndex, PageNumber)>,
    /// The frame of every box of [`Expected::boxes`], in the same order.
    pub boxes: Vec<PlacedBox>,
    /// Every text, shape, and image item of every page.
    pub leaves: Vec<Leaf>,
    pub missing_glyphs: Vec<MissingGlyph>,
}

impl Measurement {
    /// The items of each box, and under `None` the items that lie in no box.
    #[must_use]
    pub fn by_owner(&self) -> BTreeMap<Option<BoxIndex>, Vec<&Leaf>> {
        let mut items: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for leaf in &self.leaves {
            items.entry(leaf.owner).or_default().push(leaf);
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::{Expected, ExpectedBox, Held, NotMonotonic, Prefixes};
    use crate::length::{Length, Rect};
    use crate::protocol::{BoxIndex, RegionIndex, SlideIndex};
    use alloc::vec;

    #[test]
    fn a_box_is_found_by_its_slide_and_by_what_it_holds() {
        let placed = |slide, holds| ExpectedBox {
            slide: SlideIndex(slide),
            holds,
            bounds: Rect::default(),
        };
        let (region, decor) = (Held::Region(RegionIndex(0)), Held::Decor(0));
        let first = [Held::Backdrop(RegionIndex(0)), decor, region];
        let mut expected = Expected::default();
        expected.boxes.extend(first.map(|holds| placed(0, holds)));
        expected.boxes.push(placed(1, region));
        let last = placed(1, region);
        let found = expected.find(SlideIndex(1), region);
        assert_eq!(found, Some((BoxIndex(3), &last)));
        assert_eq!(expected.find(SlideIndex(1), decor), None);
    }

    #[test]
    fn the_bottoms_include_repeated_edges_and_report_the_remaining_count() {
        let edge = Length::from_millipoints;
        let heights = [edge(i64::MIN), edge(i64::MIN), edge(i64::MAX)];
        let prefixes = Prefixes::new(heights.to_vec()).unwrap();
        let mut bottoms = prefixes.bottoms();
        for (index, height) in heights.into_iter().enumerate() {
            assert_eq!(bottoms.len(), heights.len().saturating_sub(index));
            assert_eq!(bottoms.next(), Some(&height));
        }
        assert_eq!(bottoms.len(), 0);
        assert_eq!(bottoms.next(), None);
    }

    #[test]
    fn prefixes_never_decrease() {
        let unit = |millipoints: i64| Length::from_millipoints(millipoints);
        let prefixes = Prefixes::new(vec![unit(10), unit(10), unit(30)]).unwrap();
        assert_eq!(prefixes.len(), 3);
        assert!(!prefixes.is_empty());
        assert_eq!(prefixes.as_slice()[2], unit(30));
        assert_eq!(
            Prefixes::new(vec![unit(10), unit(5)]),
            Err(NotMonotonic { index: 1 })
        );
        assert!(Prefixes::new(vec![]).unwrap().is_empty());
    }
}
