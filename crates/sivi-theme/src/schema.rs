//! The shape of a theme file as TOML spells it, before any value is read into the model.
//!
//! Every table refuses unknown keys, so a misspelled key is a schema error with its position.

use serde::Deserialize;
use std::collections::BTreeMap;

/// The schema version this reader understands.
pub const SCHEMA: u32 = 1;

/// The settings a child supplies on top of one bundled theme.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChildTheme {
    pub(crate) schema: u32,
    pub(crate) extends: String,
    pub(crate) layout: Option<ChildLayout>,
    #[serde(default)]
    pub(crate) colors: BTreeMap<String, String>,
    pub(crate) palette: Option<PaletteSection>,
    #[serde(default)]
    pub(crate) typography: ChildTypography,
    #[serde(default)]
    pub(crate) tables: ChildTables,
    #[serde(default)]
    pub(crate) text: BTreeMap<String, ChildTextStyle>,
    #[serde(default)]
    pub(crate) masters: toml::Table,
}

#[derive(Debug, Deserialize)]
enum Removed {
    #[serde(rename = "none")]
    None,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Change<T> {
    Remove(Removed),
    Set(T),
}

impl<T> Change<T> {
    fn into_value(self) -> Option<T> {
        match self {
            Self::Remove(Removed::None) => None,
            Self::Set(value) => Some(value),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChildLayout {
    margin_x: Option<Change<String>>,
    gutter: Option<Change<String>>,
    columns: Option<Change<u32>>,
    #[serde(default)]
    areas: BTreeMap<String, Change<AreaSection>>,
}

impl ChildLayout {
    pub(crate) fn apply_to(self, layout: &mut LayoutSection) {
        if let Some(change) = self.columns {
            layout.columns = change.into_value();
        }
        if let Some(change) = self.gutter {
            layout.gutter = change.into_value();
        }
        if let Some(change) = self.margin_x {
            layout.margin_x = change.into_value();
        }
        for (name, change) in self.areas {
            match change {
                Change::Remove(Removed::None) => {
                    layout.areas.remove(&name);
                }
                Change::Set(area) => {
                    layout.areas.insert(name, area);
                }
            }
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChildTables {
    text: Option<String>,
    header_weight: Option<u16>,
    rule: Option<String>,
    padding: Option<String>,
    gutter: Option<String>,
    rule_width: Option<String>,
}

impl ChildTables {
    pub(crate) fn apply_to(self, table: &mut TablesSection) {
        if let Some(value) = self.text {
            table.text = value;
        }
        if let Some(value) = self.header_weight {
            table.header_weight = value;
        }
        if let Some(value) = self.rule {
            table.rule = value;
        }
        if let Some(value) = self.padding {
            table.padding = value;
        }
        if let Some(value) = self.gutter {
            table.gutter = (value != "none").then_some(value);
        }
        if let Some(value) = self.rule_width {
            table.rule_width = (value != "none").then_some(value);
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChildTextStyle {
    font: Option<FontSpec>,
    size: Option<String>,
    weight: Option<u16>,
    color: Option<String>,
    line_height: Option<f64>,
    align: Option<String>,
}

impl ChildTextStyle {
    pub(crate) fn resolve(
        self,
        parent: Option<TextSection>,
        has_default_font: bool,
    ) -> Result<TextSection, &'static str> {
        let mut style = if let Some(base) = parent {
            TextSection {
                font: self.font.or(base.font),
                size: self.size.unwrap_or(base.size),
                weight: self.weight.unwrap_or(base.weight),
                color: self.color.unwrap_or(base.color),
                line_height: self.line_height.unwrap_or(base.line_height),
                align: self.align.or(base.align),
            }
        } else {
            TextSection {
                font: self.font,
                size: self.size.ok_or("size")?,
                weight: self.weight.ok_or("weight")?,
                color: self.color.ok_or("color")?,
                line_height: self.line_height.ok_or("line_height")?,
                align: self.align,
            }
        };
        if style.font.is_none() && !has_default_font {
            return Err("font");
        }
        style.align = style.align.filter(|name| name != "none");
        Ok(style)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChildTypography {
    pub(crate) font: Option<FontSpec>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutSection {
    pub columns: Option<u32>,
    pub margin_x: Option<String>,
    pub gutter: Option<String>,
    #[serde(default)]
    pub areas: BTreeMap<String, AreaSection>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaSection {
    pub columns: [u32; 2],
    pub y: String,
    pub height: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeFile {
    pub schema: u32,
    pub theme: ThemeSection,
    pub page: PageSection,
    pub layout: Option<LayoutSection>,
    /// The colors by name; a theme that grows a palette may leave this out and name the palette's roles.
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    /// The palette the theme grows its colors from, behind any color named above.
    pub palette: Option<PaletteSection>,
    pub typography: TypographySection,
    pub text: BTreeMap<String, TextSection>,
    pub inline: InlineSection,
    pub lists: ListsSection,
    pub code: CodeSection,
    pub tables: TablesSection,
    pub quotes: QuotesSection,
    #[serde(default)]
    pub fonts: Vec<FontSection>,
    /// The masters by name, in declaration order.
    pub masters: toml::Table,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeSection {
    pub name: String,
}

/// The seed a palette grows from: a color, or the name of a carried palette, with the mode and the harmony beside it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaletteSection {
    pub seed: Option<String>,
    pub name: Option<String>,
    pub mode: Option<String>,
    pub harmony: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageSection {
    pub width: String,
    pub height: String,
    pub background: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypographySection {
    pub font: Option<FontSpec>,
    pub min_size: String,
    pub paragraph_gap: String,
    #[serde(default)]
    pub fallback: Vec<String>,
}

/// One family, or the families a run of text falls through, the first for every glyph it has.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum FontSpec {
    One(String),
    Many(Vec<String>),
}

impl FontSpec {
    /// The families in order.
    #[must_use]
    pub fn families(&self) -> Vec<&str> {
        match self {
            Self::One(family) => vec![family.as_str()],
            Self::Many(families) => families.iter().map(String::as_str).collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextSection {
    pub font: Option<FontSpec>,
    pub size: String,
    pub weight: u16,
    pub color: String,
    pub line_height: f64,
    pub align: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkSection {
    pub style: Option<String>,
    pub color: Option<String>,
    pub weight: Option<u16>,
    pub font: Option<FontSpec>,
    pub background: Option<String>,
    pub marker: Option<MarkerSection>,
    pub underline: Option<UnderlineSpec>,
}

/// A translucent band behind the text.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkerSection {
    pub color: String,
    pub opacity: Option<f64>,
    pub top: Option<String>,
    pub bottom: Option<String>,
    pub extent: Option<String>,
    pub radius: Option<String>,
}

/// `underline = true` for the plain line, `false` for none, or a table that shapes the line.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum UnderlineSpec {
    Plain(bool),
    Shaped(UnderlineSection),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnderlineSection {
    pub color: Option<String>,
    pub opacity: Option<f64>,
    pub thickness: Option<String>,
    pub offset: Option<String>,
    pub extent: Option<String>,
    #[serde(default)]
    pub behind: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InlineSection {
    pub emphasis: MarkSection,
    pub strong: MarkSection,
    pub code: MarkSection,
    pub link: MarkSection,
    /// The mark of `==text==`.
    pub mark: MarkSection,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListsSection {
    pub bullets: Vec<String>,
    pub ordered: String,
    pub indent: String,
    pub gap: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeSection {
    pub font: FontSpec,
    pub size: String,
    pub line_height: f64,
    pub background: String,
    pub padding: String,
    pub highlight: bool,
    pub tab_width: u8,
    /// The slug of a carried scheme, whose colors replace `background` and the style's color.
    pub theme: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TablesSection {
    pub text: String,
    pub header_weight: u16,
    pub rule: String,
    pub padding: String,
    pub gutter: Option<String>,
    pub rule_width: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuotesSection {
    pub bar: String,
    pub bar_width: String,
    pub indent: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontSection {
    pub family: String,
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MasterSection {
    /// The slots by name, in declaration order.
    pub slots: toml::Table,
    #[serde(default)]
    pub decor: Vec<DecorSection>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RegionSection {
    pub x: String,
    pub y: String,
    pub width: String,
    pub height: String,
}

/// A slot can keep a named area's height and choose a different span of columns.
#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum SlotRegion {
    Absolute(RegionSection),
    Named(String),
    Span { area: String, columns: [u32; 2] },
}

/// Keep a section in the layout when an optional string has the wrong type.
/// Dropping the slot would also report a gap in the section numbers.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum SlotString {
    Text(String),
    Invalid(serde::de::IgnoredAny),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotSection {
    pub binds: String,
    pub section: Option<u32>,
    #[serde(default)]
    pub accepts: Vec<String>,
    #[serde(default)]
    pub required: bool,
    pub follows: Option<String>,
    pub region: SlotRegion,
    pub text: String,
    pub heading_style: Option<SlotString>,
    pub gap: Option<SlotString>,
    pub valign: Option<String>,
    pub align: Option<String>,
    pub max_blocks: Option<u32>,
    pub max_depth: Option<u32>,
    /// `front` with the content, or `back` as a backdrop the other slots may cover.
    pub layer: Option<String>,
    /// How an image that fills the slot alone is shown.
    pub image: Option<ImageSection>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageSection {
    pub fit: Option<String>,
    pub radius: Option<String>,
    pub shadow: Option<ShadowSpec>,
    pub scrim: Option<ScrimSection>,
}

/// `shadow = true` for the soft shadow as the theme defaults it, `false` for none, or a table that shapes it.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum ShadowSpec {
    Plain(bool),
    Shaped(ShadowSection),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowSection {
    pub color: Option<String>,
    pub opacity: Option<f64>,
    pub offset: Option<String>,
}

/// A translucent gradient over the image from one edge, for text set over it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScrimSection {
    pub color: String,
    pub opacity: Option<f64>,
    pub from: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecorSection {
    pub kind: String,
    pub region: RegionSection,
    pub color: Option<String>,
    pub path: Option<String>,
    pub text: Option<String>,
    pub align: Option<String>,
    pub format: Option<String>,
    pub field: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DecorKind {
    Rect,
    Image,
    PageNumber,
    Field,
}

impl DecorSection {
    pub(super) fn kind(&self) -> Option<DecorKind> {
        match self.kind.as_str() {
            "rect" => Some(DecorKind::Rect),
            "image" => Some(DecorKind::Image),
            "page_number" => Some(DecorKind::PageNumber),
            "field" => Some(DecorKind::Field),
            _ => None,
        }
    }

    pub(super) fn misplaced(&self, kind: DecorKind) -> impl Iterator<Item = &'static str> {
        use DecorKind::{Field, Image, PageNumber, Rect};
        let text = matches!(kind, Field | PageNumber);
        [
            ("color", self.color.is_some() && kind != Rect),
            ("path", self.path.is_some() && kind != Image),
            ("text", self.text.is_some() && !text),
            ("align", self.align.is_some() && !text),
            ("format", self.format.is_some() && kind != PageNumber),
            ("field", self.field.is_some() && kind != Field),
        ]
        .into_iter()
        .filter_map(|(key, invalid)| invalid.then_some(key))
    }
}

#[cfg(test)]
mod region;

#[cfg(test)]
mod tests {
    use super::region;
    use serde_json::Value;

    const THEME_SCHEMA: &str = include_str!("../../../docs/schema/theme-1.json");

    fn ordered(mut definition: Value) -> Value {
        definition["required"]
            .as_array_mut()
            .unwrap()
            .sort_unstable_by(|a, b| a.as_str().cmp(&b.as_str()));
        definition
    }

    #[test]
    fn the_reader_and_schema_agree_on_absolute_regions() {
        let mut schema: Value = serde_json::from_str(THEME_SCHEMA).unwrap();
        let definitions = &mut schema["definitions"];
        assert_eq!(definitions["along"]["type"], "string");
        assert!(definitions["along"]["pattern"].is_string());
        assert_eq!(
            ordered(region::definition()),
            ordered(definitions["region"].take())
        );
    }
}
