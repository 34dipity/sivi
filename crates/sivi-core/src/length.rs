//! Lengths on the page as whole millipoints, so every comparison is exact on every host.

use core::fmt;

/// How many millipoints make one typographic point.
pub const MILLIPOINTS_PER_POINT: i64 = 1000;

/// The tolerance within which two lengths count as equal: one hundredth of a point.
pub const EPSILON: Length = Length::from_millipoints(10);

const DECIMALS: usize = 3;

/// A signed length in millipoints.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct Length(pub i64);

impl Length {
    pub const ZERO: Self = Self(0);

    /// The length of `millipoints` thousandths of a point.
    #[must_use]
    pub const fn from_millipoints(millipoints: i64) -> Self {
        Self(millipoints)
    }

    /// The length of `points` whole points, or `None` when it overflows.
    #[must_use]
    pub const fn from_points(points: i64) -> Option<Self> {
        match points.checked_mul(MILLIPOINTS_PER_POINT) {
            Some(millipoints) => Some(Self(millipoints)),
            None => None,
        }
    }

    #[must_use]
    pub const fn millipoints(self) -> i64 {
        self.0
    }

    #[must_use]
    pub const fn is_positive(self) -> bool {
        self.0 > 0
    }

    #[must_use]
    pub const fn checked_add(self, other: Self) -> Option<Self> {
        match self.0.checked_add(other.0) {
            Some(sum) => Some(Self(sum)),
            None => None,
        }
    }

    #[must_use]
    pub const fn checked_sub(self, other: Self) -> Option<Self> {
        match self.0.checked_sub(other.0) {
            Some(difference) => Some(Self(difference)),
            None => None,
        }
    }

    /// `self + other`, clamped at the representable extremes.
    #[must_use]
    pub const fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// `self - other`, clamped at the representable extremes.
    #[must_use]
    pub const fn saturating_sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }

    #[must_use]
    pub const fn max(self, other: Self) -> Self {
        if self.0 >= other.0 { self } else { other }
    }

    #[must_use]
    pub const fn min(self, other: Self) -> Self {
        if self.0 <= other.0 { self } else { other }
    }
}

impl fmt::Display for Length {
    /// Typst uses three decimal places, as in `-0.010pt`.
    /// Diagnostics request the alternate form (`-0.01pt`) to omit trailing fractional zeros.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let magnitude = self.0.unsigned_abs();
        let per_point = MILLIPOINTS_PER_POINT.unsigned_abs();
        let (whole, mut fraction) = match (
            magnitude.checked_div(per_point),
            magnitude.checked_rem(per_point),
        ) {
            (Some(whole), Some(fraction)) => (whole, fraction),
            (None, _) | (_, None) => (0, 0),
        };
        let mut digits = DECIMALS;
        if formatter.alternate() {
            const RADIX: u64 = 10;
            if fraction == 0 {
                return write!(formatter, "{sign}{whole}pt");
            }
            for _ in 1..DECIMALS {
                if !fraction.is_multiple_of(RADIX) {
                    break;
                }
                fraction /= RADIX;
                digits = digits.saturating_sub(1);
            }
        }
        write!(formatter, "{sign}{whole}.{fraction:0digits$}pt")
    }
}

/// A position on a page, from its top-left corner.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Point {
    pub x: Length,
    pub y: Length,
}

/// The extent of a box.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Size {
    pub width: Length,
    pub height: Length,
}

/// An axis-aligned box on a page.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

impl Rect {
    /// The box from `origin` with `size`.
    #[must_use]
    pub const fn new(origin: Point, size: Size) -> Self {
        Self { origin, size }
    }

    /// The box from its least corner to its greatest corner.
    #[must_use]
    pub const fn between(least: Point, greatest: Point) -> Self {
        let size = Size {
            width: greatest.x.saturating_sub(least.x),
            height: greatest.y.saturating_sub(least.y),
        };
        Self::new(least, size)
    }

