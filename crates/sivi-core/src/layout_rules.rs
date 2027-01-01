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
    fn rejects_a_grid_that_leaves_one_column_empty() {
        assert!(ColumnGrid::new(Length(10), Length(2), 3, Length(2)).is_none());
    }
}
