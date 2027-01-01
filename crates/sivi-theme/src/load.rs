//! The theme file read into the model, with every refused value named by its path in the file.

mod areas;

use crate::Locations;
use crate::schema::DecorKind;
use crate::schema::{
    CodeSection, DecorSection, FontSection, FontSpec, ImageSection, InlineSection, ListsSection,
    MarkSection, MarkerSection, MasterSection, PaletteSection, QuotesSection, RegionSection,
    ScrimSection, ShadowSection, ShadowSpec, SlotSection, SlotString, TablesSection, TextSection,
    ThemeFile, TypographySection, UnderlineSection, UnderlineSpec,
};
use crate::units::{self, Unit};
use serde::de::{DeserializeOwned, IntoDeserializer};
use sivi_core::diagnostic::{Code, Diagnostic};
use sivi_core::geometry_rules::{self, GeometryError};
use sivi_core::ir::{self, BlockKind};
use sivi_core::length::{Length, Point, Rect, Size};
use sivi_core::mark_rules;
use sivi_core::master_rules::closest_text;
use sivi_core::palette_rules::{self, Harmony, Mode, Palette, Seed};
use sivi_core::slot_rules::MAX_SLOTS;
use sivi_core::syntax_theme::Scheme;
use sivi_core::text::Identifier;
use sivi_core::theme::{
    Align, Binding, BlockKindSet, BottomEdge, Capacity, CodeStyle, Color, Decor, Digest,
    FamilyName, Field, Fit, FontFile, FontStack, ImageStyle, InlineStyles, Layer, ListStyle, Mark,
    Marker, Master, Measure, Page, QuoteStyle, Scrim, ScrimEdge, Shadow, Slot, StyleName,
    TableStyle, TextStyle, Theme, Thousandths, TopEdge, Typography, Underline, VerticalAlign,
    Weight,
};
use sivi_core::theme_rules::{self, BackdropFault, FollowsFault};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Range, RangeInclusive};

/// The file extensions a font file may carry.
pub const FONT_EXTENSIONS: [&str; 2] = ["ttf", "otf"];
/// The placeholder a page number format must hold.
const PAGE_NUMBER_PLACEHOLDER: &str = "{n}";
/// The thousandths in one whole, for percentages of a page side.
const WHOLE: i64 = 100_000;
const CODE_TAB_WIDTHS: RangeInclusive<u8> = 1..=16;
/// The soft shadow `shadow = true` gives an image: the ink at a fifth, reaching six points right and down.
const SHADOW_COLOR: &str = "ink";
const SHADOW_OPACITY: Thousandths = Thousandths(200);
const SHADOW_OFFSET: Length = Length::from_millipoints(6_000);
/// How opaque a scrim is at its edge unless the theme says otherwise.
const SCRIM_OPACITY: Thousandths = Thousandths(600);

/// One refusal: its code, what was wrong, and what to write instead.
struct Fault {
    code: Code,
    message: String,
    help: &'static str,
}

/// A value outside its grammar.
const fn value(message: String, help: &'static str) -> Fault {
    Fault {
        code: Code::ThemeValue,
        message,
        help,
    }
}

/// A binding that contradicts another.
const fn conflict(message: String, help: &'static str) -> Fault {
    Fault {
        code: Code::BindingConflict,
        message,
        help,
    }
}

const IDENTIFIER_HELP: &str = "an identifier is a lowercase letter, then up to thirty-one lowercase letters, digits, or dashes";
const UNIT_HELP: &str =
    "write a decimal with up to three digits after the point and `pt`, `em`, or `%`";
const REGION_HELP: &str = "give the region a positive width and height";
const INSIDE_HELP: &str = "keep the region inside the page size";

#[derive(Default)]
struct Loader<'src> {
    locations: Option<Locations<'src>>,
    diagnostics: Vec<Diagnostic>,
    colors: Vec<StyleName>,
    styles: Vec<StyleName>,
    page: Size,
}

