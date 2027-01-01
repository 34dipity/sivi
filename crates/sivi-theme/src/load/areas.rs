use super::{Loader, value};
use crate::schema::LayoutSection;
use sivi_core::layout_rules::{ColumnGrid, DEFAULT_COLUMNS};
use sivi_core::length::Length;

impl Loader<'_> {
    pub(super) fn read_grid(&mut self, layout: &LayoutSection) {
        let side = self.page.width;
        let columns = layout.columns.unwrap_or(DEFAULT_COLUMNS);
        let zero = Some(Length::ZERO);
        let margin = layout
            .margin_x
            .as_deref()
            .map_or(zero, |text| self.along("layout.margin_x", text, side));
        let gutter = layout
            .gutter
            .as_deref()
            .map_or(zero, |text| self.along("layout.gutter", text, side));
        if columns == 0 {
            self.refuse(
                "layout.columns",
                value(
                    String::from("a grid needs a column"),
                    "give the grid at least one column",
                ),
            );
            return;
        }
        let (Some(margin), Some(gutter)) = (margin, gutter) else {
            return;
        };
        if ColumnGrid::new(side, margin, columns, gutter).is_none() {
            let field = if columns > 1 && gutter.is_positive() {
                "layout.gutter"
            } else if margin.is_positive() {
                "layout.margin_x"
            } else {
                "layout.columns"
            };
            self.refuse(
                field,
                value(
                    String::from("the grid leaves less than one millipoint per column"),
                    "use fewer columns, smaller margins, or narrower gutters",
                ),
            );
        }
    }
}
