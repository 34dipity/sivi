//! The marker protocol between the emitted Typst source and the adapter that reads the layout back.
//!
//! The emitter writes one slide marker per slide and one measurement marker per bound region.
//! The adapter queries each label and reads the dictionary the marker carries.
//! The emitter also labels every box it places, and the adapter finds the frame of each box under that label.
//! Both sides spell every label and key through this module, so neither can drift alone.

use alloc::string::String;
use core::fmt;

/// The position of a slide in its deck, counted from zero.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct SlideIndex(pub u32);

/// The position of a bound region in its slide, counted from zero.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct RegionIndex(pub u32);

/// The position of a placed box among all the boxes of the deck, counted from zero.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct BoxIndex(pub usize);

/// The label of a slide marker, `sivi-slide-<slide>`.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct SlideLabel(String);

/// The label of a measurement marker, `sivi-m-<slide>-<region>`.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct MeasureLabel(String);

/// The label of a placed box, `sivi-b-<index>`.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct BoxLabel(String);

const SLIDE_PREFIX: &str = "sivi-slide-";
const MEASURE_PREFIX: &str = "sivi-m-";
pub(crate) const BOX_PREFIX: &str = "sivi-b-";

/// The key of the slide index in a slide marker's dictionary.
pub const SLIDE_KEY: &str = "slide";

/// The key of the required height in a measurement marker's dictionary.
pub const REQUIRED_KEY: &str = "required";

/// The key of the cumulative heights after each split point in a measurement marker's dictionary.
pub const PREFIXES_KEY: &str = "prefixes";

/// A region lists a code marker or `none` for each part under this key.
/// A code marker lists the widths of its lines under the same key.
pub const WIDTHS_KEY: &str = "widths";

impl SlideLabel {
    #[must_use]
    pub fn new(slide: SlideIndex) -> Self {
        Self(alloc::format!("{SLIDE_PREFIX}{}", slide.0))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl MeasureLabel {
    #[must_use]
    pub fn new(slide: SlideIndex, region: RegionIndex) -> Self {
        Self(alloc::format!("{MEASURE_PREFIX}{}-{}", slide.0, region.0))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl BoxIndex {
    /// The box that `label` names, or nothing when it labels a marker.
    #[must_use]
    pub fn named(label: &str) -> Option<Self> {
        let position = label.strip_prefix(BOX_PREFIX)?.parse();
        position.map_or(None, |index| Some(Self(index)))
    }
}

impl BoxLabel {
    #[must_use]
    pub fn new(index: BoxIndex) -> Self {
        Self(alloc::format!("{BOX_PREFIX}{}", index.0))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BoxLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Display for SlideLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Display for MeasureLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{BoxIndex, BoxLabel, MeasureLabel, RegionIndex, SlideIndex, SlideLabel};

    #[test]
    fn labels_spell_their_indices() {
        assert_eq!(SlideLabel::new(SlideIndex(7)).as_str(), "sivi-slide-7");
        assert_eq!(
            MeasureLabel::new(SlideIndex(7), RegionIndex(2)).as_str(),
            "sivi-m-7-2"
        );
        assert_eq!(
            alloc::format!("{}", SlideLabel::new(SlideIndex(0))),
            "sivi-slide-0"
        );
        assert_eq!(
            alloc::format!("{}", MeasureLabel::new(SlideIndex(0), RegionIndex(0))),
            "sivi-m-0-0"
        );
    }

    #[test]
    fn the_label_of_a_box_names_it_and_the_label_of_a_marker_names_none() {
        let label = BoxLabel::new(BoxIndex(12));
        assert_eq!(label.as_str(), "sivi-b-12");
        assert_eq!(BoxIndex::named(label.as_str()), Some(BoxIndex(12)));
        let marker = MeasureLabel::new(SlideIndex(1), RegionIndex(2));
        assert_eq!(BoxIndex::named(marker.as_str()), None);
        assert_eq!(BoxIndex::named("sivi-b-"), None);
        assert_eq!(BoxIndex::named("sivi-b-1-2"), None);
    }
}
