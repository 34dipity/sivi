//! Walking the laid-out frames of every page into leaf boxes in page coordinates, and finding the frame of each labelled box and the glyphs no font had.
//!
//! A group that clips its frame shows only what lies inside its clip, so every box under it is cut to the clip's box:
//! an image that covers a box reaches past it as an item, and reads back as the box it shows through.

use crate::convert;
use crate::introspect::ReadBackError;
use sivi_core::length::{Rect, Size};
use sivi_core::measure::{ItemKind, Leaf, MissingGlyph, PageNumber, Paint, PlacedBox, Tint};
use sivi_core::protocol::{BoxIndex, BoxLabel};
use sivi_core::theme::Color;
use std::collections::BTreeMap;
use typst::foundations::Label;
use typst::layout::{
    Frame, FrameItem, GroupItem, Point as TypstPoint, Rect as TypstRect, Transform,
};
use typst::text::TextItem;
use typst::visualize::{Color as TypstColor, FixedStroke, Paint as TypstPaint, ProcessColor};
use typst_layout::PagedDocument;

const NOTDEF_GLYPH: u16 = 0;

/// Where a walk stands: the transform to the page, the box in page coordinates that the enclosing groups show, and the innermost labelled box.
#[derive(Clone, Copy, Default)]
struct Place {
    transform: Transform,
    clip: Option<TypstRect>,
    owner: Option<BoxIndex>,
}

/// What a walk over the pages found.
#[derive(Debug, Default)]
pub struct Found {
    pub leaves: Vec<Leaf>,
    pub missing: Vec<MissingGlyph>,
    pub boxes: BTreeMap<BoxIndex, PlacedBox>,
}

impl Found {
    /// The box that the label of `group` names, after recording its frame, which lands on the page through `transform`.
    fn enter(
        &mut self,
        group: &GroupItem,
        transform: Transform,
        page: PageNumber,
    ) -> Result<Option<BoxIndex>, ReadBackError> {
        let named = |label: Label| BoxIndex::named(&label.resolve());
        let Some(index) = group.label.and_then(named) else {
            return Ok(None);
        };
        let whole = TypstRect::from_pos_size(TypstPoint::zero(), group.frame.size());
        let uncut = Place {
            transform,
            ..Place::default()
        };
        let frame = bounds(whole, uncut, page)?;
        match self.boxes.insert(index, PlacedBox { page, frame }) {
            None => Ok(Some(index)),
            Some(_) => Err(ReadBackError::DuplicateMarker {
                label: BoxLabel::new(index).to_string(),
            }),
        }
    }
}

/// Every text, shape, and image box of every page in page coordinates, every character shown with the missing glyph, and the frame of every labelled box.
///
/// # Errors
///
/// Returns an error when two frames carry the label of one box, or when a page count, a box, or a paint cannot be represented by the core.
pub fn read(document: &PagedDocument) -> Result<Found, ReadBackError> {
    let mut found = Found::default();
    for (index, page) in document.pages().iter().enumerate() {
        let number = u32::try_from(index.saturating_add(1)).map_err(|_overflow| {
            ReadBackError::TooManyPages {
                pages: document.pages().len(),
            }
        })?;
        walk(
            &page.frame,
            Place::default(),
            PageNumber(number),
            &mut found,
        )?;
    }
    Ok(found)
}

/// The box `local` lands in on the page under `transform`, as its least and greatest corners.
fn on_page(local: TypstRect, transform: Transform) -> TypstRect {
    let corners = [
        TypstPoint::new(local.min.x, local.min.y),
        TypstPoint::new(local.max.x, local.min.y),
        TypstPoint::new(local.min.x, local.max.y),
        TypstPoint::new(local.max.x, local.max.y),
    ]
    .map(|corner| corner.transform(transform));
    let min = corners
        .iter()
        .fold(corners[0], |low, corner| low.min(*corner));
    let max = corners
        .iter()
        .fold(corners[0], |high, corner| high.max(*corner));
    TypstRect::new(min, max)
}

/// The part of `shown` inside `clip`, or an empty box at the clip's near corner when nothing of it shows.
fn clipped(shown: TypstRect, clip: Option<TypstRect>) -> TypstRect {
    let Some(clip) = clip else {
        return shown;
    };
    let min = shown.min.max(clip.min);
    let max = shown.max.min(clip.max).max(min);
    TypstRect::new(min, max)
}

