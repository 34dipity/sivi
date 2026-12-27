//! Whether measured content fits the box it was given, and whether a deck's pages match its slides.
//!
//! The fit decision covers every signed length.
//! The proof for box edges uses [`BOUND`], which covers every length the adapter converts.

use crate::length::{Length, Rect, Size};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The proof for box edges admits lengths up to about a billion points either side of zero.
pub const BOUND: i64 = 1 << 40;

#[cfg(verus_keep_ghost)]
verus! {

/// Whether `measured` exceeds `limit` by at most `epsilon`, as a specification over unbounded integers.
pub open spec fn fits(measured: Length, limit: Length, epsilon: Length) -> bool {
    measured.value() - limit.value() <= epsilon.value()
}

/// Whether the difference fits in a signed length for the Verus proof.
pub open spec fn admits(measured: Length, limit: Length) -> bool {
    measured.value() - limit.value() >= i64::MIN as int
        && measured.value() - limit.value() <= i64::MAX as int
}

} // verus!

/// Whether a measured extent fits within a limit.
#[cfg_attr(verus_keep_ghost, verus_verify)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Fit {
    Fits,
    /// The measured extent exceeds the limit by more than the tolerance.
    /// `by` reports the excess up to the largest signed length.
    Overflows {
        by: Length,
    },
}

/// How a deck's page count relates to its slide count.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum PageVerdict {
    Matches,
    /// The document has this many pages more than slides, so some slide broke across pages.
    Extra(u32),
    /// The document has this many pages fewer than slides, so some slide produced no page.
    Missing(u32),
}

/// `Fits` when `measured` exceeds `limit` by at most `epsilon`.
///
/// Only the reported amount stops at `i64::MAX`.
#[must_use]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires
        admits(measured, limit),
    ensures
        (r == Fit::Fits) == fits(measured, limit, epsilon),
))]
pub const fn fit(measured: Length, limit: Length, epsilon: Length) -> Fit {
    if let Some(excess) = measured.0.checked_sub(limit.0) {
        if excess > epsilon.0 {
            Fit::Overflows { by: Length(excess) }
        } else {
            Fit::Fits
        }
    } else if measured.0 < 0 {
        Fit::Fits
    } else {
        Fit::Overflows {
            by: Length(i64::MAX),
        }
    }
}

/// How far `item` passes the edges of `room`: past the two sides together as the width, past the top and the bottom together as the height.
///
/// A distance the integers cannot hold counts as the largest one; the admitted domain never reaches it.
#[must_use]
pub fn overrun(item: Rect, room: Rect) -> Size {
    Size {
        width: past(
            (item.origin.x, item.size.width),
            (room.origin.x, room.size.width),
        ),
        height: past(
            (item.origin.y, item.size.height),
            (room.origin.y, room.size.height),
        ),
    }
}

/// How far a stretch passes both ends of `room` together, each given as its start and its extent.
fn past(item: (Length, Length), room: (Length, Length)) -> Length {
    let ends = |(start, extent): (Length, Length)| {
        let start = i128::from(start.0);
        (start, start.wrapping_add(i128::from(extent.0)))
    };
    let (start, end) = ends(item);
    let (low, high) = ends(room);
    let before = low.wrapping_sub(start).max(0);
    let after = end.wrapping_sub(high).max(0);
    Length(i64::try_from(before.wrapping_add(after)).unwrap_or(i64::MAX))
}

/// How `pages` relates to `slides`.
#[must_use]
pub const fn pages(slides: u32, pages: u32) -> PageVerdict {
    if pages > slides {
        PageVerdict::Extra(pages.saturating_sub(slides))
    } else if pages < slides {
        PageVerdict::Missing(slides.saturating_sub(pages))
    } else {
        PageVerdict::Matches
    }
}

/// The properties Kani proves for every admitted input and the tests check over the inputs they list.
#[cfg(any(test, kani))]
mod proofs {
    use super::{BOUND, Fit, PageVerdict, fit, overrun, pages};
    use crate::length::{Length, Rect};
    #[cfg(kani)]
    use crate::length::{Point, Size};