impl Loader<'_> {
    fn named<T>(&mut self, parent: &str, name: &str, read: impl FnOnce(&mut Self) -> T) -> T {
        let previous = self.locations.take();
        self.locations = previous
            .as_ref()
            .and_then(|source| source.named(parent, name));
        let result = read(self);
        self.locations = previous;
        result
    }

    fn section<T: DeserializeOwned>(
        &mut self,
        path: &str,
        raw: &toml::Value,
        kind: &str,
    ) -> Option<T> {
        let decoded = self
            .locations
            .as_ref()
            .and_then(|source| source.resolved(path))
            .map_or_else(
                || raw.clone().try_into(),
                |value| T::deserialize(value.clone().into_deserializer()),
            );
        match decoded {
            Ok(section) => Some(section),
            Err(error) => {
                let diagnostic = Diagnostic::new(
                    Code::ThemeSchema,
                    format!("the {kind} does not fit the schema: {}", error.message()),
                )
                .help(format!("see the theme format for the keys of a {kind}"));
                self.report(path, diagnostic, error.span());
                None
            }
        }
    }

    fn has_parent(&self) -> bool {
        self.locations
            .as_ref()
            .is_some_and(|source| source.masters.is_some())
    }

    fn related(&mut self, path: &str, other: &str, fault: Fault) {
        if let Some(source) = &self.locations
            && source.masters.is_some()
        {
            for (primary, second) in [(path, other), (other, path)] {
                if let Some(field) = source.value(primary)
                    && let Some(at) = source.inherited(second)
                {
                    let diagnostic = Diagnostic::new(fault.code, fault.message)
                        .help(String::from(fault.help))
                        .note(format!("at `{primary}` in the theme"))
                        .at(source.lines.span(field.span()), String::from(primary))
                        .also_at(at, String::from(second));
                    self.diagnostics.push(diagnostic);
                    return;
                }
            }
        }
        self.refuse(path, fault);
    }
    fn refuse(&mut self, path: &str, fault: Fault) {
        self.refuse_at(path, fault, None);
    }

    fn last_removal(&self, path: &str) -> Option<Range<usize>> {
        let source = self.locations.as_ref()?;
        source.masters?;
        crate::MasterSources::last_removal(source.value(path)?)
    }
    fn overlap_field(&self, path: &str, name: &str) -> String {
        let region = format!("{path}.slots.{name}.region");
        let layer = format!("{path}.slots.{name}.layer");
        if let Some(source) = &self.locations
            && source.masters.is_some()
            && source.value(&region).is_none()
            && source.value(&layer).is_some()
        {
            return layer;
        }
        region
    }
    fn slot_field(&self, path: &str, slot: &Slot, key: &str) -> Option<Range<usize>> {
        let source = self.locations.as_ref()?;
        source.range(&format!("{path}.slots.{}.{key}", slot.name))
    }

    fn bad_name(&mut self, path: &str, fault: Fault) {
        let key = self.locations.as_ref().and_then(|source| source.key(path));
        self.refuse_at(path, fault, key);
    }

    fn refuse_at(&mut self, path: &str, fault: Fault, range: Option<Range<usize>>) {
        let diagnostic = Diagnostic::new(fault.code, fault.message).help(String::from(fault.help));
        self.report(path, diagnostic, range);
    }

    fn report(&mut self, path: &str, diagnostic: Diagnostic, range: Option<Range<usize>>) {
        let mut diagnostic = diagnostic.note(format!("at `{path}` in the theme"));
        if let Some(locations) = &self.locations {
            diagnostic = locations
                .lines
                .locate(diagnostic, range.or_else(|| locations.range(path)));
        }
        self.diagnostics.push(diagnostic);
    }

    fn style_name(&mut self, path: &str, text: &str) -> Option<StyleName> {
        match StyleName::new(text) {
            Ok(name) => Some(name),
            Err(_invalid) => {
                self.bad_name(
                    path,
                    value(
                        format!("`{text}` is not a style name"),
                        "a style name is a lowercase letter, then lowercase letters, digits, or underscores",
                    ),
                );
                None
            }
        }
    }

    fn family(&mut self, path: &str, text: &str) -> Option<FamilyName> {
        match FamilyName::new(text) {
            Ok(name) => Some(name),
            Err(_invalid) => {
                self.refuse(
                    path,
                    value(
                        format!("`{text}` is not a font family name"),
                        "name the family as its font files do, such as `BIZ UDPGothic`",
                    ),
                );
                None
            }
        }
    }

    /// The families `spec` names in order, refusing an empty list and every name outside the grammar.
    fn stack(&mut self, path: &str, spec: &FontSpec) -> Option<FontStack> {
        let mut families = Vec::new();
        let mut valid = true;
        for (index, text) in spec.families().into_iter().enumerate() {
            let at = match spec {
                FontSpec::One(_) => String::from(path),
                FontSpec::Many(_) => format!("{path}[{index}]"),
            };
            match self.family(&at, text) {
                Some(family) => families.push(family),
                None => valid = false,
            }
        }
        let stack = FontStack::new(families);
        if valid && stack.is_none() {
            self.refuse(
                path,
                value(
                    String::from("the font list names no family"),
                    "name the family to set the text in first, then any family to fall back to",
                ),
            );
        }
        if valid { stack } else { None }
    }

    fn identifier(&mut self, path: &str, text: &str) -> Option<Identifier> {
        match Identifier::new(text) {
            Ok(name) => Some(name),
            Err(_invalid) => {
                self.bad_name(
                    path,
                    value(format!("`{text}` is not an identifier"), IDENTIFIER_HELP),
                );
                None
            }
        }
    }

    fn unit(&mut self, path: &str, text: &str) -> Option<Unit> {
        match units::parse(text) {
            Ok(unit) => Some(unit),
            Err(why) => {
                self.refuse(
                    path,
                    value(format!("`{text}` is not a unit: {why:?}"), UNIT_HELP),
                );
                None
            }
        }
    }

    fn points(&mut self, path: &str, text: &str) -> Option<Length> {
        match self.unit(path, text)? {
            Unit::Points(length) => Some(length),
            Unit::Em(_) | Unit::Percent(_) => {
                self.refuse(
                    path,
                    value(
                        format!("`{text}` is not a length in points"),
                        "write the length as `<n>pt`",
                    ),
                );
                None
            }
        }
    }

    fn measure(&mut self, path: &str, text: &str) -> Option<Measure> {
        match self.unit(path, text)? {
            Unit::Points(length) => Some(Measure::Points(length)),
            Unit::Em(ratio) => Some(Measure::Em(ratio)),
            Unit::Percent(_) => {
                self.refuse(
                    path,
                    value(
                        format!("`{text}` is not a length in points or ems"),
                        "write the length as `<n>pt` or `<n>em`",
                    ),
                );
                None
            }
        }
    }

    /// A coordinate or extent in points, or a percentage of `side`.
    fn along(&mut self, path: &str, text: &str, side: Length) -> Option<Length> {
        let scaled = match self.unit(path, text)? {
            Unit::Points(length) => Some(length),
            Unit::Percent(ratio) => side
                .millipoints()
                .checked_mul(ratio.0)
                .and_then(|product| product.checked_div(WHOLE))
                .map(Length::from_millipoints),
            Unit::Em(_) => {
                self.refuse(
                    path,
                    value(
                        format!("`{text}` is not a position on the page"),
                        "write the value as `<n>pt` or `<n>%` of the page side",
                    ),
                );
                return None;
            }
        };
        if scaled.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is too large"),
                    "write a smaller percentage",
                ),
            );
        }
        scaled
    }

    fn region(&mut self, path: &str, region: &RegionSection) -> Option<Rect> {
        let page = self.page;
        let x = self.along(&format!("{path}.x"), &region.x, page.width);
        let y = self.along(&format!("{path}.y"), &region.y, page.height);
        let width = self.along(&format!("{path}.width"), &region.width, page.width);
        let height = self.along(&format!("{path}.height"), &region.height, page.height);
        Some(Rect::new(
            Point { x: x?, y: y? },
            Size {
                width: width?,
                height: height?,
            },
        ))
    }

    fn ratio(&mut self, path: &str, number: f64) -> Option<Thousandths> {
        match units::decimal(&format!("{number}")) {
            Ok(ratio) => Some(ratio),
            Err(why) => {
                self.refuse(
                    path,
                    value(
                        format!("`{number}` is not a ratio: {why:?}"),
                        "write a decimal with up to three digits after the point, such as `1.45`",
                    ),
                );
                None
            }
        }
    }

    /// An opacity from clear to solid as a ratio, which the alpha rule must accept.
    fn opacity(&mut self, path: &str, number: f64) -> Option<Thousandths> {
        let ratio = self.ratio(path, number)?;
        if mark_rules::alpha(ratio).is_none() {
            self.refuse(
                path,
                value(
                    format!("`{number}` is not an opacity"),
                    "write a number from 0 for clear to 1 for solid",
                ),
            );
            return None;
        }
        Some(ratio)
    }

    /// A length in points, or `default` when the text is left out.
    fn points_or(&mut self, path: &str, text: Option<&String>, default: Length) -> Option<Length> {
        text.map_or(Some(default), |text| self.points(path, text))
    }

    fn top_edge(&mut self, path: &str, text: &str) -> Option<TopEdge> {
        const EDGES: [TopEdge; 5] = [
            TopEdge::Ascender,
            TopEdge::CapHeight,
            TopEdge::XHeight,
            TopEdge::Baseline,
            TopEdge::Bounds,
        ];
        let found = EDGES.into_iter().find(|edge| edge.name() == text);
        if found.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is not a top edge"),
                    "write `ascender`, `cap-height`, `x-height`, `baseline`, or `bounds`",
                ),
            );
        }
        found
    }

    fn bottom_edge(&mut self, path: &str, text: &str) -> Option<BottomEdge> {
        const EDGES: [BottomEdge; 3] = [
            BottomEdge::Descender,
            BottomEdge::Baseline,
            BottomEdge::Bounds,
        ];
        let found = EDGES.into_iter().find(|edge| edge.name() == text);
        if found.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is not a bottom edge"),
                    "write `descender`, `baseline`, or `bounds`",
                ),
            );
        }
        found
    }

    fn weight(&mut self, path: &str, number: u16) -> Option<Weight> {
        let weight = Weight::new(number);
        if weight.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{number}` is not a weight"),
                    "a weight is one hundred to nine hundred",
                ),
            );
        }
        weight
    }

    fn align(&mut self, path: &str, text: &str) -> Option<Align> {
        let align = match text {
            "left" => Some(Align::Left),
            "center" => Some(Align::Center),
            "right" => Some(Align::Right),
            _ => None,
        };
        if align.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is not an alignment"),
                    "write `left`, `center`, or `right`",
                ),
            );
        }
        align
    }

    fn valign(&mut self, path: &str, text: &str) -> Option<VerticalAlign> {
        let valign = match text {
            "top" => Some(VerticalAlign::Top),
            "middle" => Some(VerticalAlign::Middle),
            "bottom" => Some(VerticalAlign::Bottom),
            _ => None,
        };
        if valign.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is not a vertical alignment"),
                    "write `top`, `middle`, or `bottom`",
                ),
            );
        }
        valign
    }

    fn layer(&mut self, path: &str, text: &str) -> Option<Layer> {
        let layer = match text {
            "front" => Some(Layer::Front),
            "back" => Some(Layer::Back),
            _ => None,
        };
        if layer.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is not a layer"),
                    "write `front` for a slot the content fills, or `back` for a backdrop",
                ),
            );
        }
        layer
    }

    fn fit(&mut self, path: &str, text: &str) -> Option<Fit> {
        let fit = match text {
            "contain" => Some(Fit::Contain),
            "cover" => Some(Fit::Cover),
            _ => None,
        };
        if fit.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is not a fit"),
                    "write `contain` to show the whole image, or `cover` to fill the box",
                ),
            );
        }
        fit
    }

    fn scrim_edge(&mut self, path: &str, text: &str) -> Option<ScrimEdge> {
        let edge = match text {
            "bottom" => Some(ScrimEdge::Bottom),
            "top" => Some(ScrimEdge::Top),
            _ => None,
        };
        if edge.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is not an edge a scrim starts from"),
                    "write `bottom` or `top`",
                ),
            );
        }
        edge
    }

    fn color(&mut self, path: &str, text: &str) -> Option<Color> {
        let color = units::color(text);
        if color.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is not a color"),
                    "write the color as `#rrggbb`",
                ),
            );
        }
        color
    }

    fn block_kind(&mut self, path: &str, text: &str) -> Option<BlockKind> {
        let kind = match text {
            "heading" => Some(BlockKind::Heading),
            "paragraph" => Some(BlockKind::Paragraph),
            "list" => Some(BlockKind::List),
            "code" => Some(BlockKind::Code),
            "quote" => Some(BlockKind::Quote),
            "image" => Some(BlockKind::Image),
            "table" => Some(BlockKind::Table),
            _ => None,
        };
        if kind.is_none() {
            self.refuse(
                path,
                value(
                    format!("`{text}` is not a block kind"),
                    "write `paragraph`, `list`, `code`, `quote`, `image`, `table`, or `heading`",
                ),
            );
        }
        kind
    }

    fn color_ref(&mut self, path: &str, text: &str) -> Option<StyleName> {
        let name = self.style_name(path, text)?;
        if self.colors.contains(&name) {
            return Some(name);
        }
        self.undefined(path, "color", text);
        None
    }

    fn style_ref(&mut self, path: &str, text: &str) -> Option<StyleName> {
        let name = self.style_name(path, text)?;
        if self.styles.contains(&name) {
            return Some(name);
        }
        self.undefined(path, "text style", text);
        None
    }

    fn undefined(&mut self, path: &str, what: &str, name: &str) {
        self.refuse(
            path,
            Fault {
                code: Code::UndefinedReference,
                message: format!("`{name}` names no {what} of the theme"),
                help: "define it, or name one the theme defines",
            },
        );
    }

    fn relative_path(&mut self, path: &str, text: &str, extensions: &[&str]) -> Option<String> {
        if let Some(fault) = ir::relative_fault(text) {
            self.refuse(
                path,
                value(
                    format!("`{text}` does not stay beside the theme: {fault:?}"),
                    "name the file relative to the theme, with `/` between directories, without `..`",
                ),
            );
            return None;
        }
        if !ir::has_extension(text, extensions) {
            self.refuse(
                path,
                value(
                    format!("`{text}` does not end in {}", extensions.join(" or ")),
                    "name a file with one of those extensions",
                ),
            );
            return None;
        }
        Some(String::from(text))
    }
}