fn bounds(local: TypstRect, place: Place, page: PageNumber) -> Result<Rect, ReadBackError> {
    let shown = clipped(on_page(local, place.transform), place.clip);
    let unrepresentable = |error: convert::Unrepresentable| ReadBackError::UnrepresentableItem {
        page,
        points: error.points,
    };
    let origin = convert::point(shown.min).map_err(unrepresentable)?;
    let far = convert::point(shown.max).map_err(unrepresentable)?;
    Ok(Rect::new(
        origin,
        Size {
            width: far.x.saturating_sub(origin.x),
            height: far.y.saturating_sub(origin.y),
        },
    ))
}

/// `color` in sRGB, each channel rounded to a byte.
fn tint(color: &TypstColor) -> Tint {
    let [red, green, blue, alpha] = ProcessColor::Rgb(color.to_rgb()).to_vec4_u8();
    Tint {
        color: Color { red, green, blue },
        alpha,
    }
}

fn paint(paint: &TypstPaint, page: PageNumber) -> Result<Paint, ReadBackError> {
    match paint {
        TypstPaint::Solid(color) => Ok(Paint::Solid(tint(color))),
        TypstPaint::Gradient(gradient) => {
            let stops = gradient.stops_ref().iter();
            Ok(Paint::Gradient(
                stops.map(|(color, _)| tint(color)).collect(),
            ))
        }
        TypstPaint::Tiling(_) => Err(ReadBackError::PatternPaint { page }),
    }
}

fn outline(stroke: Option<&FixedStroke>, page: PageNumber) -> Result<Option<Paint>, ReadBackError> {
    stroke.map(|edge| paint(&edge.paint, page)).transpose()
}

fn missing_glyphs(text: &TextItem, page: PageNumber, missing: &mut Vec<MissingGlyph>) {
    for glyph in &text.glyphs {
        if glyph.id != NOTDEF_GLYPH {
            continue;
        }
        if let Some(character) = text
            .text
            .get(glyph.range())
            .and_then(|slice| slice.chars().next())
        {
            missing.push(MissingGlyph { page, character });
        }
    }
}

fn walk(
    frame: &Frame,
    place: Place,
    page: PageNumber,
    found: &mut Found,
) -> Result<(), ReadBackError> {
    for (position, item) in frame.items() {
        let placed = Place {
            transform: place
                .transform
                .pre_concat(Transform::translate(position.x, position.y)),
            ..place
        };
        match item {
            FrameItem::Group(group) => {
                let transform = placed.transform.pre_concat(group.transform);
                let owner = found.enter(group, transform, page)?.or(placed.owner);
                let clip = group.clip.as_ref().map_or(placed.clip, |curve| {
                    Some(clipped(on_page(curve.bbox(None), transform), placed.clip))
                });
                let inside = Place {
                    transform,
                    clip,
                    owner,
                };
                walk(&group.frame, inside, page, found)?;
            }
            FrameItem::Text(text) => {
                missing_glyphs(text, page, &mut found.missing);
                let pen = TypstRect::new(TypstPoint::zero(), TypstPoint::with_x(text.width()));
                let whole = Place {
                    clip: None,
                    ..placed
                };
                found.leaves.push(Leaf {
                    page,
                    owner: placed.owner,
                    kind: ItemKind::Text,
                    bounds: bounds(text.bbox(), placed, page)?,
                    extent: bounds(pen, whole, page)?,
                    text: Some(text.text.to_string()),
                    fill: Some(paint(&text.fill, page)?),
                    stroke: outline(text.stroke.as_ref(), page)?,
                });
            }
            FrameItem::Shape(shape, _) => {
                found.leaves.push(Leaf {
                    page,
                    owner: placed.owner,
                    kind: ItemKind::Shape,
                    bounds: bounds(shape.bbox(true), placed, page)?,
                    extent: bounds(shape.bbox(false), placed, page)?,
                    text: None,
                    fill: shape
                        .fill
                        .as_ref()
                        .map(|area| paint(area, page))
                        .transpose()?,
                    stroke: outline(shape.stroke.as_ref(), page)?,
                });
            }
            FrameItem::Image(_, size, _) => {
                let local = TypstRect::new(TypstPoint::zero(), TypstPoint::new(size.x, size.y));
                found.leaves.push(Leaf {
                    page,
                    owner: placed.owner,
                    kind: ItemKind::Image,
                    bounds: bounds(local, placed, page)?,
                    extent: bounds(local, placed, page)?,
                    text: None,
                    fill: None,
                    stroke: None,
                });
            }
            FrameItem::Link(..) | FrameItem::Tag(_) => {}
        }
    }
    Ok(())
}