    pub(super) const fn admitted(length: Length) -> bool {
        length.millipoints() >= -BOUND && length.millipoints() <= BOUND
    }

    pub(super) fn spec_fit(measured: Length, limit: Length, epsilon: Length) {
        let verdict = fit(measured, limit, epsilon);
        let excess =
            i128::from(measured.millipoints()).wrapping_sub(i128::from(limit.millipoints()));
        assert_eq!(
            verdict == Fit::Fits,
            excess <= i128::from(epsilon.millipoints())
        );
        if let Fit::Overflows { by } = verdict {
            let amount = excess.min(i128::from(i64::MAX));
            assert_eq!(i128::from(by.millipoints()), amount);
            assert!(by > epsilon || epsilon.millipoints() == i64::MAX);
        }
    }

    pub(super) fn spec_monotone(smaller: Length, larger: Length, limit: Length, epsilon: Length) {
        if smaller <= larger && fit(larger, limit, epsilon) == Fit::Fits {
            assert_eq!(fit(smaller, limit, epsilon), Fit::Fits);
        }
    }

    /// `excess` is the distance beyond the one end the stretch passes, and the difference of the extents when it passes both.
    fn spec_past(excess: Length, item: (Length, Length), room: (Length, Length)) {
        let [end, high] = [item, room].map(|(start, extent)| start.saturating_add(extent));
        let distance = match (item.0 < room.0, end > high) {
            (false, false) => Length::ZERO,
            (true, false) => room.0.saturating_sub(item.0),
            (false, true) => end.saturating_sub(high),
            (true, true) => item.1.saturating_sub(room.1),
        };
        assert_eq!(excess, distance);
    }

    pub(super) fn spec_overrun(item: Rect, room: Rect) {
        let excess = overrun(item, room);
        let across = |rect: Rect| (rect.origin.x, rect.size.width);
        let down = |rect: Rect| (rect.origin.y, rect.size.height);
        spec_past(excess.width, across(item), across(room));
        spec_past(excess.height, down(item), down(room));
    }

    pub(super) fn spec_pages(slides: u32, count: u32) {
        let verdict = pages(slides, count);
        assert_eq!(verdict == PageVerdict::Matches, slides == count);
        match verdict {
            PageVerdict::Matches => {}
            PageVerdict::Extra(extra) => {
                assert!(count > slides);
                assert_eq!(slides.checked_add(extra), Some(count));
            }
            PageVerdict::Missing(missing) => {
                assert!(count < slides);
                assert_eq!(count.checked_add(missing), Some(slides));
            }
        }
    }

    #[cfg(kani)]
    fn any_admitted() -> Length {
        let length = Length::from_millipoints(kani::any());
        kani::assume(admitted(length));
        length
    }

    #[cfg(kani)]
    #[kani::proof]
    fn content_overflows_exactly_when_its_excess_passes_the_tolerance() {
        let measured = Length::from_millipoints(kani::any());
        let limit = Length::from_millipoints(kani::any());
        let epsilon = Length::from_millipoints(kani::any());
        kani::assume(epsilon.millipoints() >= 0);
        spec_fit(measured, limit, epsilon);
        let verdict = fit(measured, limit, epsilon);
        let wide = measured
            .millipoints()
            .checked_sub(limit.millipoints())
            .is_none();
        kani::cover!(wide && verdict == Fit::Fits);
        kani::cover!(wide && matches!(verdict, Fit::Overflows { by } if by == epsilon));
    }

    #[cfg(kani)]
    #[kani::proof]
    fn less_content_never_overflows_where_more_content_fits() {
        let smaller = Length::from_millipoints(kani::any());
        let larger = Length::from_millipoints(kani::any());
        let limit = Length::from_millipoints(kani::any());
        let epsilon = Length::from_millipoints(kani::any());
        kani::assume(epsilon.millipoints() >= 0);
        spec_monotone(smaller, larger, limit, epsilon);
        kani::cover!(smaller < larger && fit(larger, limit, epsilon) == Fit::Fits);
    }