fn text_style(
    loader: &mut Loader<'_>,
    path: &str,
    section: &TextSection,
    font: Option<FontStack>,
) -> Option<TextStyle> {
    let size = loader.points(&format!("{path}.size"), &section.size);
    let weight = loader.weight(&format!("{path}.weight"), section.weight);
    let color = loader.color_ref(&format!("{path}.color"), &section.color);
    let line_height = loader.ratio(&format!("{path}.line_height"), section.line_height);
    let align = section.align.as_ref().map_or(Some(Align::Left), |text| {
        loader.align(&format!("{path}.align"), text)
    });
    Some(TextStyle {
        font: font?,
        size: size?,
        weight: weight?,
        color: color?,
        line_height: line_height?,
        align: align?,
    })
}

fn mark_style(loader: &mut Loader<'_>, path: &str, style: Option<&String>) -> Option<bool> {
    match style.map(String::as_str) {
        None | Some("color") => Some(false),
        Some("italic") => Some(true),
        Some(other) => {
            loader.refuse(
                &format!("{path}.style"),
                value(
                    format!("`{other}` is not a mark style"),
                    "write `italic` or `color`",
                ),
            );
            None
        }
    }
}

fn mark(loader: &mut Loader<'_>, path: &str, section: &MarkSection) -> Option<Mark> {
    let italic = mark_style(loader, path, section.style.as_ref());
    let color = section.color.as_ref().map_or(Some(None), |text| {
        loader.color_ref(&format!("{path}.color"), text).map(Some)
    });
    let weight = section.weight.map_or(Some(None), |number| {
        loader.weight(&format!("{path}.weight"), number).map(Some)
    });
    let font = section.font.as_ref().map_or(Some(None), |spec| {
        loader.stack(&format!("{path}.font"), spec).map(Some)
    });
    let background = section.background.as_ref().map_or(Some(None), |text| {
        loader
            .color_ref(&format!("{path}.background"), text)
            .map(Some)
    });
    let marker = section
        .marker
        .as_ref()
        .map_or(Some(None), |marker_section| {
            marker(loader, &format!("{path}.marker"), marker_section).map(Some)
        });
    // `underline = true` is the plain line, `false` or nothing is no line, and a table shapes the line.
    let underline = match &section.underline {
        None | Some(UnderlineSpec::Plain(false)) => Some(None),
        Some(UnderlineSpec::Plain(true)) => Some(Some(Underline::default())),
        Some(UnderlineSpec::Shaped(shaped)) => {
            shaped_underline(loader, &format!("{path}.underline"), shaped).map(Some)
        }
    };
    Some(Mark {
        italic: italic?,
        color: color?,
        weight: weight?,
        font: font?,
        background: background?,
        marker: marker?,
        underline: underline?,
    })
}

/// The band of `section`, with the solid, ascender-to-descender, flush, square band as the default.
fn marker(loader: &mut Loader<'_>, path: &str, section: &MarkerSection) -> Option<Marker> {
    let color = loader.color_ref(&format!("{path}.color"), &section.color);
    let opacity = section.opacity.map_or(Some(mark_rules::SOLID), |number| {
        loader.opacity(&format!("{path}.opacity"), number)
    });
    let top = section
        .top
        .as_ref()
        .map_or(Some(TopEdge::Ascender), |text| {
            loader.top_edge(&format!("{path}.top"), text)
        });
    let bottom = section
        .bottom
        .as_ref()
        .map_or(Some(BottomEdge::Descender), |text| {
            loader.bottom_edge(&format!("{path}.bottom"), text)
        });
    let extent = loader.points_or(
        &format!("{path}.extent"),
        section.extent.as_ref(),
        Length::ZERO,
    );
    let radius = loader.points_or(
        &format!("{path}.radius"),
        section.radius.as_ref(),
        Length::ZERO,
    );
    Some(Marker {
        color: color?,
        opacity: opacity?,
        top: top?,
        bottom: bottom?,
        extent: extent?,
        radius: radius?,
    })
}

/// The line `section` shapes, with the font's thickness and offset and the text color as the defaults.
fn shaped_underline(
    loader: &mut Loader<'_>,
    path: &str,
    section: &UnderlineSection,
) -> Option<Underline> {
    let color = section.color.as_ref().map_or(Some(None), |text| {
        loader.color_ref(&format!("{path}.color"), text).map(Some)
    });
    let opacity = section.opacity.map_or(Some(mark_rules::SOLID), |number| {
        loader.opacity(&format!("{path}.opacity"), number)
    });
    if section.opacity.is_some() && section.color.is_none() {
        loader.refuse(
            &format!("{path}.opacity"),
            value(
                String::from("an opacity without a color"),
                "set `color` beside `opacity`, since the line takes the text color otherwise",
            ),
        );
        return None;
    }
    let thickness = section.thickness.as_ref().map_or(Some(None), |text| {
        loader.points(&format!("{path}.thickness"), text).map(Some)
    });
    let offset = section.offset.as_ref().map_or(Some(None), |text| {
        loader.points(&format!("{path}.offset"), text).map(Some)
    });
    let extent = loader.points_or(
        &format!("{path}.extent"),
        section.extent.as_ref(),
        Length::ZERO,
    );
    Some(Underline {
        color: color?,
        opacity: opacity?,
        thickness: thickness?,
        offset: offset?,
        extent: extent?,
        behind: section.behind,
    })
}

fn inline(loader: &mut Loader<'_>, section: &InlineSection) -> Option<InlineStyles> {
    let emphasis = mark(loader, "inline.emphasis", &section.emphasis);
    let strong = mark(loader, "inline.strong", &section.strong);
    let code = mark(loader, "inline.code", &section.code);
    let link = mark(loader, "inline.link", &section.link);
    let marked = mark(loader, "inline.mark", &section.mark);
    Some(InlineStyles {
        emphasis: emphasis?,
        strong: strong?,
        code: code?,
        link: link?,
        mark: marked?,
    })
}

/// Typst parses a pattern if it contains a numeral system shorthand from [Codex](https://github.com/typst/codex/blob/ed6d7a8e8cec7cca53d75656412aa32a43f1111a/src/numeral_systems.rs).
const COUNTING_SYMBOLS: &str = concat!(
    "1①⓵aAiI\u{3b1}\u{391}",
    "\u{561}\u{531}\u{5d0}一壹あいアイ",
    "\u{3131}\u{ac00}\u{661}\u{623}\u{6f1}",
    "\u{967}\u{f21}\u{9e7}\u{995}*",
);

