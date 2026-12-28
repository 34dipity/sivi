//! Walking the laid-out frames of every page into leaf boxes in page coordinates, and finding the frame of each labelled box and the glyphs no font had.
//!
//! A clip limits the visible ink of glyphs, shapes, and images.
//! Labelled frames and the advance of a text run keep their full size.

use crate::convert;
use crate::introspect::ReadBackError;
use sivi_core::image::Pixels;
use sivi_core::length::Rect;
use sivi_core::measure::{
    ItemKind, LINE_SAMPLE, Leaf, MissingGlyph, PageNumber, Paint, PlacedBox, PrintedRaster, Tint,
};
use sivi_core::protocol::{BoxIndex, BoxLabel};
use sivi_core::theme::Color;
use std::collections::{BTreeMap, HashMap};
use typst::foundations::Label;
use typst::layout::{
    Frame, FrameItem, GroupItem, Point as TypstPoint, Rect as TypstRect, Transform,
};
use typst::text::{FontInstance, TextItem};
use typst::visualize::{
    Color as TypstColor, FixedStroke, ImageKind, Paint as TypstPaint, ProcessColor,
};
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
    let mut found = Scan::default();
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
    Ok(found.items)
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
    convert::rect(shown).map_err(|error| ReadBackError::UnrepresentableItem {
        page,
        points: error.points,
    })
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

fn printed_raster(
    kind: &ImageKind,
    full: TypstRect,
    page: PageNumber,
) -> Result<Option<PrintedRaster>, ReadBackError> {
    let ImageKind::Raster(data) = kind else {
        return Ok(None);
    };
    let width =
        convert::length(full.size().x).map_err(|error| ReadBackError::UnrepresentableItem {
            page,
            points: error.points,
        })?;
    Ok(Some(PrintedRaster {
        pixels: Pixels {
            width: data.width(),
            height: data.height(),
        },
        width,
    }))
}

#[derive(Default)]
struct Scan {
    items: Found,
    samples: Samples,
}

/// The outlines depend on the face and its variations, but the scale depends on the run.
#[derive(Default)]
struct Samples(HashMap<FontInstance, (i16, i16)>);

pub(crate) fn sample_bounds(font: &FontInstance) -> (i16, i16) {
    let face = font.ttf();
    LINE_SAMPLE
        .into_iter()
        .filter_map(|c| face.glyph_bounding_box(face.glyph_index(c)?))
        .fold((0, 0), |(lo, hi), r| (lo.min(r.y_min), hi.max(r.y_max)))
}

impl Samples {
    fn bounds(&mut self, text: &TextItem) -> TypstRect {
        let (low, high) = *self
            .0
            .entry(text.font.clone())
            .or_insert_with(|| sample_bounds(&text.font));
        let y = |h| TypstPoint::with_y(text.font.to_em(i32::from(h).wrapping_neg()).at(text.size));
        TypstRect::new(y(high), y(low))
    }
}

fn walk(
    frame: &Frame,
    place: Place,
    page: PageNumber,
    scan: &mut Scan,
) -> Result<(), ReadBackError> {
    for (position, item) in frame.items() {
        let found = &mut scan.items;
        let shift = Transform::translate(position.x, position.y);
        let placed = Place {
            transform: place.transform.pre_concat(shift),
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
                walk(&group.frame, inside, page, scan)?;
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
                    raster: None,
                    sample: Some(bounds(scan.samples.bounds(text), whole, page)?),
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
                    raster: None,
                    sample: None,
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
            FrameItem::Image(image, size, _) => {
                let local = TypstRect::new(TypstPoint::zero(), TypstPoint::new(size.x, size.y));
                let visible = bounds(local, placed, page)?;
                let raster = printed_raster(image.kind(), on_page(local, placed.transform), page)?;
                found.leaves.push(Leaf {
                    page,
                    owner: placed.owner,
                    kind: ItemKind::Image,
                    raster,
                    sample: None,
                    bounds: visible,
                    extent: visible,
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
