//! Horizontal positions on a grid of columns with equal gutters.

use crate::length::{Length, Point, Rect, Size};

/// Number of columns when a theme leaves the count unspecified.
pub const DEFAULT_COLUMNS: u32 = 12;

/// The first columns receive any spare millipoints, one per column.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ColumnGrid {
    columns: u32,
    margin_x: Length,
    gutter: Length,
    narrow: i64,
    wider: i64,
}

impl ColumnGrid {
    /// Fits positive column widths between two equal margins and nonnegative gutters.
    #[must_use]
    pub fn new(width: Length, margin_x: Length, columns: u32, gutter: Length) -> Option<Self> {
        if margin_x < Length::ZERO || gutter < Length::ZERO {
            return None;
        }
        let gaps = gutter.0.checked_mul(i64::from(columns.checked_sub(1)?))?;
        let margins = margin_x.0.checked_mul(2)?;
        let room = width.0.checked_sub(margins)?.checked_sub(gaps)?;
        let narrow = room.checked_div(i64::from(columns))?;
        let wider = room.checked_rem(i64::from(columns))?;
        (narrow > 0).then_some(Self {
            columns,
            margin_x,
            gutter,
            narrow,
            wider,
        })
    }

    fn edge(&self, columns: i64, gaps: i64) -> Option<Length> {
        let extra = self.wider.min(columns);
        let occupied = self.narrow.checked_mul(columns)?.checked_add(extra)?;
        self.margin_x
            .checked_add(Length(occupied))?
            .checked_add(Length(self.gutter.0.checked_mul(gaps)?))
    }

    /// A span includes its first and last columns, numbered from one.
    #[must_use]
    pub fn region(&self, [first, last]: [u32; 2], y: Length, height: Length) -> Option<Rect> {
        if first > last || last > self.columns {
            return None;
        }
        let before = i64::from(first.checked_sub(1)?);
        let x = self.edge(before, before)?;
        let right = self.edge(i64::from(last), i64::from(last.checked_sub(1)?))?;
        let width = right.checked_sub(x)?;
        Some(Rect::new(Point { x, y }, Size { width, height }))
    }
}

#[cfg(kani)]
#[kani::proof]
fn adjacent_columns_keep_the_gutter() {
    let width = Length(i64::from(kani::any::<u16>()));
    let margin = Length(i64::from(kani::any::<u8>()));
    let gap = Length(i64::from(kani::any::<u8>()));
    let n = DEFAULT_COLUMNS;
    let i = u32::from(kani::any::<u8>());
    kani::assume(i > 0 && i < n);
    let result = ColumnGrid::new(width, margin, n, gap);
    let needed = 2 * margin.0 + (i64::from(n) - 1) * gap.0 + i64::from(n);
    assert_eq!(result.is_some(), width.0 >= needed);
    kani::cover!(result.is_some());
    kani::cover!(result.is_none());
    if let Some(grid) = result {
        let area = grid.region([1, n], Length::ZERO, width).unwrap();
        assert_eq!(area.origin.x, margin);
        assert_eq!(area.right(), width.checked_sub(margin));
        let cell = |pair| grid.region(pair, margin, gap).unwrap();
        let left = cell([i, i]);
        let right = cell([i + 1, i + 1]);
        let both = cell([i, i + 1]);
        assert_eq!(left.right().unwrap().checked_add(gap), Some(right.origin.x));
        assert_eq!(both.origin.x, left.origin.x);
        assert_eq!(both.right(), right.right());
        assert!(right.size.width.is_positive());
        assert!((0..=1).contains(&(left.size.width.0 - right.size.width.0)));
        kani::cover!(left.size.width > right.size.width);
    }
}

#[cfg(test)]
mod tests {
    use super::{ColumnGrid, Length};

    #[test]
    fn spans_match_a_row_filled_one_column_at_a_time() {
        use alloc::vec::Vec;
        for count in 1_u32..=17 {
            for room in count..=64 {
                let gutter = 2_u32;
                let margin = 3_u32;
                let gaps = count.strict_sub(1).strict_mul(gutter);
                let width = room.strict_add(gaps).strict_add(margin.strict_mul(2));
                let grid = ColumnGrid::new(
                    Length(i64::from(width)),
                    Length(i64::from(margin)),
                    count,
                    Length(i64::from(gutter)),
                )
                .unwrap();
                let mut available = room;
                let mut cursor = margin;
                let mut starts = Vec::new();
                for last in 1..=count {
                    starts.push(cursor);
                    let left = count.strict_sub(last).strict_add(1);
                    let take = available.div_ceil(left);
                    available = available.strict_sub(take);
                    cursor = cursor.strict_add(take);
                    for (offset, start) in starts.iter().enumerate() {
                        let first = u32::try_from(offset).unwrap().strict_add(1);
                        let rect = grid.region([first, last], Length(5), Length(7)).unwrap();
                        assert_eq!(rect.origin.x, Length(i64::from(*start)));
                        assert_eq!(rect.right(), Some(Length(i64::from(cursor))));
                        assert_eq!((rect.origin.y, rect.size.height), (Length(5), Length(7)));
                    }
                    cursor = cursor.strict_add(gutter);
                }
                assert_eq!(cursor.strict_sub(gutter).strict_add(margin), width);
                assert_eq!(available, 0);
            }
        }
    }

    #[test]
    fn the_largest_margin_gap_and_column_count_do_not_wrap() {
        let width = Length(i64::MAX);
        let zero = Length::ZERO;
        let margin = Length(i64::MAX.strict_div(2));
        let grid = ColumnGrid::new(width, margin, 1, width).unwrap();
        let cell = grid.region([1, 1], zero, width).unwrap();
        assert_eq!(cell.origin.x, margin);
        assert_eq!(cell.size.width, Length(1));
        let limit = u32::MAX;
        let row = ColumnGrid::new(width, zero, limit, Length(1)).unwrap();
        assert_eq!(
            row.region([limit, limit], zero, width).unwrap().right(),
            Some(width)
        );
        assert_eq!(
            row.region([1, limit], zero, width).unwrap().size.width,
            width
        );
        for (inset, count, gutter) in [
            (width, 1, zero),
            (zero, 3, margin),
            (zero, 3, width),
            (zero, limit, width),
            (zero, 0, zero),
            (Length(-1), 2, zero),
            (zero, 1, Length(-1)),
        ] {
            assert!(ColumnGrid::new(width, inset, count, gutter).is_none());
        }
    }

    #[test]
    fn rejects_column_bounds_outside_the_row_and_backwards_spans() {
        assert_eq!(super::DEFAULT_COLUMNS, 12);
        let grid = ColumnGrid::new(Length(3), Length::ZERO, 3, Length::ZERO).unwrap();
        for pair in [
            [0, 0],
            [0, 1],
            [1, 4],
            [2, 1],
            [3, 2],
            [4, 4],
            [3, u32::MAX],
        ] {
            assert_eq!(grid.region(pair, Length(8), Length(9)), None);
        }
        assert_eq!(
            grid.region([1, 3], Length(8), Length(9))
                .unwrap()
                .size
                .width,
            Length(3)
        );
    }

    #[test]
    fn rejects_a_grid_that_leaves_one_column_empty() {
        assert!(ColumnGrid::new(Length(10), Length(2), 3, Length(2)).is_none());
    }
}