fn numbering(loader: &mut Loader<'_>, pattern: &str) -> Option<String> {
    if pattern
        .chars()
        .any(|symbol| COUNTING_SYMBOLS.contains(symbol))
    {
        return Some(String::from(pattern));
    }
    loader.refuse(
        "lists.ordered",
        value(
            String::from("the numbering pattern has no counting symbol"),
            "include a counting symbol, as in `1.`, `a)`, or `一、`",
        ),
    );
    None
}

fn lists(loader: &mut Loader<'_>, section: &ListsSection) -> Option<ListStyle> {
    let indent = loader.measure("lists.indent", &section.indent);
    let gap = loader.measure("lists.gap", &section.gap);
    let ordered = numbering(loader, &section.ordered);
    if section.bullets.is_empty() {
        loader.refuse(
            "lists.bullets",
            value(
                String::from("no bullet marker is listed"),
                "list at least one marker, outermost first",
            ),
        );
        return None;
    }
    Some(ListStyle {
        bullets: section.bullets.clone(),
        ordered: ordered?,
        indent: indent?,
        gap: gap?,
    })
}

fn code(
    loader: &mut Loader<'_>,
    section: &CodeSection,
    min_size: Option<Length>,
) -> Option<CodeStyle> {
    let font = loader.stack("code.font", &section.font);
    let size = loader.points("code.size", &section.size);
    let line_height = loader.ratio("code.line_height", section.line_height);
    let background = loader.color_ref("code.background", &section.background);
    let padding = loader.points("code.padding", &section.padding);
    if !CODE_TAB_WIDTHS.contains(&section.tab_width) {
        loader.refuse(
            "code.tab_width",
            value(
                format!(
                    "`{}` is outside the range for a code tab",
                    section.tab_width
                ),
                "set `tab_width` to an integer from 1 to 16",
            ),
        );
    }
    if let (Some(size), Some(min_size)) = (size, min_size)
        && size < min_size
    {
        loader.refuse(
            "code.size",
            Fault {
                code: Code::BelowMinimumSize,
                message: String::from("the code is set below the minimum size"),
                help: "set the size at or above `typography.min_size`, or lower the minimum",
            },
        );
    }
    let theme = section
        .theme
        .as_ref()
        .map_or(Some(None), |slug| code_theme(loader, slug).map(Some));
    Some(CodeStyle {
        font: font?,
        size: size?,
        line_height: line_height?,
        background: background?,
        padding: padding?,
        highlight: section.highlight,
        tab_width: section.tab_width,
        theme: theme?,
    })
}

/// The carried scheme `slug` names, or the refusal that names the nearest slug.
fn code_theme(loader: &mut Loader<'_>, slug: &str) -> Option<Scheme> {
    let schemes = match crate::schemes::schemes() {
        Ok(schemes) => schemes,
        Err(why) => {
            loader.diagnostics.push(Diagnostic::new(
                Code::Internal,
                format!("the carried code schemes do not parse: {why}"),
            ));
            return None;
        }
    };
    if let Some(found) = schemes.find(slug) {
        return Some(found.clone());
    }
    let help = closest_text(slug, schemes.slugs()).map_or_else(
        || String::from("`sivi code-themes` lists every scheme"),
        |nearest| format!("did you mean `{nearest}`? `sivi code-themes` lists every scheme"),
    );
    let diagnostic = Diagnostic::new(
        Code::CodeThemeUnknown,
        format!("`{slug}` is not a code theme the binary carries"),
    )
    .help(help);
    loader.report("code.theme", diagnostic, None);
    None
}

fn tables(loader: &mut Loader<'_>, section: &TablesSection) -> Option<TableStyle> {
    let text = loader.style_ref("tables.text", &section.text);
    let header_weight = loader.weight("tables.header_weight", section.header_weight);
    let rule = loader.color_ref("tables.rule", &section.rule);
    let padding = loader.points("tables.padding", &section.padding);
    let gutter = section
        .gutter
        .as_deref()
        .and_then(|v| loader.points("tables.gutter", v));
    let rule_width = section
        .rule_width
        .as_deref()
        .and_then(|v| loader.points("tables.rule_width", v));
    Some(TableStyle {
        text: text?,
        header_weight: header_weight?,
        rule: rule?,
        padding: padding?,
        gutter,
        rule_width,
    })
}

fn quotes(loader: &mut Loader<'_>, section: &QuotesSection) -> Option<QuoteStyle> {
    let bar = loader.color_ref("quotes.bar", &section.bar);
    let bar_width = loader.points("quotes.bar_width", &section.bar_width);
    let indent = loader.points("quotes.indent", &section.indent);
    Some(QuoteStyle {
        bar: bar?,
        bar_width: bar_width?,
        indent: indent?,
    })
}

fn typography(loader: &mut Loader<'_>, section: &TypographySection) -> Option<Typography> {
    let min_size = loader.points("typography.min_size", &section.min_size);
    let paragraph_gap = loader.measure("typography.paragraph_gap", &section.paragraph_gap);
    let mut fallback = Vec::new();
    for (index, family) in section.fallback.iter().enumerate() {
        if let Some(found) = loader.family(&format!("typography.fallback[{index}]"), family) {
            fallback.push(found);
        }
    }
    Some(Typography {
        min_size: min_size?,
        paragraph_gap: paragraph_gap?,
        fallback,
    })
}

fn font(loader: &mut Loader<'_>, index: usize, section: &FontSection) -> Option<FontFile> {
    let path = format!("fonts[{index}]");
    let family = loader.family(&format!("{path}.family"), &section.family);
    let file = loader.relative_path(&format!("{path}.path"), &section.path, &FONT_EXTENSIONS);
    let sha256 = Digest::new(&section.sha256);
    if sha256.is_none() {
        loader.refuse(
            &format!("{path}.sha256"),
            value(
                String::from("the digest is not sixty-four lowercase hexadecimal digits"),
                "write the SHA-256 of the file as `shasum -a 256` prints it",
            ),
        );
    }
    Some(FontFile {
        family: family?,
        path: file?,
        sha256: sha256?,
    })
}

fn binding(loader: &mut Loader<'_>, path: &str, section: &SlotSection) -> Option<Binding> {
    match (section.binds.as_str(), section.section) {
        ("title", None) => Some(Binding::Title),
        ("subtitle", None) => Some(Binding::Subtitle),
        ("flow", None) => Some(Binding::Flow),
        ("section", Some(number)) => Some(Binding::Section(number)),
        ("section", None) => {
            loader.related(
                &format!("{path}.section"), &format!("{path}.binds"),
                value(
                    String::from("a section slot names no section number"),
                    "set `section = 1` for the first `##` of the slide, `2` for the second, and so on",
                ),
            );
            None
        }
        ("title" | "subtitle" | "flow", Some(_)) => {
            loader.related(
                &format!("{path}.section"),
                &format!("{path}.binds"),
                value(
                    String::from("only a section slot carries a section number"),
                    "remove `section`, or set `binds = \"section\"`",
                ),
            );
            None
        }
        (other, _) => {
            loader.refuse(
                &format!("{path}.binds"),
                value(
                    format!("`{other}` is not a binding"),
                    "write `title`, `subtitle`, `section`, or `flow`",
                ),
            );
            None
        }
    }
}

fn accepts(
    loader: &mut Loader<'_>,
    path: &str,
    kinds: &[String],
    binds: Option<Binding>,
) -> Option<BlockKindSet> {
    let mut accepted = BlockKindSet::EMPTY;
    for (index, kind) in kinds.iter().enumerate() {
        if let Some(kind) = loader.block_kind(&format!("{path}[{index}]"), kind) {
            accepted = accepted.with(kind);
        }
    }
    if matches!(binds, Some(Binding::Flow | Binding::Section(_))) && accepted.is_empty() {
        loader.refuse(
            path,
            value(
                String::from("a flow or section slot accepts no block kind"),
                "list the kinds the slot accepts, such as `accepts = [\"paragraph\", \"list\"]`",
            ),
        );
        return None;
    }
    Some(accepted)
}

