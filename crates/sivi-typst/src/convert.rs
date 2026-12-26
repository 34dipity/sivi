//! The one place a Typst floating-point length becomes a core millipoint length.

use sivi_core::length::{Length, Point, Rect};
use std::fmt;
use typst::layout::{Abs, Point as TypstPoint, Rect as TypstRect};

/// The largest magnitude in points the core represents, far beyond any page.
pub const MAX_POINTS: f64 = 1_000_000_000.0;

const MILLIPOINTS_PER_POINT_F64: f64 = 1000.0;

/// A length that is not finite or lies beyond [`MAX_POINTS`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unrepresentable {
    pub points: f64,
}

impl fmt::Display for Unrepresentable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "the length {}pt cannot be represented",
            self.points
        )
    }
}

impl std::error::Error for Unrepresentable {}

/// `abs` rounded to the nearest millipoint.
///
/// # Errors
///
/// Returns the offending value when it is not finite or lies beyond [`MAX_POINTS`].
pub fn length(abs: Abs) -> Result<Length, Unrepresentable> {
    let points = abs.to_pt();
    if !points.is_finite() || points.abs() > MAX_POINTS {
        return Err(Unrepresentable { points });
    }
    let millipoints = (points * MILLIPOINTS_PER_POINT_F64).round();
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "the value is finite and within MAX_POINTS, so it fits an i64 exactly after rounding"
    )]
    let whole = millipoints as i64;
    Ok(Length::from_millipoints(whole))
}

/// `point` with both coordinates rounded to millipoints.
///
/// # Errors
///
/// Returns the first coordinate that cannot be represented.
pub fn point(point: TypstPoint) -> Result<Point, Unrepresentable> {
    Ok(Point {
        x: length(point.x)?,
        y: length(point.y)?,
    })
}

/// `rect` as an origin and a size, rounded to millipoints.
///
/// # Errors
///
/// Returns the first coordinate that cannot be represented.
pub fn rect(rect: TypstRect) -> Result<Rect, Unrepresentable> {
    Ok(Rect::between(point(rect.min)?, point(rect.max)?))
}

#[cfg(test)]
mod tests {
    use super::{MAX_POINTS, MILLIPOINTS_PER_POINT_F64, length, rect};
    use sivi_core::fit_rules::{Fit, fit};
    use sivi_core::length::{EPSILON, Length, MILLIPOINTS_PER_POINT};
    use typst::layout::{Abs, Point, Rect};

    #[test]
    fn the_float_scale_matches_the_core_scale() {
        assert_eq!(
            f64::from(u32::try_from(MILLIPOINTS_PER_POINT).unwrap()),
            MILLIPOINTS_PER_POINT_F64
        );
    }

    #[test]
    fn lengths_round_to_the_nearest_millipoint() {
        assert_eq!(
            length(Abs::pt(151.118_4)).unwrap(),
            Length::from_millipoints(151_118)
        );
        assert_eq!(
            length(Abs::pt(-0.0105)).unwrap(),
            Length::from_millipoints(-11)
        );
        assert_eq!(length(Abs::zero()).unwrap(), Length::ZERO);
        length(Abs::inf()).unwrap_err();
        length(Abs::pt(f64::INFINITY)).unwrap_err();
        length(Abs::pt(MAX_POINTS * 2.0)).unwrap_err();
    }

    #[test]
    fn the_endpoints_and_their_inner_neighbors_are_representable() {
        let bound = Length::from_points(1_000_000_000).unwrap();
        let inner = MAX_POINTS.next_down();
        let outer = MAX_POINTS.next_up();
        for points in [inner, MAX_POINTS] {
            assert_eq!(length(Abs::pt(points)), Ok(bound));
            assert_eq!(
                length(Abs::pt(-points)),
                Ok(Length::ZERO.checked_sub(bound).unwrap())
            );
        }
        for points in [outer, -outer, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(length(Abs::pt(points)).unwrap_err().points, points);
        }
    }

    #[test]
    fn half_millipoints_round_away_from_zero() {
        let half = 0.000_5_f64;
        for (points, expected) in [(half.next_down(), 0), (half, 1), (half.next_up(), 1)] {
            assert_eq!(
                length(Abs::pt(points)),
                Ok(Length::from_millipoints(expected))
            );
            assert_eq!(
                length(Abs::pt(-points)),
                Ok(Length::from_millipoints(-expected))
            );
        }
    }

    #[test]
    fn the_fit_changes_when_rounding_pushes_the_excess_past_the_tolerance() {
        let threshold = MAX_POINTS - 0.010_5;
        let overflow = Fit::Overflows {
            by: Length::from_millipoints(11),
        };
        let converted = |points| length(Abs::pt(points)).unwrap();
        for (limit, expected) in [
            (threshold.next_down(), overflow),
            (threshold, Fit::Fits),
            (threshold.next_up(), Fit::Fits),
        ] {
            assert_eq!(
                fit(converted(MAX_POINTS), converted(limit), EPSILON),
                expected
            );
            assert_eq!(
                fit(converted(-limit), converted(-MAX_POINTS), EPSILON),
                expected
            );
        }
        let measured = converted(0.010_5);
        let half = 0.000_5_f64;
        assert_eq!(
            fit(measured, converted(half.next_down()), EPSILON),
            overflow
        );
        assert_eq!(fit(measured, converted(half), EPSILON), Fit::Fits);
    }

    #[test]
    fn rects_become_an_origin_and_a_size() {
        let converted = rect(Rect::new(
            Point::new(Abs::pt(10.0), Abs::pt(20.0)),
            Point::new(Abs::pt(40.0), Abs::pt(25.5)),
        ))
        .unwrap();
        assert_eq!(converted.origin.x, Length::from_points(10).unwrap());
        assert_eq!(converted.size.width, Length::from_points(30).unwrap());
        assert_eq!(converted.size.height, Length::from_millipoints(5_500));
    }
}