    #[cfg(kani)]
    #[kani::proof]
    fn an_item_passes_its_room_by_the_distance_beyond_the_ends_it_passes() {
        let any_rect = || {
            let origin = Point {
                x: any_admitted(),
                y: any_admitted(),
            };
            let size = Size {
                width: any_admitted(),
                height: any_admitted(),
            };
            Rect::new(origin, size)
        };
        let (item, room) = (any_rect(), any_rect());
        spec_overrun(item, room);
        let excess = overrun(item, room);
        kani::cover!(excess == Size::default());
        kani::cover!(excess.width.is_positive());
        kani::cover!(excess.height.is_positive());
    }

    #[cfg(kani)]
    #[kani::proof]
    fn pages_match_slides_or_name_the_exact_difference() {
        let slides: u32 = kani::any();
        let count: u32 = kani::any();
        spec_pages(slides, count);
        kani::cover!(pages(slides, count) == PageVerdict::Matches);
        kani::cover!(matches!(pages(slides, count), PageVerdict::Extra(_)));
        kani::cover!(matches!(pages(slides, count), PageVerdict::Missing(_)));
    }
}

#[cfg(test)]
mod tests {
    use super::{Fit, PageVerdict, fit, overrun, pages, proofs};
    use crate::length::{EPSILON, Length, Point, Rect, Size};

    const SAMPLES: [i64; 9] = [
        -super::BOUND,
        -1_000_000,
        -1,
        0,
        1,
        10,
        11,
        1_000_000,
        super::BOUND,
    ];