/// The shadow `section` shapes, with the ink at a fifth reaching six points as the defaults.
fn shaped_shadow(loader: &mut Loader<'_>, path: &str, section: &ShadowSection) -> Option<Shadow> {
    let color = loader.color_ref(
        &format!("{path}.color"),
        section.color.as_deref().unwrap_or(SHADOW_COLOR),
    );
    let opacity = section.opacity.map_or(Some(SHADOW_OPACITY), |number| {
        loader.opacity(&format!("{path}.opacity"), number)
    });
    let offset = loader.points_or(
        &format!("{path}.offset"),
        section.offset.as_ref(),
        SHADOW_OFFSET,
    );
    Some(Shadow {
        color: color?,
        opacity: opacity?,
        offset: offset?,
    })
}

/// The shadow `shadow = true` asks for, which needs the theme to have the ink.
fn default_shadow(loader: &mut Loader<'_>, path: &str) -> Option<Shadow> {
    Some(Shadow {
        color: loader.color_ref(path, SHADOW_COLOR)?,
        opacity: SHADOW_OPACITY,
        offset: SHADOW_OFFSET,
    })
}

/// The scrim `section` shapes, from the bottom at six tenths unless it says otherwise.
fn scrim(loader: &mut Loader<'_>, path: &str, section: &ScrimSection) -> Option<Scrim> {
    let color = loader.color_ref(&format!("{path}.color"), &section.color);
    let opacity = section.opacity.map_or(Some(SCRIM_OPACITY), |number| {
        loader.opacity(&format!("{path}.opacity"), number)
    });
    let from = section
        .from
        .as_ref()
        .map_or(Some(ScrimEdge::Bottom), |text| {
            loader.scrim_edge(&format!("{path}.from"), text)
        });
    Some(Scrim {
        color: color?,
        opacity: opacity?,
        from: from?,
    })
}

/// How a sole image is shown, with the whole image in a square box and no shadow or scrim as the defaults.
fn image_style(loader: &mut Loader<'_>, path: &str, section: &ImageSection) -> Option<ImageStyle> {
    let fit = section.fit.as_ref().map_or(Some(Fit::Contain), |text| {
        loader.fit(&format!("{path}.fit"), text)
    });
    let radius = loader.points_or(
        &format!("{path}.radius"),
        section.radius.as_ref(),
        Length::ZERO,
    );
    // The default for `true`, none for `false` or nothing, or the shaped one.
    let shadow_path = format!("{path}.shadow");
    let shadow = match section.shadow.as_ref() {
        None | Some(ShadowSpec::Plain(false)) => Some(None),
        Some(ShadowSpec::Plain(true)) => default_shadow(loader, &shadow_path).map(Some),
        Some(ShadowSpec::Shaped(section)) => shaped_shadow(loader, &shadow_path, section).map(Some),
    };
    let scrim = section.scrim.as_ref().map_or(Some(None), |section| {
        scrim(loader, &format!("{path}.scrim"), section).map(Some)
    });
    Some(ImageStyle {
        fit: fit?,
        radius: radius?,
        shadow: shadow?,
        scrim: scrim?,
    })
}

/// Refuses a backdrop that binds, accepts, or holds anything other than one image.
fn backdrop_fault(loader: &mut Loader<'_>, path: &str, slot: &Slot) {
    if slot.layer != Layer::Back {
        return;
    }
    let fault = theme_rules::backdrop_fault(slot.binds, slot.accepts, slot.capacity.max_blocks());
    let (key, why) = match fault {
        None => return,
        Some(BackdropFault::Binds) => ("binds", "binds a heading"),
        Some(BackdropFault::Accepts) => ("accepts", "accepts something other than an image alone"),
        Some(BackdropFault::Blocks) => ("max_blocks", "holds other than one block"),
    };
    loader.related(
        &format!("{path}.{key}"),
        &format!("{path}.layer"),
        conflict(
            format!("the backdrop `{}` {why}", slot.name),
            "a backdrop is a flow slot with `accepts = [\"image\"]` and `max_blocks = 1`",
        ),
    );
}

fn slot_styles(
    loader: &mut Loader<'_>,
    path: &str,
    binds: Option<Binding>,
    section: &SlotSection,
) -> (Option<StyleName>, Option<StyleName>) {
    let text = loader.style_ref(&format!("{path}.text"), &section.text);
    let field = format!("{path}.heading_style");
    let heading = match (binds, section.heading_style.as_ref()) {
        (_, Some(SlotString::Invalid(_))) => {
            loader.refuse(
                &field,
                Fault {
                    code: Code::ThemeSchema,
                    message: String::from("a heading style must be a string"),
                    help: "name a style from the text table",
                },
            );
            None
        }
        (Some(Binding::Section(_)), Some(SlotString::Text(name))) => loader.style_ref(&field, name),
        (Some(Binding::Section(_)), None) => loader
            .styles
            .iter()
            .find(|name| name.as_str() == "heading")
            .or(text.as_ref())
            .cloned(),
        (Some(_), Some(SlotString::Text(_))) => {
            loader.related(
                &field,
                &format!("{path}.binds"),
                value(
                    String::from("only a section slot can set a heading style"),
                    "remove `heading_style` or bind a numbered section",
                ),
            );
            None
        }
        (None, _) | (_, None) => None,
    };
    (text, heading)
}

fn slot(loader: &mut Loader<'_>, path: &str, name: &str, section: &SlotSection) -> Option<Slot> {
    let slot_name = loader.identifier(path, name);
    let binds = binding(loader, path, section);
    let accepted = accepts(loader, &format!("{path}.accepts"), &section.accepts, binds);
    let layer = section.layer.as_ref().map_or(Some(Layer::Front), |text| {
        loader.layer(&format!("{path}.layer"), text)
    });
    let image = section.image.as_ref().map_or_else(
        || Some(ImageStyle::default()),
        |section| image_style(loader, &format!("{path}.image"), section),
    );
    let follows = section.follows.as_ref().map_or(Some(None), |spelled| {
        loader
            .identifier(&format!("{path}.follows"), spelled)
            .map(Some)
    });
    let region = loader.region(&format!("{path}.region"), &section.region);
    let (text, heading_style) = slot_styles(loader, path, binds, section);
    let gap_path = format!("{path}.gap");
    let gap = match section.gap.as_ref() {
        Some(SlotString::Text(length)) => loader.measure(&gap_path, length),
        Some(SlotString::Invalid(_)) => {
            loader.refuse(
                &gap_path,
                Fault {
                    code: Code::ThemeSchema,
                    message: String::from("a block gap must be a string"),
                    help: "write a length in points or ems",
                },
            );
            None
        }
        None => None,
    };
    let valign = section
        .valign
        .as_ref()
        .map_or(Some(VerticalAlign::Top), |spelled| {
            loader.valign(&format!("{path}.valign"), spelled)
        });
    let align = section.align.as_ref().map_or(Some(None), |spelled| {
        loader.align(&format!("{path}.align"), spelled).map(Some)
    });
    let slot = Slot {
        name: slot_name?,
        binds: binds?,
        accepts: accepted?,
        required: section.required,
        follows: follows?,
        capacity: Capacity {
            depth: section.max_depth,
            ..Capacity::default()
        }
        .with_max_blocks(section.max_blocks),
        region: region?,
        text: text?,
        heading_style,
        gap,
        valign: valign?,
        align: align?,
        layer: layer?,
        image: image?,
    };
    backdrop_fault(loader, path, &slot);
    Some(slot)
}

fn decor_text(
    loader: &mut Loader<'_>,
    path: &str,
    section: &DecorSection,
) -> Option<(StyleName, Align)> {
    if section.text.is_none() {
        loader.refuse(
            &format!("{path}.text"),
            value(
                String::from("the decor names no text style"),
                "set `text` to a text style of the theme",
            ),
        );
    }
    let text = section
        .text
        .as_ref()
        .and_then(|spelled| loader.style_ref(&format!("{path}.text"), spelled));
    let align = section.align.as_ref().map_or(Some(Align::Left), |spelled| {
        loader.align(&format!("{path}.align"), spelled)
    });
    Some((text?, align?))
}

fn decor_field(loader: &mut Loader<'_>, path: &str, field: Option<&String>) -> Option<Field> {
    let found = match field.map(String::as_str) {
        Some("title") => Some(Field::Title),
        Some("author") => Some(Field::Author),
        Some("date") => Some(Field::Date),
        Some(_) | None => None,
    };
    if found.is_none() {
        loader.refuse(
            &format!("{path}.field"),
            value(
                String::from("the field decor names no field"),
                "set `field` to `title`, `author`, or `date`",
            ),
        );
    }
    found
}