    /// The right edge, or `None` when it overflows.
    #[must_use]
    pub const fn right(self) -> Option<Length> {
        self.origin.x.checked_add(self.size.width)
    }

    /// The bottom edge, or `None` when it overflows.
    #[must_use]
    pub const fn bottom(self) -> Option<Length> {
        self.origin.y.checked_add(self.size.height)
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use super::{EPSILON, Length, MILLIPOINTS_PER_POINT, Point, Rect, Size};
    use alloc::format;

    #[test]
    fn the_short_form_preserves_every_fraction_of_a_point() {
        for value in -MILLIPOINTS_PER_POINT..=MILLIPOINTS_PER_POINT {
            let length = Length(value);
            let fixed = format!("{length}");
            let number = fixed
                .strip_suffix("pt")
                .unwrap()
                .trim_end_matches('0')
                .trim_end_matches('.');
            assert_eq!(format!("{length:#}"), format!("{number}pt"));
        }
    }

    #[test]
    fn diagnostics_drop_only_trailing_fractional_zeros() {
        for (millipoints, short, typst) in [
            (0, "0pt", "0.000pt"),
            (1, "0.001pt", "0.001pt"),
            (-1, "-0.001pt", "-0.001pt"),
            (-10, "-0.01pt", "-0.010pt"),
            (100, "0.1pt", "0.100pt"),
            (999, "0.999pt", "0.999pt"),
            (1_010, "1.01pt", "1.010pt"),
            (-1_100, "-1.1pt", "-1.100pt"),
            (12_000, "12pt", "12.000pt"),
            (-12_000, "-12pt", "-12.000pt"),
            (
                i64::MIN,
                "-9223372036854775.808pt",
                "-9223372036854775.808pt",
            ),
            (i64::MAX, "9223372036854775.807pt", "9223372036854775.807pt"),
        ] {
            let length = Length::from_millipoints(millipoints);
            assert_eq!(format!("{length:#}"), short);
            assert_eq!(format!("{length}"), typst);
        }
    }

    #[test]
    fn lengths_display_as_points_with_three_decimals() {
        assert_eq!(
            format!("{}", Length::from_millipoints(151_118)),
            "151.118pt"
        );
        assert_eq!(format!("{}", Length::from_millipoints(-10)), "-0.010pt");
        assert_eq!(format!("{}", Length::ZERO), "0.000pt");
        assert_eq!(format!("{EPSILON}"), "0.010pt");
        assert_eq!(
            Length::from_points(2).unwrap().millipoints(),
            2 * MILLIPOINTS_PER_POINT
        );
        assert_eq!(Length::from_points(i64::MAX), None);
    }

    #[test]
    fn arithmetic_is_checked() {
        let max = Length::from_millipoints(i64::MAX);
        assert_eq!(max.checked_add(EPSILON), None);
        assert_eq!(
            Length::ZERO.checked_sub(EPSILON),
            Some(Length::from_millipoints(-10))
        );
        assert_eq!(
            Length::from_millipoints(i64::MIN)
                .saturating_sub(EPSILON)
                .millipoints(),
            i64::MIN
        );
        assert_eq!(EPSILON.max(Length::ZERO), EPSILON);
        assert_eq!(EPSILON.min(Length::ZERO), Length::ZERO);
        assert!(EPSILON.is_positive());
        assert!(!Length::ZERO.is_positive());
    }

    #[test]
    fn a_box_spans_its_two_corners_and_knows_its_far_edges() {
        let at = |x: i64, y: i64| Point {
            x: Length(x),
            y: Length(y),
        };
        let size = Size {
            width: Length(30),
            height: Length(40),
        };
        let spanned = Rect::between(at(10, 20), at(40, 60));
        assert_eq!(spanned, Rect::new(at(10, 20), size));
        assert_eq!(spanned.right(), Some(Length(40)));
        assert_eq!(spanned.bottom(), Some(Length(60)));
        assert_eq!(Rect::new(at(i64::MAX, 0), size).right(), None);
        assert_eq!(Rect::new(at(0, i64::MAX), size).bottom(), None);
    }
}