    #[test]
    fn every_sample_meets_the_fit_specification() {
        for measured in SAMPLES {
            for limit in SAMPLES {
                for epsilon in [0, 10, 1_000] {
                    let (measured, limit, epsilon) = (
                        Length::from_millipoints(measured),
                        Length::from_millipoints(limit),
                        Length::from_millipoints(epsilon),
                    );
                    assert!(proofs::admitted(measured));
                    proofs::spec_fit(measured, limit, epsilon);
                    for other in SAMPLES {
                        proofs::spec_monotone(
                            measured,
                            Length::from_millipoints(other),
                            limit,
                            epsilon,
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_fit_specification_includes_signed_limits() {
        let lengths = [i64::MIN, i64::MIN + 1, -1, 0, 1, i64::MAX - 1, i64::MAX]
            .map(Length::from_millipoints);
        for limit in lengths {
            for tolerance in [0, 1, 10, i64::MAX - 1, i64::MAX] {
                let epsilon = Length::from_millipoints(tolerance);
                for measured in lengths {
                    proofs::spec_fit(measured, limit, epsilon);
                    for larger in lengths {
                        proofs::spec_monotone(measured, larger, limit, epsilon);
                    }
                }
            }
        }
    }

    #[test]
    fn clamp_the_distance_only_after_comparing_wide_endpoints() {
        let square = |start: i64| {
            let pos = Length::from_millipoints(start);
            let side = Length::from_millipoints(100);
            Rect::new(
                Point { x: pos, y: pos },
                Size {
                    width: side,
                    height: side,
                },
            )
        };
        let edge = square(i64::MAX - 100);
        let beyond = square(i64::MAX - 50);
        assert_eq!(overrun(beyond, edge).width.millipoints(), 50);
        assert_eq!(overrun(beyond, edge).height.millipoints(), 50);
        assert_eq!(overrun(edge, beyond).width.millipoints(), 50);
        let far = square(i64::MIN);
        assert_eq!(overrun(beyond, far).width.millipoints(), i64::MAX);
    }

    #[test]
    fn an_item_passes_each_edge_of_its_room_by_the_distance_beyond_it() {
        let rect = |x: i64, y: i64, width: i64, height: i64| {
            let unit = Length::from_millipoints;
            let origin = Point {
                x: unit(x),
                y: unit(y),
            };
            let size = Size {
                width: unit(width),
                height: unit(height),
            };
            Rect::new(origin, size)
        };
        let room = rect(100, 200, 50, 80);
        let past = |item: Rect| {
            proofs::spec_overrun(item, room);
            let size = overrun(item, room);
            (size.width.millipoints(), size.height.millipoints())
        };
        assert_eq!(past(room), (0, 0));
        assert_eq!(past(rect(110, 210, 10, 10)), (0, 0));
        assert_eq!(past(rect(93, 200, 50, 80)), (7, 0));
        assert_eq!(past(rect(103, 200, 50, 80)), (3, 0));
        assert_eq!(past(rect(100, 196, 50, 90)), (0, 10));
        assert_eq!(past(rect(90, 190, 70, 101)), (20, 21));
        let vast = rect(i64::MIN, 0, i64::MAX, i64::MAX);
        assert_eq!(overrun(vast, room).width.millipoints(), i64::MAX);
    }

    #[test]
    fn every_sample_meets_the_page_specification() {
        for slides in [0, 1, 2, 40, u32::MAX] {
            for count in [0, 1, 2, 41, u32::MAX] {
                proofs::spec_pages(slides, count);
            }
        }
    }

    #[test]
    fn an_excess_past_the_tolerance_overflows_by_the_full_excess() {
        let limit = Length::from_points(340).unwrap();
        let required = Length::from_points(392).unwrap();
        assert_eq!(
            fit(required, limit, EPSILON),
            Fit::Overflows {
                by: Length::from_points(52).unwrap()
            }
        );
        assert_eq!(fit(limit, limit, EPSILON), Fit::Fits);
        assert_eq!(
            fit(limit.checked_add(EPSILON).unwrap(), limit, EPSILON),
            Fit::Fits
        );
        assert_eq!(
            fit(
                limit.checked_add(Length::from_millipoints(11)).unwrap(),
                limit,
                EPSILON
            ),
            Fit::Overflows {
                by: Length::from_millipoints(11)
            }
        );
        assert_eq!(pages(3, 3), PageVerdict::Matches);
        assert_eq!(pages(3, 5), PageVerdict::Extra(2));
        assert_eq!(pages(3, 1), PageVerdict::Missing(2));
    }

    #[test]
    fn a_difference_below_the_smallest_length_fits() {
        let largest = Length::from_millipoints(i64::MAX);
        let smallest = Length::from_millipoints(i64::MIN);
        let above_zero = Length::from_millipoints(1);
        assert_eq!(fit(smallest, above_zero, EPSILON), Fit::Fits);
        assert_eq!(fit(smallest, largest, Length::ZERO), Fit::Fits);
        assert_eq!(fit(smallest, Length::ZERO, EPSILON), Fit::Fits);
    }

    #[test]
    fn an_excess_above_the_largest_length_exceeds_every_tolerance() {
        let largest = Length::from_millipoints(i64::MAX);
        let smallest = Length::from_millipoints(i64::MIN);
        let below_zero = Length::from_millipoints(-1);
        let over = Fit::Overflows { by: largest };
        assert_eq!(fit(largest, below_zero, EPSILON), over);
        assert_eq!(fit(largest, below_zero, largest), over);
        assert_eq!(fit(Length::ZERO, smallest, largest), over);
        assert_eq!(fit(below_zero, smallest, largest), Fit::Fits);
        assert_eq!(fit(largest, Length::ZERO, largest), Fit::Fits);
        assert_eq!(
            fit(largest, Length::ZERO, EPSILON),
            Fit::Overflows { by: largest }
        );
    }

    #[test]
    fn rejects_an_excess_twice_the_tolerance() {
        let limit = Length::from_millipoints(100_000);
        let measured = Length::from_millipoints(100_020);
        assert_eq!(
            fit(measured, limit, EPSILON),
            Fit::Overflows {
                by: Length::from_millipoints(20)
            }
        );
    }
}