fn decor_kind(loader: &mut Loader<'_>, path: &str, section: &DecorSection) -> Option<DecorKind> {
    let kind = section.kind()?;
    for key in section.misplaced(kind) {
        let name = &section.kind;
        let fault = Fault {
            code: Code::ThemeSchema,
            message: format!("decorations of kind `{name}` have no `{key}` setting"),
            help: "remove the setting or change the decoration kind",
        };
        let field = format!("{path}.{key}");
        loader.named(path, key, |reader| reader.bad_name(&field, fault));
    }
    Some(kind)
}

fn decor(loader: &mut Loader<'_>, path: &str, section: &DecorSection) -> Option<Decor> {
    let kind = decor_kind(loader, path, section);
    let region = loader.region(&format!("{path}.region"), &section.region)?;
    match kind {
        Some(DecorKind::Rect) => {
            if section.color.is_none() {
                loader.refuse(
                    &format!("{path}.color"),
                    value(
                        String::from("the rect names no color"),
                        "set `color` to a color of the theme",
                    ),
                );
            }
            let color = section
                .color
                .as_ref()
                .and_then(|spelled| loader.color_ref(&format!("{path}.color"), spelled));
            Some(Decor::Rect {
                region,
                color: color?,
            })
        }
        Some(DecorKind::Image) => {
            let path_text = section.path.as_deref().unwrap_or_default();
            let file =
                loader.relative_path(&format!("{path}.path"), path_text, &ir::IMAGE_EXTENSIONS);
            Some(Decor::Image {
                region,
                path: file?,
            })
        }
        Some(DecorKind::PageNumber) => {
            let format = section
                .format
                .clone()
                .unwrap_or_else(|| String::from(PAGE_NUMBER_PLACEHOLDER));
            if !format.contains(PAGE_NUMBER_PLACEHOLDER) {
                loader.refuse(
                    &format!("{path}.format"),
                    value(
                        format!("`{format}` holds no `{PAGE_NUMBER_PLACEHOLDER}`"),
                        "write the page number as `{n}` inside the format",
                    ),
                );
                return None;
            }
            let (text, align) = decor_text(loader, path, section)?;
            Some(Decor::PageNumber {
                region,
                text,
                align,
                format,
            })
        }
        Some(DecorKind::Field) => {
            let field = decor_field(loader, path, section.field.as_ref());
            let (text, align) = decor_text(loader, path, section)?;
            Some(Decor::Field {
                region,
                text,
                align,
                field: field?,
            })
        }
        None => {
            let other = &section.kind;
            loader.refuse(
                &format!("{path}.kind"),
                value(
                    format!("`{other}` is not a decor kind"),
                    "write `rect`, `image`, `page_number`, or `field`",
                ),
            );
            None
        }
    }
}

/// The section numbers a master's slots bind, as the file numbers them.
fn sections(master: &Master) -> Vec<u32> {
    master
        .slots
        .iter()
        .filter_map(|slot| match slot.binds {
            Binding::Section(number) => Some(number),
            Binding::Title | Binding::Subtitle | Binding::Flow => None,
        })
        .collect()
}

/// The slot each slot follows as an index into the master's slots, or an index past the end for an unknown name.
fn follows_indices(master: &Master) -> Vec<Option<usize>> {
    master
        .slots
        .iter()
        .map(|slot| {
            slot.follows.as_ref().map(|name| {
                master
                    .slots
                    .iter()
                    .position(|other| other.name == *name)
                    .unwrap_or(master.slots.len())
            })
        })
        .collect()
}

/// A cycle can start in the parent and return through an override, or vice versa.
fn other_link(loader: &Loader<'_>, path: &str, master: &Master, index: usize) -> Option<String> {
    let source = loader.locations.as_ref()?;
    source.masters?;
    let mut at = master.slots.get(index)?;
    let original = source
        .value(&format!("{path}.slots.{}.follows", at.name))
        .is_some();
    for _ in 0..master.slots.len() {
        let target = at.follows.as_ref()?;
        let field = format!("{path}.slots.{target}");
        let Some(next) = master.slots.iter().find(|slot| slot.name == *target) else {
            return (source.value(&field)?.get_ref().as_str() == Some("none")).then_some(field);
        };
        let edge = format!("{field}.follows");
        if source.value(&edge).is_some() != original {
            return Some(edge);
        }
        at = next;
    }
    None
}

fn heading_fault(loader: &mut Loader<'_>, path: &str, master: &Master) {
    let mut title = false;
    let mut subtitle = false;
    let repeated = master.slots.iter().find(|slot| match slot.binds {
        Binding::Title => std::mem::replace(&mut title, true),
        Binding::Subtitle => std::mem::replace(&mut subtitle, true),
        Binding::Section(_) | Binding::Flow => false,
    });
    if let Some(slot) = repeated {
        let fault = conflict(
            String::from("two slots bind the same heading"),
            "keep one `title` slot and one `subtitle` slot per master",
        );
        if loader.has_parent()
            && let Some(first) = master.slots.iter().find(|first| first.binds == slot.binds)
        {
            loader.related(
                &format!("{path}.slots.{}.binds", slot.name),
                &format!("{path}.slots.{}.binds", first.name),
                fault,
            );
        } else {
            loader.refuse_at(path, fault, loader.slot_field(path, slot, "binds"));
        }
    }
}
fn bindings_fault(loader: &mut Loader<'_>, path: &str, master: &Master) {
    heading_fault(loader, path, master);
    let numbers = sections(master);
    if let Some(missing) = theme_rules::missing_section(&numbers) {
        let mut used = BTreeSet::new();
        let invalid = master.slots.iter().find(|slot| match slot.binds {
            Binding::Section(number) => {
                !usize::try_from(number).is_ok_and(|n| (1..=numbers.len()).contains(&n))
                    || !used.insert(number)
            }
            Binding::Title | Binding::Subtitle | Binding::Flow => false,
        });
        let fault = conflict(
            format!("the section slots skip section {missing}"),
            "number the section slots from one without gaps or repeats",
        );
        if let Some(slot) = invalid
            && let Some(source) = &loader.locations
            && source.masters.is_some()
            && let Some(other) = master
                .slots
                .iter()
                .find(|s| s.name != slot.name && s.binds == slot.binds)
                .map(|s| format!("{path}.slots.{}.section", s.name))
                .or_else(|| source.removed_section(path, missing))
        {
            loader.related(
                &format!("{path}.slots.{}.section", slot.name),
                &other,
                fault,
            );
        } else {
            loader.refuse_at(
                path,
                fault,
                invalid.and_then(|slot| loader.slot_field(path, slot, "section")),
            );
        }
    }
    if let Some(fault) = theme_rules::follows_fault(&follows_indices(master)) {
        let (index, why) = match fault {
            FollowsFault::Unknown(index) => (index, "follows a slot the master does not have"),
            FollowsFault::SelfReference(index) => (index, "follows itself"),
            FollowsFault::Cycle(index) => (index, "starts a chain of `follows` that never ends"),
        };
        let name = master
            .slots
            .get(index)
            .map_or("?", |slot| slot.name.as_str());
        let field = format!("{path}.slots.{name}.follows");
        let error = conflict(
            format!("the slot `{name}` {why}"),
            "name another slot of the same master, so the chain ends",
        );
        if let Some(other) = other_link(loader, path, master, index) {
            loader.related(&field, &other, error);
        } else {
            loader.refuse(&field, error);
        }
    }
}

fn slot_errors(page: Size, slots: &[Slot], count: usize) -> Vec<GeometryError> {
    let regions: Vec<Rect> = slots.iter().map(|slot| slot.region).collect();
    let layers: Vec<Layer> = slots.iter().map(|slot| slot.layer).collect();
    let Err(first) = geometry_rules::validate_layered(page, &regions, &layers) else {
        return Vec::new();
    };
    if count > MAX_SLOTS {
        return vec![first];
    }
    let mut errors = Vec::new();
    for (index, slot) in slots.iter().enumerate() {
        match geometry_rules::validate(page, &[slot.region]) {
            Ok(()) | Err(GeometryError::Overlap(..)) => {}
            Err(GeometryError::Degenerate(_)) => errors.push(GeometryError::Degenerate(index)),
            Err(GeometryError::OutsidePage(_)) => errors.push(GeometryError::OutsidePage(index)),
        }
        for (previous, other) in slots.iter().take(index).enumerate() {
            let pair = [other.region, slot.region];
            let pair_layers = [other.layer, slot.layer];
            if matches!(
                geometry_rules::validate_layered(page, &pair, &pair_layers),
                Err(GeometryError::Overlap(..))
            ) {
                errors.push(GeometryError::Overlap(previous, index));
            }
        }
    }
    errors
}

