//! What the Typst adapter reports back about a compiled deck, as values the report rules decide on.

use crate::fit_rules::overrun;
use crate::length::{Length, Rect};
use crate::protocol::{BoxIndex, RegionIndex, SlideIndex};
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
    /// The backdrops the emitter placed behind the content, which no measurement covers.
    pub backdrops: Vec<ExpectedBackdrop>,
}

/// One backdrop the emitter placed without a marker: an image behind the content, whose items the report leaves alone.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct ExpectedBackdrop {
    pub slide: SlideIndex,
    /// The box of the backdrop on its page, which clips everything the backdrop draws.
    pub bounds: Rect,
}

/// What a placed box holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Held {
    /// The content bound to a region of the slide.
    Region(RegionIndex),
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

/// One bound region the emitter placed, with the box it may fill.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct ExpectedRegion {
    pub slide: SlideIndex,
    pub region: RegionIndex,
    /// The box of the region on its page.
    pub bounds: Rect,
    /// How many split points the content has, which is how many prefixes the marker carries.
    pub split_points: u32,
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
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct RegionMeasure {
    pub slide: SlideIndex,
    pub region: RegionIndex,
    /// The height the content needs at the region's width.
    pub required: Length,
    /// The cumulative heights after each split point, for the split suggestion.
    pub prefixes: Prefixes,
    /// The natural widths of the parts that never wrap, such as code lines, with the index of each part.
    pub natural_widths: Vec<(u32, Length)>,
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

/// A laid-out item with its box in page coordinates.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Leaf {
    pub page: PageNumber,
    /// The innermost box around the item, or nothing when no box holds it.
    pub owner: Option<BoxIndex>,
    pub kind: ItemKind,
    /// The box around the ink, or the part of it that the clips show.
    pub bounds: Rect,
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
    /// How far the item passes the two sides of `room` together, once a shape has passed each by `bleed`.
    #[must_use]
    pub const fn overrun(&self, room: Rect, bleed: Length) -> Length {
        let free = match self.kind {
            ItemKind::Shape => bleed,
            ItemKind::Text | ItemKind::Image => Length::ZERO,
        };
        let mut widened = room;
        widened.origin.x = room.origin.x.saturating_sub(free);
        widened.size.width = room.size.width.saturating_add(free).saturating_add(free);
        overrun(self.extent, widened).width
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
    use super::{NotMonotonic, Prefixes};
    use crate::length::Length;
    use alloc::vec;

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
