use super::{Code, GeometryError, Loader, Rect, geometry_rules, value};
use crate::schema::{AreaSection, LayoutSection, SlotRegion};
use sivi_core::layout_rules::{ColumnGrid, DEFAULT_COLUMNS};
use sivi_core::length::Length;

impl Loader<'_> {
    pub(super) fn slot_region(&mut self, path: &str, region: &SlotRegion) -> Option<Rect> {
        match region {
            SlotRegion::Absolute(spec) => self.region(path, spec),
            SlotRegion::Named(name) => self.area_reference(path, name),
            SlotRegion::Span { area, columns } => {
                let found = self.area_reference(&format!("{path}.area"), area)?;
                self.span(path, *columns, (found.origin.y, found.size.height))
            }
        }
    }

    fn area_reference(&mut self, path: &str, name: &str) -> Option<Rect> {
        self.identifier(path, name)?;
        if let Some(found) = self.areas.get(name) {
            return *found;
        }
        self.refuse(
            path,
            super::Fault {
                code: Code::UndefinedReference,
                message: format!("the theme has no area named `{name}`"),
                help: "declare the area under `layout.areas` or use the name of an existing area",
            },
        );
        None
    }

    pub(super) fn read_areas(&mut self, layout: &LayoutSection) {
        for (name, area) in &layout.areas {
            let found = self.named("layout.areas", name, |loader| loader.read_area(name, area));
            self.areas.insert(name.clone(), found);
        }
    }

    fn span(
        &mut self,
        path: &str,
        columns: [u32; 2],
        (y, height): (Length, Length),
    ) -> Option<Rect> {
        let found = self.grid?.region(columns, y, height);
        if found.is_none() {
            self.refuse(
                &format!("{path}.columns"),
                value(
                    String::from("the column span falls outside the grid or runs backwards"),
                    "choose columns in the grid, with the first no greater than the last",
                ),
            );
        }
        found
    }

    fn read_area(&mut self, name: &str, area: &AreaSection) -> Option<Rect> {
        let path = format!("layout.areas.{name}");
        self.identifier(&path, name)?;
        let y = self.along(&format!("{path}.y"), &area.y, self.page.height);
        let field = format!("{path}.height");
        let height = self.along(&field, &area.height, self.page.height);
        let region = self.span(&path, area.columns, (y?, height?))?;
        match geometry_rules::validate(self.page, &[region]) {
            Ok(()) | Err(GeometryError::Overlap(..)) => return Some(region),
            Err(GeometryError::Degenerate(_)) => self.refuse(
                &field,
                value(String::from("the area has no height"), super::REGION_HELP),
            ),
            Err(GeometryError::OutsidePage(_)) => {
                let edge = if region.origin.y >= self.page.height {
                    format!("{path}.y")
                } else {
                    field
                };
                self.refuse(
                    &edge,
                    super::Fault {
                        code: Code::RegionOutsidePage,
                        message: format!("the area `{name}` leaves the page"),
                        help: super::INSIDE_HELP,
                    },
                );
            }
        }
        None
    }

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
        self.grid = ColumnGrid::new(side, margin, columns, gutter);
        if self.grid.is_none() {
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