fn slot_error(loader: &mut Loader<'_>, path: &str, master: &Master, error: GeometryError) {
    let name = |index: usize| {
        master
            .slots
            .get(index)
            .map_or("?", |slot| slot.name.as_str())
    };
    match error {
        GeometryError::Degenerate(index) => loader.refuse(
            &format!("{path}.slots.{}.region", name(index)),
            value(String::from("the region has no area"), REGION_HELP),
        ),
        GeometryError::OutsidePage(index) => loader.refuse(
            &format!("{path}.slots.{}.region", name(index)),
            Fault {
                code: Code::RegionOutsidePage,
                message: format!("the slot `{}` leaves the page", name(index)),
                help: INSIDE_HELP,
            },
        ),
        GeometryError::Overlap(first, second) => loader.related(
            &loader.overlap_field(path, name(second)),
            &loader.overlap_field(path, name(first)),
            Fault {
                code: Code::RegionOverlap,
                message: format!("the slots `{}` and `{}` overlap", name(first), name(second)),
                help: "move or shrink one region so they share no interior, or set `layer = \"back\"` on a backdrop",
            },
        ),
    }
}

fn geometry_faults(loader: &mut Loader<'_>, path: &str, master: &Master, count: usize) {
    let page = loader.page;
    for error in slot_errors(page, &master.slots, count) {
        slot_error(loader, path, master, error);
    }
    for (index, decor) in master.decor.iter().enumerate() {
        match geometry_rules::validate(page, &[decor.region()]) {
            Ok(()) | Err(GeometryError::Overlap(..)) => {}
            Err(GeometryError::Degenerate(_)) => loader.refuse(
                &format!("{path}.decor[{index}].region"),
                value(String::from("the region has no area"), REGION_HELP),
            ),
            Err(GeometryError::OutsidePage(_)) => loader.refuse(
                &format!("{path}.decor[{index}].region"),
                Fault {
                    code: Code::RegionOutsidePage,
                    message: format!("the decor {index} leaves the page"),
                    help: INSIDE_HELP,
                },
            ),
        }
    }
}

/// The grammar of a master as the binder sees it, in a form two masters can be compared by.
/// Whether two masters are one master under two names: the same slots in the same order, and the same decor.
///
/// Two masters that bind alike but lay out apart, as a picture on the left and on the right, are distinct.
fn same_master(master: &Master, other: &Master) -> bool {
    master.slots == other.slots && master.decor == other.decor
}

fn ambiguity_fault(loader: &mut Loader<'_>, masters: &[Master]) {
    for (index, master) in masters.iter().enumerate() {
        for other in masters.iter().skip(index.saturating_add(1)) {
            if same_master(master, other) {
                let fault = conflict(
                    format!(
                        "the masters `{}` and `{}` bind and lay out every slide the same way",
                        master.name, other.name
                    ),
                    "make a slot differ in what it binds, accepts, requires, holds, or where it lies, or merge the masters",
                );
                let path = format!("masters.{}", other.name);
                if loader.has_parent() {
                    loader.related(&path, &format!("masters.{}", master.name), fault);
                } else {
                    loader.named("masters", other.name.as_str(), |reader| {
                        reader.bad_name(&path, fault);
                    });
                }
            }
        }
    }
}

fn master(loader: &mut Loader<'_>, name: &str, raw: &toml::Value) -> Option<Master> {
    let path = format!("masters.{name}");
    let master_name = loader.identifier(&path, name);
    let section: MasterSection = loader.section(&path, raw, "master")?;
    let mut slots = Vec::new();
    let slots_path = format!("{path}.slots");
    for (slot_name, slot_value) in &section.slots {
        let read = loader.named(&slots_path, slot_name, |loader| {
            let slot_path = format!("{slots_path}.{slot_name}");
            let slot_section = loader.section(&slot_path, slot_value, "slot")?;
            slot(loader, &slot_path, slot_name, &slot_section)
        });
        if let Some(found) = read {
            slots.push(found);
        }
    }
    let mut decors = Vec::new();
    for (index, decor_section) in section.decor.iter().enumerate() {
        if let Some(found) = decor(loader, &format!("{path}.decor[{index}]"), decor_section) {
            decors.push(found);
        }
    }
    let count = section.slots.len();
    let within_limit = count <= MAX_SLOTS;
    if !within_limit {
        let first_extra = loader
            .locations
            .as_ref()
            .and_then(|source| source.key_at(&slots_path, MAX_SLOTS));
        loader.refuse_at(
            &slots_path,
            Fault {
                code: Code::LimitExceeded,
                message: format!(
                    "master `{name}` declares {count} slots, beyond the limit of {MAX_SLOTS}"
                ),
                help: "combine slots or remove unused slots from the master",
            },
            first_extra,
        );
    }
    if section.slots.is_empty() {
        loader.refuse_at(
            &path,
            Fault {
                code: Code::NoMasterOrSlot,
                message: String::from("the master has no slot"),
                help: "give the master at least one slot",
            },
            loader.last_removal(&slots_path),
        );
    }
    if slots.is_empty() {
        return None;
    }
    let master = Master {
        name: master_name?,
        slots,
        decor: decors,
    };
    bindings_fault(loader, &path, &master);
    geometry_faults(loader, &path, &master, count);
    within_limit.then_some(master)
}

/// Explicit colors take precedence over palette roles in the same file.
fn layer_colors(
    loader: &mut Loader<'_>,
    entries: &BTreeMap<String, String>,
    palette: Option<&PaletteSection>,
) -> Vec<(StyleName, Color)> {
    let mut colors = Vec::new();
    for (name, text) in entries {
        let path = format!("colors.{name}");
        let (named, color) = loader.named("colors", name, |reader| {
            (reader.style_name(&path, name), reader.color(&path, text))
        });
        if let (Some(named), Some(color)) = (named, color) {
            colors.push((named, color));
        }
    }
    if let Some(section) = palette
        && let Some(grown) = grown_palette(loader, section)
    {
        for (role, color) in grown.roles() {
            if let Ok(name) = StyleName::new(role)
                && !colors.iter().any(|(known, _)| *known == name)
            {
                colors.push((name, color));
            }
        }
    }
    colors
}

/// Replacing a color keeps its position in the resolved parent palette.
fn all_colors(
    loader: &mut Loader<'_>,
    file: &ThemeFile,
    child: Option<&crate::schema::ChildTheme>,
    child_colors: Option<&mut BTreeSet<StyleName>>,
) -> Vec<(StyleName, Color)> {
    let mut colors = layer_colors(loader, &file.colors, file.palette.as_ref());
    if let Some(child) = child {
        let mut overrides: BTreeMap<_, _> =
            layer_colors(loader, &child.colors, child.palette.as_ref())
                .into_iter()
                .collect();
        if let Some(changed) = child_colors {
            changed.extend(overrides.keys().cloned());
        }
        for (name, color) in &mut colors {
            if let Some(replacement) = overrides.remove(name) {
                *color = replacement;
            }
        }
        colors.extend(overrides);
    }
    loader.colors = colors
        .iter()
        .map(|(color_name, _)| color_name.clone())
        .collect();
    colors
}

/// The palette `section` grows: from a seed color or a carried name, in its mode, under its harmony.
fn grown_palette(loader: &mut Loader<'_>, section: &PaletteSection) -> Option<Palette> {
    let carried = match (&section.seed, &section.name) {
        (Some(_), None) | (None, Some(_)) => section.name.as_ref().and_then(|name| {
            let found = palette_rules::curated(name);
            if found.is_none() {
                let names: Vec<&str> = palette_rules::CURATED
                    .iter()
                    .map(|named| named.name)
                    .collect();
                let diagnostic = Diagnostic::new(
                    Code::ThemeValue,
                    format!("`{name}` is not a palette the binary carries"),
                )
                .help(format!("name one of {}", names.join(", ")));
                loader.report("palette.name", diagnostic, None);
            }
            found
        }),
        (Some(_), Some(_)) | (None, None) => {
            loader.refuse(
                "palette",
                value(
                    String::from("a palette grows from a seed or a name"),
                    "set exactly one of `seed`, a color, and `name`, a carried palette",
                ),
            );
            return None;
        }
    };
    let seed = match &section.seed {
        Some(text) => Seed::of(loader.color("palette.seed", text)?),
        None => carried.map(|named| named.seed),
    }?;
    let mode = match &section.mode {
        Some(text) => mode(loader, text)?,
        None => carried.map_or(Mode::Light, |named| named.mode),
    };
    let harmony = match &section.harmony {
        Some(text) => harmony(loader, text)?,
        None => carried.map_or(Harmony::Complementary, |named| named.harmony),
    };
    let grown = palette_rules::palette(seed, mode, harmony);
    if grown.is_none() {
        loader.diagnostics.push(Diagnostic::new(
            Code::Internal,
            String::from("the palette could not be grown from its seed"),
        ));
    }
    grown
}

fn mode(loader: &mut Loader<'_>, text: &str) -> Option<Mode> {
    let found = Mode::from_name(text);
    if found.is_none() {
        loader.refuse(
            "palette.mode",
            value(
                format!("`{text}` is not a palette mode"),
                "write `light` or `dark`",
            ),
        );
    }
    found
}

fn harmony(loader: &mut Loader<'_>, text: &str) -> Option<Harmony> {
    let found = Harmony::from_name(text);
    if found.is_none() {
        loader.refuse(
            "palette.harmony",
            value(
                format!("`{text}` is not a harmony"),
                "write `mono`, `analogous`, `complementary`, `split`, or `triadic`",
            ),
        );
    }
    found
}

/// The text styles of the file, each at or above the minimum size.
fn text_styles(
    loader: &mut Loader<'_>,
    file: &ThemeFile,
    min_size: Option<Length>,
    inherited: Option<&FontSpec>,
) -> Vec<(StyleName, TextStyle)> {
    let selected = inherited.or(file.typography.font.as_ref());
    let default = selected.and_then(|font| loader.stack("typography.font", font));
    let mut styles = Vec::new();
    for (name, section) in &file.text {
        let path = format!("text.{name}");
        let (named, style) = loader.named("text", name, |reader| {
            let font = if let Some(spec) = &section.font {
                reader.stack(&format!("{path}.font"), spec)
            } else if selected.is_some() {
                default.clone()
            } else {
                reader.refuse(
                    &format!("{path}.font"),
                    Fault {
                        code: Code::ThemeSchema,
                        message: format!("the text style `{name}` has no font"),
                        help: "set `font` in the style or set `typography.font` for the theme",
                    },
                );
                None
            };
            (
                reader.style_name(&path, name),
                text_style(reader, &path, section, font),
            )
        });
        if let (Some(named), Some(style)) = (named, style) {
            if let Some(min_size) = min_size
                && style.size < min_size
            {
                loader.refuse(
                    &format!("{path}.size"),
                    Fault {
                        code: Code::BelowMinimumSize,
                        message: format!("the text style `{named}` is set below the minimum size"),
                        help: "set the size at or above `typography.min_size`, or lower the minimum",
                    },
                );
            }
            styles.push((named, style));
        }
    }
    styles
}

fn masters(loader: &mut Loader<'_>, file: &ThemeFile) -> Vec<Master> {
    let mut masters = Vec::new();
    for (name, raw) in &file.masters {
        if let Some(found) = loader.named("masters", name, |loader| master(loader, name, raw)) {
            masters.push(found);
        }
    }
    if file.masters.is_empty() {
        loader.refuse_at(
            "masters",
            Fault {
                code: Code::NoMasterOrSlot,
                message: String::from("the theme has no master"),
                help: "define at least one master with a slot",
            },
            loader.last_removal("masters"),
        );
    }
    ambiguity_fault(loader, &masters);
    masters
}

/// The theme `file` describes, or every diagnostic that keeps it from being one.
///
/// # Errors
///
/// Returns every refused value, undefined reference, binding conflict, and geometry fault of the file.
pub fn build(file: &ThemeFile) -> Result<Theme, Vec<Diagnostic>> {
    build_at(file, None, None, None)
}

pub(crate) fn build_at(
    file: &ThemeFile,
    at: Option<Locations<'_>>,
    child: Option<&crate::schema::ChildTheme>,
    child_colors: Option<&mut BTreeSet<StyleName>>,
) -> Result<Theme, Vec<Diagnostic>> {
    let mut loader = Loader {
        locations: at,
        ..Loader::default()
    };
    let name = loader.identifier("theme.name", &file.theme.name);
    let width = loader.points("page.width", &file.page.width);
    let height = loader.points("page.height", &file.page.height);
    if let (Some(width), Some(height)) = (width, height) {
        loader.page = Size { width, height };
        if let Some(layout) = &file.layout {
            loader.read_grid(layout);
        }
    }
    let colors = all_colors(&mut loader, file, child, child_colors);
    for style_key in file.text.keys() {
        if let Ok(style) = StyleName::new(style_key) {
            loader.styles.push(style);
        }
    }
    let background = loader.color_ref("page.background", &file.page.background);
    let typography = typography(&mut loader, &file.typography);
    let min_size = typography.as_ref().map(|typography| typography.min_size);
    let inherited = child.and_then(|layer| layer.typography.font.as_ref());
    let text = text_styles(&mut loader, file, min_size, inherited);
    let inline = inline(&mut loader, &file.inline);
    let lists = lists(&mut loader, &file.lists);
    let code = code(&mut loader, &file.code, min_size);
    let tables = tables(&mut loader, &file.tables);
    let quotes = quotes(&mut loader, &file.quotes);
    let mut fonts = Vec::new();
    for (index, section) in file.fonts.iter().enumerate() {
        if let Some(found) = font(&mut loader, index, section) {
            fonts.push(found);
        }
    }
    let masters = if width.is_some() && height.is_some() {
        masters(&mut loader, file)
    } else {
        Vec::new()
    };
    if !loader.diagnostics.is_empty() {
        return Err(loader.diagnostics);
    }
    let (
        Some(name),
        Some(background),
        Some(typography),
        Some(inline),
        Some(lists),
        Some(code),
        Some(tables),
        Some(quotes),
    ) = (
        name, background, typography, inline, lists, code, tables, quotes,
    )
    else {
        return Err(vec![Diagnostic::new(
            Code::Internal,
            String::from("the theme loader refused a value without reporting it"),
        )]);
    };
    Ok(Theme {
        name,
        page: Page {
            size: loader.page,
            background,
        },
        colors,
        typography,
        text,
        inline,
        lists,
        code,
        tables,
        quotes,
        fonts,
        masters,
    })
}

#[cfg(test)]
mod tests {
    use super::{Code, Loader, Size, ThemeFile, build, master};

    #[test]
    fn a_master_needs_at_least_one_resolved_slot() {
        for (definition, expected) in [
            ("[slots]", Code::NoMasterOrSlot),
            ("[slots.body]\nbinds = false", Code::ThemeSchema),
        ] {
            let mut loader = Loader {
                locations: None,
                diagnostics: Vec::new(),
                colors: Vec::new(),
                styles: Vec::new(),
                page: Size::default(),
            };
            let raw: toml::Value = toml::from_str(definition).unwrap();
            assert!(master(&mut loader, "page", &raw).is_none());
            assert_eq!(loader.diagnostics.len(), 1);
            assert_eq!(loader.diagnostics[0].code, expected);
        }
    }

    #[test]
    fn a_theme_without_source_keeps_the_reason_a_master_has_no_slots() {
        for (definition, expected) in [
            ("[slots]", Code::NoMasterOrSlot),
            ("[slots.body]\nbinds = false", Code::ThemeSchema),
        ] {
            let text = include_str!("../../../fuzz/corpus/theme_toml/minimal.toml");
            let mut file: ThemeFile = toml::from_str(text).unwrap();
            let raw = toml::from_str(definition).unwrap();
            file.masters.clear();
            file.masters.insert(String::from("page"), raw);
            let diagnostics = build(&file).unwrap_err();
            assert_eq!(diagnostics.len(), 1);
            assert_eq!(diagnostics[0].code, expected);
            assert!(diagnostics[0].primary.is_none());
        }
    }
}
