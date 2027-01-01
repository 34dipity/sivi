//! The theme loader of sivi.
//!
//! It validates theme files and reads each font family, weight range, and style.

pub mod catalog;
pub mod design;
pub mod faces;
mod inheritance;
pub mod load;
mod locations;
pub mod schema;
pub mod schemes;
mod settings;

pub use settings::Setting;
pub mod units;

pub use locations::FontLocations;
use serde::Deserialize;
use serde::de::IntoDeserializer;
use sivi_core::diagnostic::{Code, Diagnostic};
use sivi_core::theme::Theme;
use std::ops::Range;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

struct LineStarts(Vec<usize>);

struct Declaration<'src> {
    path: String,
    key: Range<usize>,
    value: &'src Spanned<DeValue<'src>>,
}

struct MasterSources<'src> {
    original: Option<Spanned<DeValue<'src>>>,
    parent: &'static str,
    lines: LineStarts,
    resolved: DeTable<'src>,
}
struct Locations<'src> {
    masters: Option<&'src MasterSources<'src>>,
    declaration: Option<Declaration<'src>>,
    lines: &'src LineStarts,
    table: &'src DeTable<'src>,
}

/// The themes the binary carries, as their files spell them.
pub const PLAIN: &str = include_str!("../../../themes/plain/theme.toml");
pub const BLANK: &str = include_str!("../../../themes/blank/theme.toml");
pub const EDITORIAL: &str = include_str!("../../../themes/editorial/theme.toml");
pub const STUDIO: &str = include_str!("../../../themes/studio/theme.toml");

/// The name of the theme a deck takes when it names none.
pub const PLAIN_NAME: &str = "plain";

/// A theme the binary carries: its name, its text, and one line on its character.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Builtin {
    pub name: &'static str,
    pub text: &'static str,
    pub summary: &'static str,
}

/// Every theme the binary carries, in the order the listing shows them.
pub const BUILTINS: [Builtin; 4] = [
    Builtin {
        name: PLAIN_NAME,
        text: PLAIN,
        summary: "BIZ UDPGothic on white paper with a blue accent, the default",
    },
    Builtin {
        name: "blank",
        text: BLANK,
        summary: "a white page and black ink with nothing drawn that the deck did not write",
    },
    Builtin {
        name: "editorial",
        text: EDITORIAL,
        summary: "Shippori Mincho and Playfair Display on warm paper, thin rules, and a vermilion marker",
    },
    Builtin {
        name: "studio",
        text: STUDIO,
        summary: "Zen Kaku Gothic New and Montserrat on deep navy with an electric mint accent",
    },
];

/// How many masters every carried theme has, each under the same name across the themes.
pub const MASTERS: usize = 15;

/// The most bytes a theme file may hold.
pub const THEME_LIMIT: usize = 1024 * 1024;

/// The text of the theme the binary carries under `name`, if any.
#[must_use]
pub fn builtin(name: &str) -> Option<&'static str> {
    BUILTINS
        .iter()
        .find(|theme| theme.name == name)
        .map(|theme| theme.text)
}

fn toml_error(lines: &LineStarts, code: Code, error: &toml::de::Error) -> Diagnostic {
    let diagnostic = Diagnostic::new(
        code,
        format!("the theme file cannot be read: {}", error.message()),
    );
    lines.locate(diagnostic, error.span()).help(String::from(
        "see the theme format for the keys and values of a theme file",
    ))
}

struct Layers<'src> {
    masters: Option<MasterSources<'src>>,
    file: schema::ThemeFile,
    child: Option<schema::ChildTheme>,
    fonts: FontLocations,
}
fn layers<'src>(
    table: &Spanned<DeTable<'src>>,
    lines: &LineStarts,
) -> Result<Layers<'src>, Vec<Diagnostic>> {
    let schema_error = |error| vec![toml_error(lines, Code::ThemeSchema, &error)];
    let source = Locations::new(lines, table.get_ref());
    let input = table.clone().into_deserializer();
    let Some(parent) = table.get_ref().get("extends") else {
        let file = schema::ThemeFile::deserialize(input).map_err(schema_error)?;
        let fonts = FontLocations::read(&file, &source);
        return Ok(Layers {
            file,
            child: None,
            masters: None,
            fonts,
        });
    };
    let mut child = schema::ChildTheme::deserialize(input).map_err(schema_error)?;
    let at_parent = |error| vec![lines.locate(error, Some(parent.span()))];
    let base = BUILTINS
        .iter()
        .find(|item| item.name == child.extends)
        .ok_or_else(|| {
            at_parent(
                Diagnostic::new(
                    Code::UnknownTheme,
                    format!("no built-in theme is named `{}`", child.extends),
                )
                .help(String::from("choose a parent from `sivi theme list`")),
            )
        })?;
    let broken = |error: toml::de::Error| {
        at_parent(
            Diagnostic::new(
                Code::ThemeSchema,
                format!("cannot read the built-in theme `{}`", child.extends),
            )
            .note(error.to_string()),
        )
    };
    let mut root = DeTable::parse(base.text).map_err(broken)?;
    let mut original = None;
    if !child.masters.is_empty()
        && let Some(changes) = table.get_ref().get("masters")
        && let Some(masters) = root.get_mut().get_mut("masters")
    {
        original = Some(masters.clone());
        MasterSources::merge(masters, changes).map_err(|range| {
            let error = Diagnostic::new(
                Code::ThemeSchema,
                String::from("the parent does not declare the setting marked for removal"),
            )
            .help(String::from("check the name or omit the removal"));
            vec![lines.locate(error, Some(range))]
        })?;
    }
    let mut file =
        schema::ThemeFile::deserialize(root.clone().into_deserializer()).map_err(broken)?;
    let starts = LineStarts::new(base.text);
    let fonts = FontLocations::read(&file, &Locations::new(&starts, root.get_ref()));
    inherit_text(&mut file, &mut child, &source)?;
    std::mem::take(&mut child.tables).apply_to(&mut file.tables);
    if let Some(layout) = child.layout.take() {
        layout.apply_to(
            file.layout
                .get_or_insert_with(schema::LayoutSection::default),
        );
    }
    let fonts = fonts.inherited(
        base.name,
        lines.span(parent.span()),
        FontLocations::read(&file, &source),
    );
    Ok(Layers {
        file,
        masters: Some(MasterSources {
            original,
            parent: base.name,
            lines: starts,
            resolved: root.into_inner(),
        }),
        child: Some(child),
        fonts,
    })
}

fn inherit_text(
    file: &mut schema::ThemeFile,
    child: &mut schema::ChildTheme,
    source: &Locations<'_>,
) -> Result<(), Vec<Diagnostic>> {
    if child.typography.font.is_some() {
        for style in file.text.values_mut() {
            style.font = None;
        }
    }
    let has_default_font = child.typography.font.is_some() || file.typography.font.is_some();
    let mut missing = Vec::new();
    for (name, patch) in std::mem::take(&mut child.text) {
        match patch.resolve(file.text.remove(&name), has_default_font) {
            Ok(style) => {
                file.text.insert(name, style);
            }
            Err(key) => {
                let path = format!("text.{name}");
                let range = source.named("text", &name).and_then(|s| s.key(&path));
                let problem = Diagnostic::new(
                    Code::ThemeSchema,
                    format!("the text style `{name}` lacks `{key}`"),
                )
                .note(format!("at `{path}` in the theme"))
                .help(if key == "font" {
                    format!("set `font` under `text.{name}` or set `typography.font`")
                } else {
                    format!(
                        "set `{key}` under `text.{name}` or use a style from `{}`",
                        child.extends
                    )
                });
                missing.push(source.lines.locate(problem, range));
            }
        }
    }
    if !missing.is_empty() {
        sivi_core::diagnostic::sort_by_position(&mut missing);
        return Err(missing);
    }

    Ok(())
}

/// The theme `text` describes, or every diagnostic that keeps it from being one.
///
/// # Errors
///
/// Returns a syntax or schema diagnostic, or every value, reference, binding, and geometry fault of the file.
pub fn parse(text: &str) -> Result<Theme, Vec<Diagnostic>> {
    parse_with_locations(text).map(|(theme, _)| theme)
}
/// Read a theme and keep the declarations needed to check its fonts.
///
/// # Errors
///
/// Returns the same diagnostics as [`parse`].
pub fn parse_with_locations(text: &str) -> Result<(Theme, FontLocations), Vec<Diagnostic>> {
    inspect(text, None)
}

/// Read a theme and optionally append each setting and its source to `rows`.
///
/// # Errors
///
/// Returns the same diagnostics as [`parse`].
pub fn inspect(
    text: &str,
    rows: Option<&mut Vec<Setting>>,
) -> Result<(Theme, FontLocations), Vec<Diagnostic>> {
    if text.len() > THEME_LIMIT {
        return Err(vec![
            Diagnostic::new(
                Code::LimitExceeded,
                format!(
                    "the theme holds {} bytes, beyond the limit of {THEME_LIMIT}",
                    text.len()
                ),
            )
            .help(String::from("move fonts and images out of the theme file")),
        ]);
    }
    let lines = LineStarts::new(text);
    let table =
        DeTable::parse(text).map_err(|error| vec![toml_error(&lines, Code::ThemeToml, &error)])?;
    let Layers {
        file,
        child,
        fonts,
        masters,
    } = layers(&table, &lines)?;
    let version = child.as_ref().map_or(file.schema, |over| over.schema);
    if version != schema::SCHEMA {
        let diagnostic = Diagnostic::new(
            Code::ThemeSchema,
            format!("the theme declares schema {version}, which this version does not read"),
        )
        .help(format!("set `schema = {}`", schema::SCHEMA));
        let range = table.get_ref().get("schema").map(Spanned::span);
        return Err(vec![lines.locate(diagnostic, range)]);
    }
    let locations = || Locations {
        masters: masters.as_ref(),
        ..Locations::new(&lines, table.get_ref())
    };
    let mut child_colors = std::collections::BTreeSet::new();
    let trace = rows.as_ref().map(|_| &mut child_colors);
    let theme =
        load::build_at(&file, Some(locations()), child.as_ref(), trace).map_err(|mut errors| {
            sivi_core::diagnostic::sort_by_position(&mut errors);
            errors
        })?;
    if let Some(rows) = rows {
        rows.extend(locations().settings(&file, &theme, &child_colors)?);
    }
    Ok((theme, fonts))
}

#[cfg(test)]
mod tests {
    use super::{BUILTINS, MASTERS, PLAIN, THEME_LIMIT, builtin, parse};
    use sivi_core::diagnostic::Code;
    use sivi_core::ir::BlockKind;
    use sivi_core::span::LineColumn;
    use sivi_core::text::Identifier;
    use sivi_core::theme::{Binding, Measure, StyleName, Thousandths, Weight};

    const PAGE_WIDTH_MILLIPOINTS: i64 = 960_000;
    const BODY_TOP_MILLIPOINTS: i64 = 156_000;
    const BODY_LINE_HEIGHT: Thousandths = Thousandths(1450);
    const PARAGRAPH_GAP: Thousandths = Thousandths(150);
    const BULLET_DEPTH: u32 = 2;
    const STRONG_WEIGHT: u16 = 700;

    fn codes(text: &str) -> Vec<Code> {
        match parse(text) {
            Ok(_) => Vec::new(),
            Err(diagnostics) => diagnostics.iter().map(|d| d.code).collect(),
        }
    }

    fn master_names(text: &str) -> Vec<String> {
        parse(text)
            .unwrap()
            .masters
            .iter()
            .map(|master| String::from(master.name.as_str()))
            .collect()
    }

    /// The masters every carried theme has, in order.
    const MASTER_NAMES: [&str; MASTERS] = [
        "title",
        "section",
        "bullets",
        "comparison",
        "figure",
        "quote",
        "code",
        "blank",
        "hero",
        "image-left",
        "image-right",
        "image-full",
        "grid-2",
        "grid-3",
        "statement",
    ];

    #[test]
    #[cfg_attr(miri, ignore = "the carried themes load in minutes under Miri")]
    fn every_carried_theme_reads_into_the_same_fifteen_masters_without_a_design_finding() {
        for theme in BUILTINS {
            assert_eq!(master_names(theme.text), MASTER_NAMES, "{}", theme.name);
            let loaded = parse(theme.text).unwrap();
            assert_eq!(loaded.name.as_str(), theme.name);
            assert_eq!(crate::design::lints(&loaded), Vec::new(), "{}", theme.name);
            assert_eq!(builtin(theme.name), Some(theme.text));
        }
        assert_eq!(builtin("other"), None);
    }

    #[test]
    fn the_theme_refuses_the_four_layout_estimates() {
        let header = "[masters.only.slots.body]";
        let with = |key: &str| SMALL.replace(header, &format!("{header}\n{key} = 2"));
        for key in ["max_items", "max_lines", "max_rows", "max_columns"] {
            let found = parse(&with(key)).err();
            let first = found.as_ref().and_then(|errors| errors.first());
            assert_eq!(first.map(|d| d.code), Some(Code::ThemeSchema), "{key}");
            let error = first.unwrap();
            assert!(error.message.contains("unknown field"), "{error:?}");
            assert!(error.message.contains(key), "{error:?}");
            assert_eq!(error.notes, ["at `masters.only.slots.body` in the theme"]);
            assert_eq!(error.helps.len(), 1);
        }
        for key in ["max_depth", "max_blocks"] {
            parse(&with(key)).unwrap();
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "the plain theme loads in minutes under Miri")]
    fn the_plain_theme_reads_into_its_masters_in_order() {
        assert_eq!(master_names(PLAIN), MASTER_NAMES);
        let theme = parse(PLAIN).unwrap();
        assert_eq!(theme.name.as_str(), "plain");
        assert_eq!(theme.page.size.width.millipoints(), PAGE_WIDTH_MILLIPOINTS);
        let bullets = theme.master(&Identifier::new("bullets").unwrap()).unwrap();
        assert_eq!(bullets.slots[0].name.as_str(), "title");
        assert_eq!(bullets.slots[0].binds, Binding::Title);
        assert_eq!(bullets.slots[1].binds, Binding::Flow);
        assert!(bullets.slots[1].accepts.contains(BlockKind::List));
        assert!(!bullets.slots[1].accepts.contains(BlockKind::Code));
        assert_eq!(bullets.slots[1].capacity.depth, Some(BULLET_DEPTH));
        assert_eq!(
            bullets.slots[1].region.origin.y.millipoints(),
            BODY_TOP_MILLIPOINTS
        );
        assert_eq!(bullets.decor.len(), 1);
        assert_eq!(builtin("plain"), Some(PLAIN));
        assert_eq!(builtin("other"), None);
    }

    #[test]
    #[cfg_attr(miri, ignore = "the plain theme loads in minutes under Miri")]
    fn the_plain_theme_sections_follows_and_styles_read_back() {
        let theme = parse(PLAIN).unwrap();
        let comparison = theme
            .master(&Identifier::new("comparison").unwrap())
            .unwrap();
        assert_eq!(comparison.slots[2].binds, Binding::Section(2));
        let figure = theme.master(&Identifier::new("figure").unwrap()).unwrap();
        assert_eq!(
            figure.slots[2].follows.as_ref().map(Identifier::as_str),
            Some("figure")
        );
        let body = theme.text_style(&StyleName::new("body").unwrap()).unwrap();
        assert_eq!(body.line_height, BODY_LINE_HEIGHT);
        assert_eq!(theme.typography.paragraph_gap, Measure::Em(PARAGRAPH_GAP));
        assert_eq!(
            theme.inline.strong.weight.map(Weight::value),
            Some(STRONG_WEIGHT)
        );
        assert!(theme.inline.link.underline.is_some());
    }

    #[test]
    fn a_theme_fault_has_a_different_span_from_the_same_bytes_in_a_deck() {
        for input in ["schema = 1\n[theme\n", "schema = 1\n\"海\" = 0\n"] {
            let errors = parse(input).unwrap_err();
            let span = errors[0].primary.as_ref().unwrap().span;
            assert_eq!(span.start.line, 2);
            let deck = sivi_core::span::Span::new(span.start, span.end);
            assert_ne!(span, deck);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "the plain theme loads in minutes under Miri")]
    fn syntax_and_schema_faults_are_told_apart_with_their_position() {
        let Err(syntax) = parse("schema = 1\n[theme\n") else {
            panic!("refused")
        };
        assert_eq!(syntax[0].code, Code::ThemeToml);
        assert_eq!(
            syntax[0]
                .primary
                .as_ref()
                .map(|label| label.span.start.line),
            Some(2)
        );
        let misspelled = PLAIN.replace("highlight = true", "highlite = true");
        let Err(unknown) = parse(&misspelled) else {
            panic!("refused")
        };
        assert_eq!(unknown[0].code, Code::ThemeSchema);
        assert!(unknown[0].primary.is_some());
        for (from, to, line, first, last) in [
            ("tab_width = 2", "tab_width = 256", 46, 13, 15),
            ("tab_width = 2", "tab_width = -1", 46, 13, 14),
            ("schema = 1", "schema = 2", 1, 10, 10),
        ] {
            let errors = parse(&SMALL.replace(from, to)).unwrap_err();
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].code, Code::ThemeSchema, "{to}");
            let span = errors[0].primary.as_ref().unwrap().span;
            assert_eq!(span.start, LineColumn::new(line, first));
            assert_eq!(span.end, LineColumn::new(line, last));
        }
        let lines = super::LineStarts::new("ab\ncd");
        assert_eq!(lines.position(4), LineColumn::new(2, 2));
        assert_eq!(lines.position(0), LineColumn::new(1, 1));
    }

    /// Each case replaces a fragment of the plain theme and names the code and the path the loader reports.
    const FAULTS: [(&str, &str, Code, &str); 15] = [
        (
            "opacity = 0.5, top = \"bounds\"",
            "opacity = 1.5, top = \"bounds\"",
            Code::ThemeValue,
            "inline.mark.marker.opacity",
        ),
        (
            "top = \"bounds\", bottom = \"bounds\"",
            "top = \"roof\", bottom = \"bounds\"",
            Code::ThemeValue,
            "inline.mark.marker.top",
        ),
        (
            "link = { color = \"accent\", underline = true }",
            "link = { color = \"accent\", underline = { opacity = 0.5 } }",
            Code::ThemeValue,
            "inline.link.underline.opacity",
        ),
        (
            "size = \"24pt\"\nweight = 400\ncolor = \"ink\"\nline_height = 1.45\nalign = \"left\"\n\n[text.quote]",
            "size = \"24px\"\nweight = 400\ncolor = \"ink\"\nline_height = 1.45\nalign = \"left\"\n\n[text.quote]",
            Code::ThemeValue,
            "text.body.size",
        ),
        (
            "color = \"muted\"\nline_height = 1.2\nalign = \"left\"\n\n# The words set over a photograph",
            "color = \"mutted\"\nline_height = 1.2\nalign = \"left\"\n\n# The words set over a photograph",
            Code::UndefinedReference,
            "text.meta.color",
        ),
        (
            "height = \"324pt\" }\ntext = \"body\"",
            "height = \"324pt\" }\ntext = \"bodyy\"",
            Code::UndefinedReference,
            "masters.bullets.slots.body.text",
        ),
        (
            "size = \"18pt\"\nweight = 400\ncolor = \"muted\"\nline_height = 1.3\nalign = \"center\"",
            "size = \"12pt\"\nweight = 400\ncolor = \"muted\"\nline_height = 1.3\nalign = \"center\"",
            Code::BelowMinimumSize,
            "text.caption.size",
        ),
        (
            "region = { x = \"495pt\", y = \"156pt\", width = \"405pt\", height = \"324pt\" }",
            "region = { x = \"495pt\", y = \"156pt\", width = \"505pt\", height = \"324pt\" }",
            Code::RegionOutsidePage,
            "masters.comparison.slots.right.region",
        ),
        (
            "region = { x = \"495pt\", y = \"156pt\", width = \"405pt\", height = \"324pt\" }",
            "region = { x = \"400pt\", y = \"156pt\", width = \"405pt\", height = \"324pt\" }",
            Code::RegionOverlap,
            "masters.comparison.slots.right.region",
        ),
        (
            "section = 2",
            "section = 3",
            Code::BindingConflict,
            "masters.comparison",
        ),
        (
            "follows = \"figure\"",
            "follows = \"caption\"",
            Code::BindingConflict,
            "masters.figure.slots.caption.follows",
        ),
        (
            "follows = \"quote\"",
            "follows = \"nowhere\"",
            Code::BindingConflict,
            "masters.quote.slots.attribution.follows",
        ),
        (
            "binds = \"flow\"\naccepts = [\"code\"]",
            "binds = \"flow\"\naccepts = [\"kode\"]",
            Code::ThemeValue,
            "masters.code.slots.code.accepts[0]",
        ),
        (
            "format = \"{n}\"",
            "format = \"n\"",
            Code::ThemeValue,
            "masters.section.decor[0].format",
        ),
        (
            "weight = 700\ncolor = \"ink\"\nline_height = 1.2\nalign = \"left\"\n\n[text.title]",
            "weight = 950\ncolor = \"ink\"\nline_height = 1.2\nalign = \"left\"\n\n[text.title]",
            Code::ThemeValue,
            "text.display.weight",
        ),
    ];

    #[test]
    #[cfg_attr(miri, ignore = "the plain theme loads in minutes under Miri")]
    fn each_semantic_fault_is_named_by_its_path() {
        for (from, to, code, path) in FAULTS {
            assert!(PLAIN.contains(from), "{from:?} is in the plain theme");
            let text = PLAIN.replacen(from, to, 1);
            let Err(found) = parse(&text) else {
                panic!("{path}: accepted");
            };
            assert!(
                found
                    .iter()
                    .any(|d| d.code == code && d.notes.iter().any(|note| note.contains(path))),
                "{path}: {found:?}"
            );
        }
    }

    /// A theme of one master, which Miri interprets in seconds.
    const SMALL: &str = include_str!("../../../fuzz/corpus/theme_toml/minimal.toml");

    #[test]
    fn a_small_theme_loads_and_its_faulty_twin_is_refused() {
        let theme = parse(SMALL).unwrap();
        assert_eq!(theme.name.as_str(), "tiny");
        assert_eq!(theme.masters.len(), 1);
        assert_eq!(
            theme.masters[0].slots[0].region.size.width,
            theme.page.size.width
        );
        let faulty = SMALL.replacen("background = \"paper\"", "background = \"nothing\"", 1);
        assert_eq!(codes(&faulty), vec![Code::UndefinedReference]);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "the carried schemes are twenty times the plain theme, which parses in minutes under Miri"
    )]
    fn a_code_theme_names_a_carried_scheme_and_an_unknown_one_names_its_nearest() {
        let themed = SMALL.replacen("tab_width = 2", "tab_width = 2\ntheme = \"dracula\"", 1);
        let theme = parse(&themed).unwrap();
        let scheme = theme.code.theme.unwrap();
        assert_eq!(scheme.slug, "dracula");
        assert_eq!(scheme.name, "Dracula");
        assert!(parse(SMALL).unwrap().code.theme.is_none());
        let misspelled = SMALL.replacen("tab_width = 2", "tab_width = 2\ntheme = \"drakula\"", 1);
        let Err(found) = parse(&misspelled) else {
            panic!("accepted");
        };
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, Code::CodeThemeUnknown);
        assert!(
            found[0].helps.iter().any(|help| help.contains("`dracula`")),
            "{found:?}"
        );
        assert!(
            found[0]
                .notes
                .iter()
                .any(|note| note.contains("code.theme"))
        );
    }

    #[test]
    fn a_palette_grows_the_colors_behind_the_named_ones_and_each_fault_is_named() {
        use sivi_core::theme::{Color, StyleName};
        const COLORS: &str = "[colors]\npaper = \"#ffffff\"\nink = \"#000000\"";
        let seeded = SMALL.replacen(COLORS, "[palette]\nseed = \"#0b57d0\"", 1);
        let theme = parse(&seeded).unwrap();
        for role in [
            "paper",
            "ink",
            "muted",
            "rule",
            "code_bg",
            "accent",
            "accent2",
            "accent3",
            "highlight",
            "soft",
        ] {
            assert!(
                theme.color(&StyleName::new(role).unwrap()).is_some(),
                "{role}"
            );
        }
        let paper = theme.color(&StyleName::new("paper").unwrap()).unwrap();
        assert!(
            paper.red > 240 && paper.green > 240 && paper.blue > 240,
            "{paper:?}"
        );
        let overridden = SMALL.replacen(
            COLORS,
            "[palette]\nname = \"sakura\"\nmode = \"dark\"\n\n[colors]\nink = \"#102030\"",
            1,
        );
        let themed = parse(&overridden).unwrap();
        assert_eq!(
            themed.color(&StyleName::new("ink").unwrap()),
            Some(Color {
                red: 0x10,
                green: 0x20,
                blue: 0x30
            })
        );
        let dark_paper = themed.color(&StyleName::new("paper").unwrap()).unwrap();
        assert!(
            dark_paper.red < 80 && dark_paper.blue < 80,
            "{dark_paper:?}"
        );
        for (section, path) in [
            ("[palette]\nname = \"nowhere\"", "palette.name"),
            (
                "[palette]\nseed = \"#0b57d0\"\nname = \"sakura\"",
                "palette",
            ),
            ("[palette]\nmode = \"light\"", "palette"),
            (
                "[palette]\nseed = \"#0b57d0\"\nmode = \"dim\"",
                "palette.mode",
            ),
            (
                "[palette]\nseed = \"#0b57d0\"\nharmony = \"square\"",
                "palette.harmony",
            ),
            ("[palette]\nseed = \"blue\"", "palette.seed"),
        ] {
            let faulty = SMALL.replacen(COLORS, section, 1);
            let Err(found) = parse(&faulty) else {
                panic!("{path}: accepted");
            };
            assert!(
                found.iter().any(|d| d.code == Code::ThemeValue
                    && d.notes.iter().any(|note| note.contains(path))),
                "{path}: {found:?}"
            );
        }
    }

    #[test]
    fn a_mark_loads_its_band_and_its_line_with_their_defaults() {
        use sivi_core::length::Length;
        use sivi_core::theme::{BottomEdge, Marker, StyleName, Thousandths, TopEdge, Underline};
        let theme = parse(SMALL).unwrap();
        let ink = StyleName::new("ink").unwrap();
        assert_eq!(
            theme.inline.mark.marker,
            Some(Marker {
                color: ink.clone(),
                opacity: Thousandths(250),
                top: TopEdge::XHeight,
                bottom: BottomEdge::Baseline,
                extent: Length::from_millipoints(1_000),
                radius: Length::from_millipoints(2_000),
            })
        );
        assert_eq!(
            theme.inline.mark.underline,
            Some(Underline {
                color: Some(ink.clone()),
                opacity: Thousandths(400),
                thickness: Some(Length::from_millipoints(3_000)),
                offset: Some(Length::from_millipoints(2_000)),
                extent: Length::ZERO,
                behind: true,
            })
        );
        assert_eq!(theme.inline.link.underline, Some(Underline::default()));
        assert_eq!(theme.inline.strong.underline, None);
        let bare = SMALL.replacen(
            "mark = { marker = { color = \"ink\", opacity = 0.25, top = \"x-height\", bottom = \"baseline\", extent = \"1pt\", radius = \"2pt\" }, underline = { color = \"ink\", opacity = 0.4, thickness = \"3pt\", offset = \"2pt\", behind = true } }",
            "mark = { marker = { color = \"ink\" }, underline = false }",
            1,
        );
        let plainer = parse(&bare).unwrap();
        assert_eq!(
            plainer.inline.mark.marker,
            Some(Marker {
                color: ink,
                opacity: Thousandths::ONE,
                top: TopEdge::Ascender,
                bottom: BottomEdge::Descender,
                extent: Length::ZERO,
                radius: Length::ZERO,
            })
        );
        assert_eq!(plainer.inline.mark.underline, None);
        let bottomless = SMALL.replacen("bottom = \"baseline\"", "bottom = \"floor\"", 1);
        assert_eq!(codes(&bottomless), vec![Code::ThemeValue]);
        let clearer = SMALL.replacen("opacity = 0.4", "opacity = -0.1", 1);
        assert_eq!(codes(&clearer), vec![Code::ThemeValue]);
    }

    #[test]
    #[cfg_attr(miri, ignore = "the plain theme loads in minutes under Miri")]
    fn a_theme_without_masters_or_slots_and_ambiguous_masters_are_refused() {
        let start = PLAIN.find("[masters.title.slots.title]").unwrap();
        let head = PLAIN.get(..start).unwrap();
        let without = format!("{head}[masters]\n");
        assert_eq!(codes(&without), vec![Code::NoMasterOrSlot]);
        let empty_master = format!("{head}[masters.only]\nslots = {{}}\n");
        assert!(codes(&empty_master).contains(&Code::NoMasterOrSlot));
        let body = "[masters.blank2.slots.body]\nbinds = \"flow\"\naccepts = [\"paragraph\", \"list\", \"table\", \"image\", \"code\", \"quote\"]\nregion = { x = \"60pt\", y = \"40pt\", width = \"840pt\", height = \"440pt\" }\ntext = \"body\"\n\n";
        let decor = "[[masters.blank2.decor]]\nkind = \"page_number\"\nregion = { x = \"840pt\", y = \"496pt\", width = \"60pt\", height = \"24pt\" }\ntext = \"meta\"\nalign = \"right\"\nformat = \"{n}\"\n\n";
        let twin = PLAIN.replacen(
            "[masters.blank.slots.body]",
            &format!("{body}{decor}[masters.blank.slots.body]"),
            1,
        );
        let Err(found) = parse(&twin) else {
            panic!("refused")
        };
        assert!(
            found
                .iter()
                .any(|d| d.code == Code::BindingConflict && d.message.contains("blank2"))
        );
        // The same slots in another place, or without the decor, make another master.
        let moved = PLAIN.replacen(
            "[masters.blank.slots.body]",
            &format!(
                "{}{decor}[masters.blank.slots.body]",
                body.replacen("y = \"40pt\"", "y = \"60pt\"", 1)
            ),
            1,
        );
        parse(&moved).unwrap();
        let undecorated = PLAIN.replacen(
            "[masters.blank.slots.body]",
            &format!("{body}[masters.blank.slots.body]"),
            1,
        );
        parse(&undecorated).unwrap();
    }

    /// The theme limit the documents promise, in bytes.
    const ONE_MEBIBYTE: usize = 1_048_576;

    #[test]
    #[cfg_attr(
        miri,
        ignore = "a theme at the byte limit parses in minutes under Miri"
    )]
    fn a_theme_at_its_byte_limit_still_loads_and_one_byte_more_is_refused() {
        assert_eq!(THEME_LIMIT, ONE_MEBIBYTE);
        let comment = "#".repeat(THEME_LIMIT.saturating_sub(SMALL.len()).saturating_sub(1));
        let at_limit = format!("{SMALL}\n{comment}");
        assert_eq!(at_limit.len(), THEME_LIMIT);
        parse(&at_limit).unwrap();
        assert_eq!(codes(&format!("{at_limit}#")), vec![Code::LimitExceeded]);
    }

    #[test]
    fn the_slot_limit_counts_declarations_in_each_master() {
        use std::fmt::Write as _;

        let (head, body) = SMALL.split_once("[masters.only.slots.body]").unwrap();
        let row = body.replace("height = \"100%\"", "height = \"10pt\"");
        let slots = |name: &str, count: u16| {
            let mut text = String::new();
            for index in 0..count {
                let top = index.saturating_mul(10);
                let slot = row.replace("y = \"0pt\"", &format!("y = \"{top}pt\""));
                write!(text, "[masters.{name}.slots.row-{index}]{slot}").unwrap();
            }
            text
        };
        let one = |count| format!("{head}{}", slots("one", count));
        let two = |a, b| format!("{}{}", one(a), slots("two", b));
        assert_eq!(parse(&one(8)).unwrap().masters[0].slots.len(), 8);
        assert_eq!(master_names(&two(5, 6)), ["one", "two"]);
        assert_eq!(codes(&one(9)), [Code::LimitExceeded]);
        assert_eq!(codes(&one(10)), [Code::LimitExceeded]);
        assert_eq!(codes(&two(8, 9)), [Code::LimitExceeded]);
        assert_eq!(
            codes(&two(9, 10)),
            [Code::LimitExceeded, Code::LimitExceeded]
        );

        let malformed = format!("{}\nmax_rows = 1\n", one(9));
        assert_eq!(codes(&malformed), [Code::LimitExceeded, Code::ThemeSchema]);

        assert_eq!(
            codes(&two(9, 9)),
            [Code::LimitExceeded, Code::LimitExceeded]
        );
    }

    #[test]
    fn a_master_beyond_the_slot_limit_still_reports_binding_and_geometry_faults() {
        let rows = include_str!("../../../fixtures/themes/ninth-slot/theme.toml");
        let outside = rows.replace("y = \"400pt\"", "y = \"510pt\"");
        let broken = format!("{outside}\nfollows = \"missing\"\n");
        assert_eq!(
            codes(&broken),
            [
                Code::LimitExceeded,
                Code::RegionOutsidePage,
                Code::BindingConflict
            ]
        );
    }

    #[test]
    fn theme_errors_follow_source_order_across_independent_tables() {
        let source = SMALL
            .replace("[colors]", "[colors]\nz = \"bad\"\na = \"worse\"")
            .replace("background = \"paper\"", "background = \"missing\"");
        let errors = parse(&source).unwrap_err();
        let lines: Vec<_> = errors
            .iter()
            .map(|error| error.primary.as_ref().unwrap().span.start.line)
            .collect();
        assert_eq!(lines, [9, 12, 13, 45]);
    }

    #[test]
    fn a_rejected_slot_still_counts_as_a_declaration() {
        let (head, body) = SMALL.split_once("[masters.only.slots.body]").unwrap();
        let empty = format!("{head}[masters.only]\nslots = {{}}\n");
        assert_eq!(codes(&empty), vec![Code::NoMasterOrSlot]);

        let key = format!("{head}[masters.only.slots.body]\nmax_items = 1{body}");
        let value = body.replace("binds = \"flow\"", "binds = \"sideways\"");
        assert_eq!(codes(&key), vec![Code::ThemeSchema]);
        let both = format!("{key}\n[masters.only.slots.extra]{value}");
        assert_eq!(codes(&both), vec![Code::ThemeSchema, Code::ThemeValue]);
        let partial = format!("{key}\n[masters.only.slots.extra]{body}");
        assert_eq!(codes(&partial), vec![Code::ThemeSchema]);
    }

    #[test]
    fn a_flow_slot_may_accept_headings() {
        let headings = SMALL.replacen("accepts = [\"paragraph\"]", "accepts = [\"heading\"]", 1);
        let theme = parse(&headings).unwrap();
        assert!(
            theme.masters[0].slots[0]
                .accepts
                .contains(BlockKind::Heading)
        );
    }

    #[test]
    fn an_image_decor_names_a_file_with_an_image_extension() {
        let half = SMALL.replacen("height = \"100%\"", "height = \"50%\"", 1);
        let logo = format!(
            "{half}\n[[masters.only.decor]]\nkind = \"image\"\npath = \"logo.png\"\nregion = {{ x = \"0pt\", y = \"50pt\", width = \"100pt\", height = \"50pt\" }}\n"
        );
        parse(&logo).unwrap();
        let text_file = logo.replacen("logo.png", "logo.txt", 1);
        assert_eq!(codes(&text_file), vec![Code::ThemeValue]);
    }

    #[test]
    fn code_below_the_minimum_size_is_refused_and_above_it_loads() {
        const CODE_SIZE: &str = "size = \"18pt\"\nline_height = 1.3";
        let small = SMALL.replacen(CODE_SIZE, "size = \"16pt\"\nline_height = 1.3", 1);
        assert_eq!(codes(&small), vec![Code::BelowMinimumSize]);
        let large = SMALL.replacen(CODE_SIZE, "size = \"20pt\"\nline_height = 1.3", 1);
        parse(&large).unwrap();
    }

    #[test]
    fn two_subtitle_slots_conflict_as_two_title_slots_do() {
        let slot = |name: &str, binds: &str, y: &str| {
            format!(
                "[masters.only.slots.{name}]\nbinds = \"{binds}\"\nregion = {{ x = \"0pt\", y = \"{y}\", width = \"100pt\", height = \"20pt\" }}\ntext = \"body\"\n"
            )
        };
        let start = SMALL.find("[masters.only.slots.body]").unwrap();
        let head = SMALL.get(..start).unwrap();
        let subtitles = format!(
            "{head}{}{}{}",
            slot("title", "title", "0pt"),
            slot("first", "subtitle", "20pt"),
            slot("second", "subtitle", "40pt")
        );
        assert_eq!(codes(&subtitles), vec![Code::BindingConflict]);
        let titles = format!(
            "{head}{}{}",
            slot("title", "title", "0pt"),
            slot("again", "title", "20pt")
        );
        assert_eq!(codes(&titles), vec![Code::BindingConflict]);
    }

    #[test]
    fn a_page_without_a_size_withholds_the_masters_and_their_faults() {
        let wide = SMALL.replacen("width = \"100pt\"", "width = \"wide\"", 1);
        assert_eq!(codes(&wide), vec![Code::ThemeValue]);
    }

    /// The small theme with `slot_keys` appended to its one slot, and a backdrop slot under it that accepts `accepts`,
    /// holds `max_blocks`, and carries `backdrop_keys`.
    fn with_backdrop(
        slot_keys: &str,
        accepts: &str,
        max_blocks: u32,
        backdrop_keys: &str,
    ) -> String {
        format!(
            "{SMALL}\n{slot_keys}\n[masters.only.slots.backdrop]\nbinds = \"flow\"\naccepts = [{accepts}]\nlayer = \"back\"\nregion = {{ x = \"0pt\", y = \"0pt\", width = \"100%\", height = \"100%\" }}\ntext = \"body\"\nmax_blocks = {max_blocks}\n{backdrop_keys}\n"
        )
    }

    /// The small theme with `slot_keys` on its one slot and a sound backdrop carrying `backdrop_keys`.
    fn with_sound_backdrop(slot_keys: &str, backdrop_keys: &str) -> String {
        with_backdrop(slot_keys, "\"image\"", 1, backdrop_keys)
    }

    #[test]
    fn a_slot_reads_its_layer_and_its_image_style() {
        use sivi_core::theme::{Fit, Layer, ScrimEdge};
        let spelled = with_sound_backdrop(
            "layer = \"front\"\nimage = { fit = \"contain\", radius = \"3pt\", shadow = { opacity = 0.5 }, scrim = { color = \"ink\", from = \"bottom\" } }",
            "image = { fit = \"cover\", shadow = true, scrim = { color = \"ink\", opacity = 0.8, from = \"top\" } }",
        );
        let theme = parse(&spelled).unwrap();
        let (front, back) = (&theme.masters[0].slots[0], &theme.masters[0].slots[1]);
        assert_eq!(front.layer, Layer::Front);
        assert_eq!(front.image.fit, Fit::Contain);
        assert_eq!(front.image.radius.millipoints(), 3000);
        let shadow = front.image.shadow.as_ref().unwrap();
        assert_eq!(shadow.color.as_str(), "ink");
        assert_eq!(shadow.opacity, Thousandths(500));
        assert_eq!(shadow.offset.millipoints(), 6000);
        let scrim = front.image.scrim.as_ref().unwrap();
        assert_eq!(scrim.opacity, Thousandths(600));
        assert_eq!(scrim.from, ScrimEdge::Bottom);
        assert_eq!(back.layer, Layer::Back);
        assert_eq!(back.image.fit, Fit::Cover);
        assert_eq!(
            back.image.shadow.as_ref().unwrap().opacity,
            Thousandths(200)
        );
        assert_eq!(back.image.scrim.as_ref().unwrap().from, ScrimEdge::Top);
        assert_eq!(back.image.scrim.as_ref().unwrap().opacity, Thousandths(800));
        let plain = parse(&with_sound_backdrop("", "image = { shadow = false }")).unwrap();
        assert_eq!(plain.masters[0].slots[0].layer, Layer::Front);
        assert_eq!(plain.masters[0].slots[0].image.fit, Fit::Contain);
        assert_eq!(plain.masters[0].slots[1].image.shadow, None);
    }

    #[test]
    fn a_misspelled_image_key_and_a_backdrop_of_more_than_one_image_are_refused_at_their_paths() {
        for (keys, path) in [
            ("layer = \"middle\"", "masters.only.slots.body.layer"),
            (
                "image = { fit = \"stretch\" }",
                "masters.only.slots.body.image.fit",
            ),
            (
                "image = { scrim = { color = \"ink\", from = \"left\" } }",
                "masters.only.slots.body.image.scrim.from",
            ),
            (
                "image = { scrim = { color = \"ink\", opacity = 2 } }",
                "masters.only.slots.body.image.scrim.opacity",
            ),
        ] {
            let Err(found) = parse(&with_sound_backdrop(keys, "")) else {
                panic!("{keys}: accepted");
            };
            assert_eq!(found.len(), 1, "{keys}: {found:?}");
            assert_eq!(found[0].code, Code::ThemeValue, "{keys}");
            assert!(
                found[0].notes.iter().any(|note| note.contains(path)),
                "{keys}: {found:?}"
            );
        }
        for (accepts, max_blocks, path) in [
            (
                "\"image\", \"paragraph\"",
                1,
                "masters.only.slots.backdrop.accepts",
            ),
            ("\"image\"", 2, "masters.only.slots.backdrop.max_blocks"),
        ] {
            let Err(found) = parse(&with_backdrop("", accepts, max_blocks, "")) else {
                panic!("{path}: accepted");
            };
            assert_eq!(found.len(), 1, "{path}: {found:?}");
            assert_eq!(found[0].code, Code::BindingConflict, "{path}");
            assert!(
                found[0].notes.iter().any(|note| note.contains(path)),
                "{path}: {found:?}"
            );
        }
    }

    #[test]
    fn a_negative_schema_version_is_valid_toml() {
        let errors = parse("schema = -1").unwrap_err();
        assert_eq!(errors[0].code, Code::ThemeSchema);
        let span = errors[0].primary.as_ref().unwrap().span;
        assert_eq!(span.start, LineColumn::new(1, 10));
        assert_eq!(span.end, LineColumn::new(1, 11));
    }

    #[test]
    fn malformed_tokens_include_their_last_byte() {
        for eol in ["\n", "\r\n"] {
            for (token, end) in [("!", 10), ("é", 11), ("雪", 12), ("🧭", 13)] {
                let text = format!("# 初稿{eol}schema = {token}");
                let diagnostics = parse(&text).unwrap_err();
                assert_eq!(diagnostics[0].code, Code::ThemeToml);
                let span = &diagnostics[0].primary.as_ref().unwrap().span;
                assert_eq!(span.start, LineColumn::new(2, 10));
                assert_eq!(span.end, LineColumn::new(2, end));
            }
        }
    }

    #[test]
    fn a_bad_page_width_points_at_its_value() {
        let text = SMALL.replacen("100pt", "bad", 1);
        let errors = parse(&text).unwrap_err();
        assert_eq!(errors[0].code, Code::ThemeValue);
        let span = errors[0].primary.as_ref().map(|label| label.span);
        assert_eq!(span.map(|s| s.start), Some(LineColumn::new(7, 9)));
        assert_eq!(span.map(|s| s.end), Some(LineColumn::new(7, 13)));
    }

    #[test]
    fn slot_values_keep_their_own_line_and_array_index() {
        for (from, to, line, first, last) in [
            ("\"paragraph\"", "\"paragraph\", \"not-valid\"", 61, 25, 35),
            ("\"100%\"", "\"bad\"", 62, 59, 63),
            ("text = \"body\"", "text = \"gone\"", 63, 8, 13),
        ] {
            let (before, after) = SMALL.rsplit_once(from).unwrap();
            let errors = parse(&format!("{before}{to}{after}")).unwrap_err();
            assert_eq!(errors.len(), 1);
            let span = errors[0].primary.as_ref().map(|label| label.span);
            assert_eq!(span.map(|s| s.start), Some(LineColumn::new(line, first)));
            assert_eq!(span.map(|s| s.end), Some(LineColumn::new(line, last)));
        }
    }

    #[test]
    fn independent_slot_and_master_schema_errors_keep_their_source_order() {
        let source = format!(
            "{SMALL}max_items = 1\n[masters.only.slots.second]\nbinds = 4\n[masters.other]\nslots = 0\n"
        );
        for text in [source.clone(), source.replace('\n', "\r\n")] {
            let errors = parse(&text).unwrap_err();
            assert_eq!(errors.len(), 3);
            for (error, (line, first, last)) in
                errors.iter().zip([(64, 1, 9), (66, 9, 9), (68, 9, 9)])
            {
                assert_eq!(error.code, Code::ThemeSchema);
                let span = error.primary.as_ref().map(|label| label.span);
                assert_eq!(span.map(|s| s.start), Some(LineColumn::new(line, first)));
                assert_eq!(span.map(|s| s.end), Some(LineColumn::new(line, last)));
            }
        }
    }

    #[test]
    fn a_quoted_slot_name_does_not_alias_another_slots_text_setting() {
        let (head, slot) = SMALL.split_once("[masters.only.slots.body]").unwrap();
        let body = format!(
            "[masters.only.slots.body]{}",
            slot.replace("\"body\"", "\"gone\"")
        );
        let quoted = format!("[masters.only.slots.\"body.text\"]{slot}");
        for (text, positions) in [
            (format!("{head}{body}{quoted}"), [(63, 8, 13), (64, 21, 31)]),
            (format!("{head}{quoted}{body}"), [(59, 21, 31), (68, 8, 13)]),
        ] {
            let errors = parse(&text).unwrap_err();
            assert_eq!(errors.len(), 2);
            for (error, (line, first, last)) in errors.iter().zip(positions) {
                let span = error.primary.as_ref().map(|label| label.span);
                assert_eq!(span.map(|s| s.start), Some(LineColumn::new(line, first)));
                assert_eq!(span.map(|s| s.end), Some(LineColumn::new(line, last)));
            }
        }
    }

    #[test]
    fn style_and_color_keys_are_distinct_from_their_values() {
        let text = SMALL
            .replace("[colors]", "[colors]\n\"tone.a\" = \"invalid\"")
            .replace("[text.body]", "[text.\"body.z\"]\nfont = \"東京\"\nsize = \"bad\"\nweight = 400\ncolor = \"ink\"\nline_height = 1.4\n\n[text.body]");
        let errors = parse(&text).unwrap_err();
        let expected = [(12, 1, 8), (12, 12, 20), (20, 7, 14), (22, 8, 12)];
        assert_eq!(errors.len(), expected.len());
        for (error, (line, first, last)) in errors.iter().zip(expected) {
            let span = error.primary.as_ref().map(|label| label.span);
            assert_eq!(span.map(|s| s.start), Some(LineColumn::new(line, first)));
            assert_eq!(span.map(|s| s.end), Some(LineColumn::new(line, last)));
        }
    }

    #[test]
    fn unknown_scheme_and_palette_names_keep_their_source_values() {
        let code = SMALL.replace("tab_width = 2", "tab_width = 2\ntheme = \"drakula\"");
        let palette = format!("{SMALL}[palette]\nname = \"missing\"\n");
        for (text, line, first, last) in [(code, 47, 9, 17), (palette, 65, 8, 16)] {
            let errors = parse(&text).unwrap_err();
            assert_eq!(errors.len(), 1);
            let span = errors[0].primary.as_ref().map(|label| label.span);
            assert_eq!(span.map(|s| s.start), Some(LineColumn::new(line, first)));
            assert_eq!(span.map(|s| s.end), Some(LineColumn::new(line, last)));
        }
    }

    #[test]
    fn a_conflicting_slot_points_at_the_repeated_or_invalid_binding() {
        let (head, slot) = SMALL.split_once("[masters.only.slots.body]").unwrap();
        let pair = format!("{head}[masters.only.slots.a]{slot}[masters.only.slots.b]{slot}");
        for (binding, line, first, last) in [
            ("\"title\"", 65, 9, 15),
            ("\"subtitle\"", 65, 9, 18),
            ("\"section\"\nsection = 1", 67, 11, 11),
            ("\"section\"\nsection = 3", 61, 11, 11),
            ("\"section\"\nsection = 0", 61, 11, 11),
        ] {
            let errors = parse(&pair.replace("\"flow\"", binding)).unwrap_err();
            assert_eq!(errors[0].code, Code::BindingConflict);
            let span = errors[0].primary.as_ref().map(|label| label.span);
            assert_eq!(span.map(|s| s.start), Some(LineColumn::new(line, first)));
            assert_eq!(span.map(|s| s.end), Some(LineColumn::new(line, last)));
        }
    }

    #[test]
    fn the_limit_points_at_the_first_extra_slot_even_if_it_is_invalid() {
        let rows = include_str!("../../../fixtures/themes/ninth-slot/theme.toml");
        for suffix in [
            "",
            "\nunknown = 1",
            "\n[masters.rows.slots.more]\nbinds = false",
        ] {
            let errors = parse(&format!("{rows}{suffix}")).unwrap_err();
            let limit = errors
                .iter()
                .find(|d| d.code == Code::LimitExceeded)
                .unwrap();
            let span = limit.primary.as_ref().map(|label| label.span);
            assert_eq!(span.map(|s| s.start), Some(LineColumn::new(94, 21)));
            assert_eq!(span.map(|s| s.end), Some(LineColumn::new(94, 25)));
        }
    }

    #[test]
    fn an_omitted_slot_setting_points_to_the_declaring_key() {
        for text in [
            SMALL.replace("binds = \"flow\"", "binds = \"section\""),
            SMALL.replace("accepts = [\"paragraph\"]", ""),
        ] {
            let errors = parse(&text).unwrap_err();
            assert_eq!(errors.len(), 1);
            let span = errors[0].primary.as_ref().map(|label| label.span);
            assert_eq!(span.map(|s| s.start), Some(LineColumn::new(59, 21)));
            assert_eq!(span.map(|s| s.end), Some(LineColumn::new(59, 24)));
        }
    }

    #[test]
    fn masters_with_identical_slots_point_to_the_later_name() {
        let (_, body) = SMALL.split_once("[masters.only.slots.body]").unwrap();
        for (table, last) in [
            ("[masters.twin.slots.body]", 13),
            ("[masters.\"twin\".slots.body]", 15),
            ("[masters.\"twin\"]\n[masters.twin.slots.body]", 15),
        ] {
            let errors = parse(&format!("{SMALL}{table}{body}")).unwrap_err();
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].code, Code::BindingConflict);
            let span = errors[0].primary.as_ref().map(|label| label.span);
            assert_eq!(span.map(|s| s.start), Some(LineColumn::new(64, 10)));
            assert_eq!(span.map(|s| s.end), Some(LineColumn::new(64, last)));
        }
    }

    #[test]
    fn table_gutters_and_rule_widths_are_optional_lengths_in_points() {
        let base = parse(PLAIN).unwrap();
        let change = |line: &str| PLAIN.replace("[tables]", &format!("[tables]\n{line}"));
        for (field, valid) in [("gutter", "3.125pt"), ("rule_width", "1.5pt")] {
            let one = change(&format!("{field} = '{valid}'"));
            assert_eq!(codes(&one), Vec::<Code>::new());
            for (raw, code) in [
                ("3", Code::ThemeSchema),
                ("'1em'", Code::ThemeValue),
                ("'none'", Code::ThemeValue),
                ("'-1pt'", Code::ThemeValue),
                ("'0.0001pt'", Code::ThemeValue),
            ] {
                let line = format!("{field} = {raw}");
                let source = change(&line);
                let errors = parse(&source).unwrap_err();
                assert_eq!(errors.len(), 1, "{errors:?}");
                assert_eq!(errors[0].code, code);
                let index = source
                    .lines()
                    .position(|l| l == line)
                    .unwrap()
                    .strict_add(1);
                let span = errors[0].primary.as_ref().unwrap().span;
                assert_eq!(
                    span.start,
                    LineColumn::new(index, field.len().strict_add(4))
                );
                assert_eq!(span.end, LineColumn::new(index, line.len()));
            }
        }
        let actual = parse(&change("gutter = '0pt'\nrule_width = '0pt'")).unwrap();
        assert_ne!(actual.tables, base.tables);
    }

    #[test]
    fn a_slot_gap_is_a_length_in_points_or_ems() {
        let child = "schema = 1\nextends = \"plain\"\n[masters.comparison.slots.left]\ngap = ";
        for length in ["6pt", ".25em", "0pt"] {
            assert_eq!(codes(&format!("{SMALL}\ngap = \"{length}\"")), vec![]);
            assert_eq!(codes(&format!("{child}\"{length}\"")), vec![]);
        }
        for (raw, code) in [
            ("3", Code::ThemeSchema),
            ("false", Code::ThemeSchema),
            ("\"-1pt\"", Code::ThemeValue),
            ("\"10%\"", Code::ThemeValue),
            ("\"1.0001em\"", Code::ThemeValue),
        ] {
            let errors = parse(&format!("{child}{raw}")).unwrap_err();
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert_eq!(errors[0].code, code, "{errors:?}");
            let span = errors[0].primary.as_ref().unwrap().span;
            assert_eq!(span.start, LineColumn::new(4, 7));
            assert_eq!(span.end, LineColumn::new(4, 6usize.strict_add(raw.len())));
        }
    }

    #[test]
    fn section_slots_name_their_heading_style() {
        let complete = SMALL.replace(
            "binds = \"flow\"",
            "binds = \"section\"\nsection = 1\nheading_style = \"body\"",
        );
        assert_eq!(codes(&complete), vec![]);
        let omitted = complete.replace("heading_style = \"body\"\n", "");
        assert_ne!(omitted, complete);
        assert_eq!(parse(&omitted).unwrap(), parse(&complete).unwrap());
        let child =
            "schema = 1\nextends = \"plain\"\n[masters.comparison.slots.left]\nheading_style = ";
        assert_eq!(codes(&format!("{child}\"caption\"")), vec![]);
        for (src, code) in [
            (format!("{child}\"unlisted\""), Code::UndefinedReference),
            (format!("{child}3"), Code::ThemeSchema),
            (
                format!("{child}\"caption\"").replace("comparison.slots.left", "blank.slots.body"),
                Code::ThemeValue,
            ),
        ] {
            let errors = parse(&src).unwrap_err();
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert_eq!(errors[0].code, code, "{errors:?}");
            let span = errors[0].primary.as_ref().unwrap().span;
            assert_eq!(span.start, LineColumn::new(4, 17));
            assert_eq!(
                span.end,
                LineColumn::new(4, src.lines().last().unwrap().len())
            );
        }
    }

    #[test]
    fn ordered_lists_need_at_least_one_counting_symbol() {
        let declaration = "ordered = \"1.\"";
        let line = SMALL
            .lines()
            .position(|entry| entry == declaration)
            .unwrap()
            .strict_add(1);
        let with =
            |pattern: &str| SMALL.replacen(declaration, &format!("ordered = \"{pattern}\""), 1);
        for invalid in ["", " ", "?", "0.", "2)", "数字", "②", "１．"] {
            let errors = parse(&with(invalid)).err().unwrap_or_default();
            assert_eq!(errors.len(), 1, "{invalid}");
            let error = &errors[0];
            assert_eq!(error.code, Code::ThemeValue);
            let span = error.primary.as_ref().unwrap().span;
            assert_eq!(span.start, LineColumn::new(line, 11));
            assert_eq!(
                span.end,
                LineColumn::new(line, 12_usize.strict_add(invalid.len()))
            );
            assert!(error.message.contains("counting symbol"));
            assert!(error.helps.iter().any(|help| help.contains("1.")));
        }
        for valid in [
            "1.",
            "1.a.i)",
            "第16節",
            "（一）",
            "*",
            "あ、",
            "①",
            "I – 1",
        ] {
            let theme = parse(&with(valid)).unwrap();
            assert_eq!(theme.lists.ordered, valid);
        }
        let both = with("?").replace("bullets = [\"•\"]", "bullets = []");
        assert_eq!(codes(&both), [Code::ThemeValue, Code::ThemeValue]);
    }

    #[test]
    fn the_code_tab_width_stays_between_one_and_sixteen_spaces() {
        let source = |raw: &str| SMALL.replace("tab_width = 2", &format!("tab_width = {raw}"));
        for width in [1_u8, 8, 15, 16] {
            let text = width.to_string();
            assert_eq!(parse(&source(&text)).unwrap().code.tab_width, width);
        }
        for (value, last) in [("0", 13), ("17", 14), ("255", 15), ("0x11", 16)] {
            let errors = parse(&source(value)).err().unwrap_or_default();
            assert_eq!(errors.len(), 1, "{value}");
            let error = &errors[0];
            assert_eq!(error.code, Code::ThemeValue);
            assert!(
                error
                    .notes
                    .iter()
                    .any(|note| note.contains("code.tab_width"))
            );
            assert!(error.helps.iter().any(|help| help.contains("1 to 16")));
            let span = error.primary.as_ref().unwrap().span;
            assert_eq!(span.start, LineColumn::new(46, 13));
            assert_eq!(span.end, LineColumn::new(46, last));
        }
    }

    #[test]
    fn a_child_inherits_one_bundled_theme_and_reports_its_own_source() {
        for bundled in BUILTINS {
            let child = format!("schema = 1\nextends = \"{}\"\n", bundled.name);
            let expected = parse(bundled.text).unwrap();
            let found = parse(&child);
            assert!(found.is_ok());
            assert_eq!(found.unwrap(), expected, "{}", bundled.name);
        }
        for name in ["", "unknown", "../plain", "plain/theme.toml", "日本語"] {
            let source = format!("schema = 1\nextends = \"{name}\"\n");
            let errors = parse(&source).unwrap_err();
            assert_eq!(errors.len(), 1);
            let error = &errors[0];
            assert_eq!(error.code, Code::UnknownTheme);
            assert!(
                error
                    .helps
                    .iter()
                    .any(|help| help.contains("sivi theme list"))
            );
            let span = error.primary.as_ref().unwrap().span;
            assert_eq!(span.start, LineColumn::new(2, 11));
            assert_eq!(span.end, LineColumn::new(2, name.len().saturating_add(12)));
        }
        for (field, line, column) in [
            ("schema = 2\nextends = \"plain\"", 1, 10),
            ("schema = 1\nextends = 1", 2, 11),
            ("schema = 1\nextends = \"plain\"\nextra = 0", 3, 1),
        ] {
            let errors = parse(field).unwrap_err();
            assert_eq!(errors[0].code, Code::ThemeSchema);
            assert_eq!(
                errors[0].primary.as_ref().unwrap().span.start,
                LineColumn::new(line, column)
            );
        }
    }

    #[test]
    fn every_column_needs_a_millipoint_after_the_margins_and_gutters() {
        let with = |gap: &str| {
            format!("{SMALL}\n[layout]\nmargin_x = \"40%\"\ncolumns = 3\ngutter = \"{gap}\"\n")
        };
        let bad = with("9.999pt");
        let errors = parse(&bad).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, Code::ThemeValue);
        assert_eq!(errors[0].notes, ["at `layout.gutter` in the theme"]);
        assert_eq!(
            errors[0].primary.as_ref().unwrap().span.start.line,
            bad.lines().count()
        );
        assert_eq!(parse(&with("9.998pt")).unwrap(), parse(SMALL).unwrap());
    }

    #[test]
    fn a_named_area_must_fit_its_page_even_without_a_reference() {
        for (columns, height, expected, key) in [
            ("[0,2]", "80pt", Code::ThemeValue, "columns"),
            ("[2,1]", "80pt", Code::ThemeValue, "columns"),
            ("[2,13]", "80pt", Code::ThemeValue, "columns"),
            ("[1,12]", "0pt", Code::ThemeValue, "height"),
            ("[1,12]", "80.001pt", Code::RegionOutsidePage, "height"),
        ] {
            let src = format!(
                "{SMALL}\n[layout.areas.panel]\ncolumns = {columns}\ny = \"20%\"\nheight = \"{height}\""
            );
            let errors = parse(&src).unwrap_err();
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].code, expected);
            assert_eq!(
                errors[0].notes,
                [format!("at `layout.areas.panel.{key}` in the theme")]
            );
        }
    }

    #[test]
    fn a_slot_uses_a_named_area_or_replaces_its_columns() {
        let base = SMALL.replace(
            "region = { x = \"0pt\", y = \"0pt\", width = \"100%\", height = \"100%\" }",
            "region = \"panel\"",
        );
        let theme = format!(
            "{base}\n[layout.areas.panel]\ncolumns = [1, 12]\ny = \"10%\"\nheight = \"75%\""
        );
        for (text, x, width) in [
            ("\"panel\"", 0, 100_000),
            ("{ area = \"panel\", columns = [2,4] }", 8334, 25_002),
            ("{ area = \"panel\", columns = [7,12] }", 50_002, 49_998),
        ] {
            let found = parse(&theme.replace("\"panel\"", text));
            assert!(found.is_ok());
            let loaded = found.unwrap();
            let region = loaded.masters[0].slots[0].region;
            assert_eq!(region.origin.x.millipoints(), x);
            assert_eq!(region.size.width.millipoints(), width);
            assert_eq!(region.origin.y.millipoints(), 10_000);
            assert_eq!(region.size.height.millipoints(), 75_000);
        }
    }

    #[test]
    fn a_child_selects_a_named_area_and_can_replace_the_span() {
        let root = "schema = 1\nextends = \"plain\"\n";
        let layout = "[layout]\nmargin_x = \"60pt\"\ngutter = \"30pt\"\ncolumns = 2\n[layout.areas.content]\ncolumns = [1,2]\ny = \"40pt\"\nheight = \"440pt\"\n";
        let with =
            |region: &str| format!("{root}{layout}[masters.blank.slots.body]\nregion = {region}");
        let found = parse(&with("\"content\""));
        assert!(found.is_ok());
        assert_eq!(found.unwrap(), parse(PLAIN).unwrap());
        let actual = with("{ area = \"content\", columns = [2,2] }");
        let absolute = format!(
            "{root}[masters.blank.slots.body]\nregion = {{x=\"495pt\", y=\"40pt\", width=\"405pt\", height=\"440pt\"}}"
        );
        assert_eq!(parse(&actual).unwrap(), parse(&absolute).unwrap());
    }

    #[test]
    fn only_effective_area_and_grid_values_have_source_rows() {
        use sivi_core::span::Source;
        let child = "schema = 1\nextends = 'plain'\n[layout]\ncolumns = 'none'\nmargin_x = 'none'\ngutter = 'none'\n[layout.areas]\ngone = 'none'\n[layout.areas.panel]\ny = '0pt'\nheight = '50%'\ncolumns = [1,12]\n[masters.blank.slots.body]\nregion = { area = 'panel', columns = [2,7] }";
        let mut rows = Vec::new();
        super::inspect(child, Some(&mut rows)).unwrap();
        let mut names: Vec<_> = rows
            .iter()
            .filter(|r| {
                r.path.starts_with("layout.")
                    || r.path.starts_with("masters.blank.slots.body.region")
            })
            .map(|r| (r.path.as_str(), r.span.start.line, r.span.source))
            .collect();
        names.sort_unstable_by_key(|r| r.0);
        assert_eq!(
            names,
            [
                ("layout.areas.panel.columns", 12, Source::Theme),
                ("layout.areas.panel.height", 11, Source::Theme),
                ("layout.areas.panel.y", 10, Source::Theme),
                ("masters.blank.slots.body.region.area", 14, Source::Theme),
                ("masters.blank.slots.body.region.columns", 14, Source::Theme),
            ]
        );
    }

    #[test]
    fn a_bad_area_reference_names_the_offending_value() {
        let base = "schema = 1\r\nextends = 'plain'\r\n[layout.areas.panel]\r\ncolumns = [1,12]\r\ny = '10pt'\r\nheight = '90pt'\r\n[masters.blank.slots.body]\r\n";
        for (reference, token, code) in [
            ("'absent'", "'absent'", Code::UndefinedReference),
            (
                "{ area = 'absent', columns = [4,5] }",
                "'absent'",
                Code::UndefinedReference,
            ),
            (
                "{ area = 'panel', columns = [3,2] }",
                "[3,2]",
                Code::ThemeValue,
            ),
            (
                "{ area = 'panel', columns = [1,13] }",
                "[1,13]",
                Code::ThemeValue,
            ),
        ] {
            let line = format!("region = {reference}");
            let errors = parse(&format!("{base}{line}")).unwrap_err();
            assert_eq!(errors.len(), 1);
            let diagnostic = &errors[0];
            assert_eq!(diagnostic.code, code);
            let start = line.find(token).unwrap();
            let span = diagnostic.primary.as_ref().unwrap().span;
            assert_eq!(span.start, LineColumn::new(8, start.strict_add(1)));
            assert_eq!(span.end, LineColumn::new(8, start.strict_add(token.len())));
        }
    }

    #[test]
    fn a_child_changes_one_region_and_keeps_every_other_slot_setting() {
        let child = r#"schema = 1
extends = "plain"

[masters.blank.slots.body]
region = { x = "124pt", y = "85pt", width = "686pt", height = "320pt" }
"#;
        let old = "[masters.blank.slots.body]\nbinds = \"flow\"\naccepts = [\"paragraph\", \"list\", \"table\", \"image\", \"code\", \"quote\"]\n";
        let original = r#"region = { x = "60pt", y = "40pt", width = "840pt", height = "440pt" }"#;
        let value = child.lines().last().unwrap();
        let standalone = PLAIN.replace(&format!("{old}{original}"), &format!("{old}{value}"));
        assert_ne!(standalone, PLAIN);
        let found = parse(child);
        assert!(found.is_ok());
        assert_eq!(found.unwrap(), parse(&standalone).unwrap());
    }

    #[test]
    fn a_child_can_restore_the_default_block_gap_only_on_an_inherited_slot() {
        let root = "schema = 1\nextends = \"plain\"\n";
        for slot in ["comparison.slots.left", "blank.slots.body"] {
            let reset = format!("{root}[masters.{slot}]\ngap = \"none\"");
            assert_eq!(codes(&reset), vec![]);
            assert_eq!(parse(&reset).unwrap(), parse(root).unwrap());
        }
        let fresh = format!("{root}[masters.blank.slots.added]\nbinds = \"flow\"\ngap = \"none\"");
        assert_eq!(codes(&fresh), vec![Code::ThemeSchema]);
        let direct = format!("{SMALL}\ngap = \"none\"");
        assert_eq!(codes(&direct), vec![Code::ThemeValue]);
    }

    #[test]
    fn only_an_inherited_section_can_clear_its_implicit_heading_style() {
        let base = "schema = 1\nextends = \"plain\"\n";
        let clear = |slot: &str| {
            format!("{base}[masters.comparison.slots.{slot}]\nheading_style = \"none\"\n")
        };
        let cleared = clear("right");
        assert_eq!(codes(&cleared), vec![]);
        assert_eq!(parse(&cleared).unwrap(), parse(base).unwrap());
        for slot in ["title", "added"] {
            assert_eq!(codes(&clear(slot)), vec![Code::ThemeSchema]);
        }
        let rebind = "binds = \"flow\"\nsection = \"none\"\n";
        let implicit = format!("{base}[masters.comparison.slots.right]\n{rebind}");
        assert_eq!(
            parse(&implicit).unwrap(),
            parse(&format!("{cleared}{rebind}")).unwrap()
        );
        assert_eq!(
            parse(&implicit).unwrap(),
            parse(&format!("{implicit}heading_style = \"none\"")).unwrap()
        );
        assert_eq!(
            codes(&format!("{implicit}heading_style = \"title\"")),
            vec![Code::ThemeValue]
        );
    }

    #[test]
    fn a_child_removes_masters_slots_and_optional_settings_in_document_order() {
        let src = r#"schema = 1
extends = "plain"
[masters]
statement = "none"
[masters.bullets]
decor = "none"
[masters.bullets.slots]
title = "none"
[masters.bullets.slots.zebra]
binds = "title"
text = "display"
region = { x = "60pt", y = "40pt", width = "300pt", height = "100pt" }
[masters.bullets.slots.body]
max_depth = "none"
[masters.bullets.slots.apple]
binds = "subtitle"
text = "caption"
region = { x = "400pt", y = "40pt", width = "300pt", height = "100pt" }
[masters.appended.slots.custom]
binds = "title"
text = "display"
region = { x = "60pt", y = "40pt", width = "300pt", height = "100pt" }
"#;
        let found = parse(src);
        assert!(found.is_ok());
        let theme = found.unwrap();
        assert!(
            theme
                .master(&Identifier::new("statement").unwrap())
                .is_none()
        );
        assert_eq!(theme.masters.len(), MASTERS);
        assert_eq!(theme.masters.last().unwrap().name.as_str(), "appended");
        let bullets = theme.master(&Identifier::new("bullets").unwrap()).unwrap();
        assert_eq!(bullets.decor, []);
        let names: Vec<_> = bullets
            .slots
            .iter()
            .map(|slot| slot.name.as_str())
            .collect();
        assert_eq!(names, ["body", "zebra", "apple"]);
        assert_eq!(bullets.slots[0].capacity.depth, None);
    }

    #[test]
    fn a_child_cannot_clear_a_setting_the_parent_did_not_supply() {
        let child = r#"schema = 1
extends = "plain"
[masters.grid-2.slots.left]
follows = "none"
"#;
        let problems = parse(child).unwrap_err();
        assert_eq!(problems[0].code, Code::ThemeSchema);
        let span = problems[0].primary.as_ref().unwrap().span;
        assert_eq!(span.start.line, 4);
        assert_eq!(span.start.column, 11);
    }

    #[test]
    fn the_three_front_pairs_still_overlap_when_the_title_leaves_the_page() {
        let file = r#"schema = 1
extends = "plain"
[masters.grid-3.slots.title]
region = { x = "900pt", y = "120pt", width = "120pt", height = "40pt" }
[masters.grid-3.slots.first]
region = { x = "60pt", y = "120pt", width = "120pt", height = "40pt" }
[masters.grid-3.slots.second]
region = { x = "80pt", y = "120pt", width = "120pt", height = "40pt" }
[masters.grid-3.slots.third]
region = { x = "90pt", y = "120pt", width = "120pt", height = "40pt" }
"#;
        let errors = parse(file).unwrap_err();
        let found: Vec<_> = errors
            .iter()
            .map(|d| {
                let at = d.primary.as_ref().unwrap().span.start;
                (d.code, at.line, at.column, d.message.as_str())
            })
            .collect();
        assert_eq!(
            found,
            [
                (
                    Code::RegionOutsidePage,
                    4,
                    10,
                    "the slot `title` leaves the page"
                ),
                (
                    Code::RegionOverlap,
                    8,
                    10,
                    "the slots `first` and `second` overlap"
                ),
                (
                    Code::RegionOverlap,
                    10,
                    10,
                    "the slots `first` and `third` overlap"
                ),
                (
                    Code::RegionOverlap,
                    10,
                    10,
                    "the slots `second` and `third` overlap"
                ),
            ]
        );
    }

    #[test]
    fn an_override_reports_each_parent_region_it_overlaps_inside_the_page() {
        use sivi_core::span::Source;
        let child = r#"schema = 1
extends = "plain"
[masters.grid-3.slots.title]
region = { x = "60pt", y = "156pt", width = "840pt", height = "36pt" }
"#;
        let found = parse(child).unwrap_err();
        let mut names = Vec::new();
        for error in &found {
            assert_eq!(error.code, Code::RegionOverlap);
            let at = error.primary.as_ref().unwrap().span;
            assert_eq!(at.source, Source::Theme);
            assert_eq!(at.start, LineColumn::new(4, 10));
            assert_eq!(error.secondary.len(), 1);
            let other = &error.secondary[0];
            assert_eq!(other.span.source, Source::ParentTheme("plain"));
            names.push(other.text.as_str());
        }
        assert_eq!(
            names,
            [
                "masters.grid-3.slots.first.region",
                "masters.grid-3.slots.second.region",
                "masters.grid-3.slots.third.region"
            ]
        );
    }

    #[test]
    fn an_overlap_points_to_the_changed_region_and_the_other_region_in_the_parent() {
        use sivi_core::span::Source;
        let child = r#"schema = 1
extends = "plain"
[masters.bullets.slots.title]
region = { x = "180pt", y = "120pt", width = "420pt", height = "80pt" }
"#;
        let errors = parse(child).unwrap_err();
        let fault = errors
            .iter()
            .find(|d| d.code == Code::RegionOverlap)
            .unwrap();
        let primary = fault.primary.as_ref().unwrap();
        assert_eq!(primary.span.start, LineColumn::new(4, 10));
        assert_eq!(primary.span.source, Source::Theme);
        let other = &fault.secondary[0];
        assert_eq!(other.span.source, Source::ParentTheme("plain"));
        assert_eq!(other.text, "masters.bullets.slots.body.region");
        assert_eq!(other.span.start, LineColumn::new(208, 10));
    }

    #[test]
    fn a_child_can_see_both_sources_of_a_binding_conflict() {
        use sivi_core::span::Source;
        for (slot, setting, other) in [
            (
                "title.slots.title",
                r#"binds = "subtitle""#,
                "title.slots.subtitle.binds",
            ),
            (
                "title.slots.subtitle",
                r#"binds = "title""#,
                "title.slots.title.binds",
            ),
            (
                "comparison.slots.left",
                r#"binds = "flow""#,
                "comparison.slots.left.section",
            ),
            (
                "comparison.slots.left",
                r#"section = "none""#,
                "comparison.slots.left.binds",
            ),
            (
                "image-full.slots.backdrop",
                "max_blocks = 2",
                "image-full.slots.backdrop.layer",
            ),
        ] {
            let child = format!("schema = 1\nextends = \"plain\"\n[masters.{slot}]\n{setting}\n");
            let errors = parse(&child).unwrap_err();
            let code = if slot.starts_with("comparison.") {
                Code::ThemeValue
            } else {
                Code::BindingConflict
            };
            let fault = errors.iter().find(|d| d.code == code).unwrap();
            let primary = fault.primary.as_ref().unwrap();
            assert_eq!(primary.span.start.line, 4, "{slot}");
            let label = &fault.secondary[0];
            assert_eq!(label.span.source, Source::ParentTheme("plain"));
            assert_eq!(label.text, format!("masters.{other}"));
        }
    }

    #[test]
    fn a_broken_chain_names_the_changed_slot_and_an_inherited_link() {
        use sivi_core::span::Source;
        for (setting, actual) in [
            (r#"figure = "none""#, "masters.figure.slots.figure"),
            (
                r#"figure.follows = "caption""#,
                "masters.figure.slots.figure.follows",
            ),
        ] {
            let child =
                format!("schema = 1\nextends = \"plain\"\n[masters.figure.slots]\n{setting}\n");
            let errors = parse(&child).unwrap_err();
            let fault = errors
                .iter()
                .find(|d| d.code == Code::BindingConflict)
                .unwrap();
            let primary = fault.primary.as_ref().unwrap();
            assert_eq!(primary.span.start.line, 4, "{setting}");
            assert_eq!(primary.text, actual);
            let label = &fault.secondary[0];
            assert_eq!(label.span.source, Source::ParentTheme("plain"));
            assert_eq!(label.text, "masters.figure.slots.caption.follows");
        }
    }

    #[test]
    fn bringing_a_backdrop_to_the_front_cites_the_layer_and_the_title_region() {
        use sivi_core::span::Source;
        for setting in ["none", "front"] {
            let child = format!(
                "schema = 1\nextends = \"plain\"\n[masters.hero.slots.backdrop]\nlayer = \"{setting}\"\n"
            );
            let errors = parse(&child).unwrap_err();
            let fault = errors
                .iter()
                .find(|d| d.code == Code::RegionOverlap)
                .unwrap();
            let changed = fault.primary.as_ref().unwrap();
            assert_eq!(changed.span.start, LineColumn::new(4, 9));
            assert_eq!(changed.text, "masters.hero.slots.backdrop.layer");
            assert_eq!(fault.secondary[0].span.source, Source::ParentTheme("plain"));
            assert_eq!(fault.secondary[0].text, "masters.hero.slots.title.region");
        }
    }

    #[test]
    fn a_gap_in_section_numbers_locates_the_removal_or_renumbering() {
        use sivi_core::span::Source;
        for (setting, changed, other) in [
            (r#"left = "none""#, "left", "right"),
            ("left.section = 2", "left.section", "right"),
            ("right.section = 1", "right.section", "left"),
        ] {
            let child =
                format!("schema = 1\nextends = \"plain\"\n[masters.comparison.slots]\n{setting}\n");
            let errors = parse(&child).unwrap_err();
            let fault = errors
                .iter()
                .find(|d| d.code == Code::BindingConflict)
                .unwrap();
            let primary = fault.primary.as_ref().unwrap();
            assert_eq!(primary.span.start.line, 4, "{setting}");
            assert_eq!(primary.text, format!("masters.comparison.slots.{changed}"));
            let label = &fault.secondary[0];
            assert_eq!(label.span.source, Source::ParentTheme("plain"));
            assert_eq!(
                label.text,
                format!("masters.comparison.slots.{other}.section")
            );
        }
    }

    #[test]
    fn the_last_slot_removal_marks_the_value_that_emptied_the_master() {
        let child = r#"schema = 1
extends = "plain"
[masters.bullets.slots]
body = "none"
title = "none"
"#;
        let errors = parse(child).unwrap_err();
        let fault = errors
            .iter()
            .find(|d| d.code == Code::NoMasterOrSlot)
            .unwrap();
        let primary = fault.primary.as_ref().unwrap();
        assert_eq!(primary.span.start, LineColumn::new(5, 9));
        assert_eq!(primary.span.end, LineColumn::new(5, 14));
    }

    #[test]
    fn the_slot_limit_counts_inherited_and_added_slots_after_removals() {
        use std::fmt::Write as _;
        let start = "schema = 1\nextends = \"plain\"\n[masters.bullets.slots]\n";
        let extra = |count| {
            let mut slots = String::new();
            for i in 0..count {
                writeln!(
                    slots,
                    r#"[masters.bullets.slots.box-{i}]
binds = "flow"
accepts = ["paragraph"]
region = {{ x = "{}pt", y = "485pt", width = "70pt", height = "20pt" }}
text = "body""#,
                    60 + i * 90
                )
                .unwrap();
            }
            slots
        };
        for (removed, n) in [
            ("", 6),
            ("title = \"none\"\n", 7),
            ("title = \"none\"\nbody = \"none\"\n", 8),
        ] {
            let full = format!("{start}{removed}{}", extra(n));
            let theme = parse(&full).unwrap();
            assert_eq!(
                theme
                    .master(&Identifier::new("bullets").unwrap())
                    .unwrap()
                    .slots
                    .len(),
                8
            );
            let too_many = format!("{start}{removed}{}", extra(n + 1));
            let errors = parse(&too_many).unwrap_err();
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].code, Code::LimitExceeded);
            let span = errors[0].primary.as_ref().unwrap().span;
            assert_eq!(span.start, LineColumn::new(full.lines().count() + 1, 24));
        }
    }

    #[test]
    fn the_child_replaces_an_entire_image_style_and_requires_a_whole_region() {
        let child = "schema = 1\nextends = \"plain\"\n[masters.image-left.slots.picture]\n";
        let replacement = r#"image = { fit = "contain" }"#;
        let inherited = r#"image = { fit = "cover", radius = "16pt", shadow = true }"#;
        let standalone = PLAIN.replacen(inherited, replacement, 1);
        assert_ne!(standalone, PLAIN);
        assert_eq!(
            parse(&format!("{child}{replacement}")).unwrap(),
            parse(&standalone).unwrap()
        );
        for bad in [
            "region = { width = \"400pt\" }",
            "region = 12",
            "TYPO = true",
            "required = 1",
            "image = { clip = true }",
            "max_blocks = false",
        ] {
            let errors = parse(&format!("{child}{bad}")).unwrap_err();
            let error = errors.iter().find(|d| d.code == Code::ThemeSchema).unwrap();
            let span = error.primary.as_ref().unwrap().span;
            assert_eq!(span.start.line, 4, "{bad}");
            assert!(span.end.column <= bad.len(), "{bad}");
        }
    }

    #[test]
    fn a_copy_of_an_inherited_master_cites_both_declarations() {
        use sivi_core::span::Source;
        let start = PLAIN.find("[masters.section.slots.title]").unwrap();
        let end = PLAIN.find("[masters.bullets.slots.title]").unwrap();
        let copy = PLAIN
            .get(start..end)
            .unwrap()
            .replace("masters.section.", "masters.dupe.");
        let child = format!("schema = 1\nextends = \"plain\"\n{copy}");
        let errors = parse(&child).unwrap_err();
        let fault = errors
            .iter()
            .find(|d| d.code == Code::BindingConflict)
            .unwrap();
        assert_eq!(fault.primary.as_ref().unwrap().span.start.line, 3);
        assert_eq!(fault.secondary.len(), 1);
        let other = &fault.secondary[0];
        assert_eq!(other.text, "masters.section");
        assert_eq!(other.span.source, Source::ParentTheme("plain"));
        assert_eq!(other.span.start.line, 184);
    }

    #[test]
    fn an_inherited_page_setting_retains_the_span_of_its_parent_value() {
        use sivi_core::span::{Source, Span};
        let text = "schema = 1\nextends = \"plain\"\n";
        let lines = super::LineStarts::new(text);
        let table = super::DeTable::parse(text).unwrap();
        let layers = super::layers(&table, &lines).unwrap();
        let mut source = super::Locations::new(&lines, table.get_ref());
        source.masters = layers.masters.as_ref();
        assert_eq!(
            source.inherited("page.width"),
            Some(
                Span::new(LineColumn::new(8, 9), LineColumn::new(8, 15))
                    .in_source(Source::ParentTheme("plain"))
            )
        );
        assert_eq!(source.inherited("schema"), None);
        assert_eq!(source.inherited("page.depth"), None);
    }

    #[test]
    fn the_origin_of_each_decoration_field_survives_replacement() {
        use sivi_core::span::Source;
        let mut rows = Vec::new();
        let text = "schema = 1\nextends = 'plain'\n[[masters.title.decor]]\nkind = 'page_number'\nregion = { x = '796pt', y = '496pt', width = '110pt', height = '24pt' }\ntext = 'meta'\nalign = 'right'\nformat = '海 {n}'\n";
        super::inspect(text, Some(&mut rows)).unwrap();
        let find = |path: &str| rows.iter().find(|row| row.path == path);
        let field = find("masters.title.decor[0].format");
        assert_eq!(field.map(|row| row.span.source), Some(Source::Theme));
        let field = field.unwrap();
        assert_eq!(field.value.as_str(), Some("海 {n}"));
        assert_eq!(field.span.start, LineColumn::new(8, 10));
        assert_eq!(field.span.end, LineColumn::new(8, 18));
        assert!(find("masters.title.decor[1].field").is_none());
        let inherited = find("masters.section.decor[0].region.height").unwrap();
        assert_eq!(inherited.span.source, Source::ParentTheme("plain"));
        assert_eq!(inherited.value.as_str(), Some("24pt"));
        assert!(find("lists.bullets").unwrap().value.is_array());
    }

    #[test]
    fn only_effective_style_settings_have_a_source() {
        use sivi_core::span::Source;
        let text = "schema = 1\nextends = 'plain'\n[typography]\nfont = ['Montserrat', 'BIZ UDPGothic']\n[text.title]\nfont = 'BIZ UDPGothic'\nalign = 'none'\n";
        let mut rows = Vec::new();
        super::inspect(text, Some(&mut rows)).unwrap();
        let seen = |path: &str| {
            rows.iter()
                .filter(|row| row.path == path)
                .map(|row| (row.span.source, row.span.start.line))
                .collect::<Vec<_>>()
        };
        assert_eq!(seen("text.body.font"), []);
        assert_eq!(seen("text.title.align"), []);
        assert_eq!(seen("typography.font"), [(Source::Theme, 4)]);
        assert_eq!(seen("text.title.font"), [(Source::Theme, 6)]);
        assert_eq!(
            seen("text.body.align"),
            [(Source::ParentTheme("plain"), 64)]
        );
        assert_eq!(seen("code.font"), [(Source::ParentTheme("plain"), 138)]);
    }

    #[test]
    fn generated_colors_point_to_the_seed_unless_a_color_is_explicit() {
        let mut rows = Vec::new();
        let text = "schema = 1\nextends = 'plain'\n[palette]\nseed = '#0b57d0'\n[colors]\naccent = '#ABCD00'\n";
        let (theme, _) = super::inspect(text, Some(&mut rows)).unwrap();
        let seen = rows
            .iter()
            .filter(|row| row.path.starts_with("colors."))
            .collect::<Vec<_>>();
        assert_eq!(seen.len(), theme.colors.len());
        for ((name, color), row) in theme.colors.iter().zip(&seen) {
            assert_eq!(row.path, format!("colors.{name}"));
            assert_eq!(row.value.as_str(), Some(color.to_string().as_str()));
            let line = if name.as_str() == "accent" { 6 } else { 4 };
            assert_eq!(row.span.source, sivi_core::span::Source::Theme);
            assert_eq!(row.span.start.line, line);
        }
    }

    #[test]
    fn only_settings_that_shape_the_decoration_appear() {
        for (kind, expected) in [
            ("rect", &["kind", "color"][..]),
            ("image", &["kind", "path"]),
            ("page_number", &["kind", "text", "align", "format"]),
            ("field", &["kind", "text", "align", "field"]),
        ] {
            let text = format!(
                r"schema = 1
extends = 'plain'
[[masters.title.decor]]
kind = '{kind}'
region = {{ x = '60pt', y = '60pt', width = '40pt', height = '40pt' }}
color = 'accent'
path = 'assets/wave.svg'
text = 'meta'
align = 'left'
format = '{{n}}'
field = 'date'
"
            );
            let mut valid = Vec::new();
            let mut extra = Vec::new();
            for (index, line) in text.lines().enumerate() {
                let key = line.split_once(" = ").map_or("", |(key, _)| key);
                if matches!(key, "schema" | "extends" | "region" | "") || expected.contains(&key) {
                    valid.push(line);
                } else {
                    extra.push((index.strict_add(1), key));
                }
            }
            let mut rows = Vec::new();
            super::inspect(&valid.join("\n"), Some(&mut rows)).unwrap();
            let region = rows
                .iter()
                .filter(|row| row.path.starts_with("masters.title.decor[0].region."))
                .count();
            assert_eq!(region, 4);
            let fields = rows
                .iter()
                .filter_map(|row| row.path.strip_prefix("masters.title.decor[0]."))
                .filter(|name| !name.starts_with("region."))
                .collect::<Vec<_>>();
            assert_eq!(fields, expected, "{kind}");
            let errors = parse(&text).err().unwrap_or_default();
            assert_eq!(errors.len(), extra.len(), "{kind}");
            for (error, (line, key)) in errors.iter().zip(extra) {
                assert_eq!(error.code, Code::ThemeSchema);
                let span = error.primary.as_ref().unwrap().span;
                assert_eq!(span.start, LineColumn::new(line, 1));
                assert_eq!(span.end, LineColumn::new(line, key.len()));
                assert!(error.message.contains(key));
            }
        }
    }

    #[test]
    fn a_misplaced_key_after_unicode_text_has_byte_columns() {
        let row = "decor = [{ kind='page_number', text='meta', format='海 {n}', field='date', region={ x='1pt', y='1pt', width='20pt', height='12pt' } }]";
        let theme = format!("schema=1\r\nextends='plain'\r\n[masters.title]\r\n{row}\r\n");
        let errors = parse(&theme).err().unwrap_or_default();
        assert_eq!(errors.len(), 1);
        let span = errors[0].primary.as_ref().unwrap().span;
        let at = row.find("field").unwrap();
        assert_eq!(span.start, LineColumn::new(4, at.strict_add(1)));
        assert_eq!(span.end, LineColumn::new(4, at.strict_add("field".len())));
    }

    #[test]
    fn a_child_overrides_one_color_without_changing_any_other_setting() {
        let accent = "#173e72";
        let child = format!("schema = 1\nextends = \"plain\"\n\n[colors]\naccent = \"{accent}\"\n");
        let expected = PLAIN.replacen("#0b57d0", accent, 1);
        assert_ne!(expected, PLAIN);
        let overridden = parse(&child);
        assert!(overridden.is_ok());
        assert_eq!(overridden.unwrap(), parse(&expected).unwrap());
        for (setting, code, column) in [
            ("accent = \"#xyz\"", Code::ThemeValue, 10),
            ("accent = 4", Code::ThemeSchema, 10),
            ("\"accent 🐕\" = \"#123456\"", Code::ThemeValue, 1),
        ] {
            let source = format!("schema = 1\nextends = \"plain\"\n\n[colors]\n{setting}\n");
            let errors = parse(&source).unwrap_err();
            assert_eq!(errors[0].code, code, "{errors:?}");
            assert_eq!(
                errors[0].primary.as_ref().unwrap().span.start,
                LineColumn::new(5, column)
            );
        }
    }

    #[test]
    fn within_each_layer_explicit_colors_override_palette_roles() {
        let palette = "[palette]\nname = \"sakura\"";
        let colors = "[colors]\naccent = \"#173e72\"";
        let child = "schema = 1\nextends = \"plain\"";
        let grown = parse(&format!("{child}\n{palette}"));
        assert!(grown.is_ok());
        let grown = grown.unwrap();
        let accent = StyleName::new("accent").unwrap();
        let paper = StyleName::new("paper").unwrap();
        let parent = parse(PLAIN).unwrap();
        assert_ne!(grown.color(&accent), parent.color(&accent));
        assert_ne!(grown.color(&paper), parent.color(&paper));
        for (first, last) in [(colors, palette), (palette, colors)] {
            let result = parse(&format!("{child}\n{first}\n{last}")).unwrap();
            assert_eq!(result.color(&paper), grown.color(&paper));
            assert_eq!(result.color(&accent), crate::units::color("#173e72"));
        }
        let errors = parse(&format!("{child}\n{palette}\nseed = \"#123456\"")).unwrap_err();
        assert_eq!(errors[0].code, Code::ThemeValue);
    }

    #[test]
    fn a_child_inherits_table_fields_and_can_reset_the_gutter_and_rule_width() {
        use sivi_core::span::Source;
        let parent = parse(PLAIN).unwrap();
        for (values, reset) in [
            ("gutter = '0pt'\nrule_width = '0pt'", false),
            ("gutter = 'none'\nrule_width = 'none'", true),
        ] {
            let child = format!("schema = 1\nextends = 'plain'\n[tables]\n{values}");
            let mut rows = Vec::new();
            let found = super::inspect(&child, Some(&mut rows));
            assert!(found.is_ok());
            let (actual, _) = found.unwrap();
            let mut expected = parent.tables.clone();
            if !reset {
                expected.gutter = Some(sivi_core::length::Length::ZERO);
                expected.rule_width = Some(sivi_core::length::Length::ZERO);
            }
            assert_eq!(actual.tables, expected);
            for (i, field) in ["gutter", "rule_width"].into_iter().enumerate() {
                let path = format!("tables.{field}");
                let seen = rows
                    .iter()
                    .filter(|row| row.path == path)
                    .map(|row| (row.span.source, row.span.start.line))
                    .collect::<Vec<_>>();
                if reset {
                    assert_eq!(seen, []);
                } else {
                    assert_eq!(seen, [(Source::Theme, i.strict_add(4))]);
                }
            }
        }
        let child = "schema = 1\nextends = 'plain'\n[tables]\ntext = 'body'\nheader_weight = 400\nrule = 'ink'\npadding = '1pt'\n";
        let changed = parse(child).unwrap().tables;
        assert_eq!(changed.text.as_str(), "body");
        assert_eq!(changed.rule.as_str(), "ink");
        assert_eq!(changed.header_weight.value(), 400);
        assert_eq!(changed.padding.millipoints(), 1000);
    }

    #[test]
    fn a_child_changes_one_style_without_replacing_its_other_fields() {
        let child = r#"schema = 1
extends = "plain"

[text.title]
size = "34pt"
"#;
        let found = parse(child);
        assert!(found.is_ok());
        let expected = PLAIN.replace(
            "[text.title]\nfont = \"BIZ UDPGothic\"\nsize = \"40pt\"",
            "[text.title]\nfont = \"BIZ UDPGothic\"\nsize = \"34pt\"",
        );
        assert_ne!(expected, PLAIN);
        assert_eq!(found.unwrap(), parse(&expected).unwrap());
    }

    #[test]
    fn the_child_style_font_precedes_the_child_default_in_both_checks() {
        use sivi_core::diagnostic::Diagnostic;
        use sivi_core::span::Source;
        let child = r#"schema = 1
extends = "plain"
[typography]
font = "Shippori Mincho"
[text.title]
font = ["Montserrat", "BIZ UDPGothic"]
"#;
        let (_, sites) = super::parse_with_locations(child).unwrap();
        let request = crate::faces::FaceSource {
            style: "text.title",
            constraint: Some("text.title.weight"),
            index: 1,
        };
        let face = sites.face(request, Diagnostic::new(Code::MissingFace, String::new()));
        let primary = face.primary.unwrap();
        assert_eq!(primary.text, "text.title.font[1]");
        assert_eq!(primary.span.start, LineColumn::new(6, 23));
        assert_eq!(face.secondary[0].span.source, Source::ParentTheme("plain"));
        assert_eq!(face.secondary[0].text, "text.title.weight");
        let line = sites.line_height(
            "text.title",
            Diagnostic::new(Code::LineHeightBelowFace, String::new()),
        );
        assert_eq!(line.primary.unwrap().text, "text.title.font");
        assert_eq!(line.secondary[0].text, "text.title.line_height");
        assert_eq!(line.secondary[0].span.source, Source::ParentTheme("plain"));
    }

    #[test]
    fn a_child_weight_and_line_height_cite_the_font_in_the_parent() {
        use sivi_core::diagnostic::Diagnostic;
        use sivi_core::span::Source;
        let child = r#"schema = 1
extends = "plain"
[text.title]
weight = 500
line_height = 1.1
"#;
        let (_, sites) = super::parse_with_locations(child).unwrap();
        let request = crate::faces::FaceSource {
            style: "text.title",
            constraint: Some("text.title.weight"),
            index: 0,
        };
        let face = sites.face(request, Diagnostic::new(Code::MissingFace, String::new()));
        let line = sites.line_height(
            "text.title",
            Diagnostic::new(Code::LineHeightBelowFace, String::new()),
        );
        for (diagnostic, key, row) in [(face, "weight", 4), (line, "line_height", 5)] {
            let primary = diagnostic.primary.unwrap();
            assert_eq!(primary.text, format!("text.title.{key}"));
            assert_eq!(primary.span.start.line, row);
            assert_eq!(primary.span.source, Source::Theme);
            let secondary = &diagnostic.secondary[0];
            assert_eq!(secondary.text, "text.title.font");
            assert_eq!(secondary.span.source, Source::ParentTheme("plain"));
            assert_eq!(secondary.span.start.line, 35);
        }
    }

    #[test]
    fn an_unfamiliar_style_reports_the_missing_property_at_its_name() {
        use std::fmt::Write as _;
        let source = "schema = 1\nextends = \"plain\"\n[text.aside]\n";
        let fields = [
            ("size", "\"26pt\""),
            ("color", "\"ink\""),
            ("line_height", "1.45"),
            ("weight", "400"),
        ];
        let theme = |omit: &str| {
            let mut text = format!("{source}font = \"BIZ UDPGothic\"\n");
            for (key, value) in fields {
                if key != omit {
                    writeln!(text, "{key} = {value}").unwrap();
                }
            }
            text
        };
        for (missing, _) in fields {
            let errors = parse(&theme(missing)).unwrap_err();
            assert_eq!(errors.len(), 1);
            let error = &errors[0];
            assert_eq!(error.code, Code::ThemeSchema);
            assert_eq!(
                error.primary.as_ref().unwrap().span.start,
                LineColumn::new(3, 7)
            );
            assert!(error.message.contains(&format!("`{missing}`")));
        }
        let accepted = parse(&theme("")).unwrap();
        assert!(
            accepted
                .text
                .iter()
                .any(|(name, _)| name.as_str() == "aside")
        );
    }

    #[test]
    fn the_child_clears_caption_alignment_and_picks_a_different_title_font() {
        use sivi_core::theme::{Align, FamilyName, FontStack};
        for parent in BUILTINS {
            let child = format!(
                r#"schema = 1
extends = "{}"
[typography]
font = "Shippori Mincho"
[text.title]
font = "Montserrat"
[text.caption]
align = "none"
"#,
                parent.name
            );
            let mut expected = parse(parent.text).unwrap();
            for (name, style) in &mut expected.text {
                let family = if name.as_str() == "title" {
                    "Montserrat"
                } else {
                    "Shippori Mincho"
                };
                style.font = FontStack::new(vec![FamilyName::new(family).unwrap()]).unwrap();
                if name.as_str() == "caption" {
                    assert_eq!(style.align, Align::Center);
                    style.align = Align::Left;
                }
            }
            assert_eq!(parse(&child).unwrap(), expected, "{}", parent.name);
        }
    }

    #[test]
    fn a_style_outside_the_parent_can_take_the_child_default_font() {
        let root = "schema = 1\nextends = \"plain\"\n";
        let style =
            "[text.aside]\nsize = \"25pt\"\ncolor = \"ink\"\nline_height = 1.6\nweight = 400\n";
        let errors = parse(&format!("{root}{style}")).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, Code::ThemeSchema);
        assert_eq!(
            errors[0].primary.as_ref().unwrap().span.start,
            LineColumn::new(3, 7)
        );
        let incomplete = format!("{root}{style}[text.breakout]\nweight = 400\n");
        let both = parse(&incomplete).unwrap_err();
        assert_eq!(both.len(), 2);
        assert!(both[0].message.contains("`font`"));
        assert!(both[1].message.contains("`size`"));
        assert_eq!(
            both[1].primary.as_ref().unwrap().span.start,
            LineColumn::new(8, 7)
        );
        let full = format!("{root}[typography]\nfont = \"Montserrat\"\n{style}");
        let theme = parse(&full).unwrap();
        let (_, aside) = theme
            .text
            .iter()
            .find(|(name, _)| name.as_str() == "aside")
            .unwrap();
        assert_eq!(aside.font.primary().as_str(), "Montserrat");
    }

    #[test]
    fn a_child_preserves_the_path_of_each_incomplete_style() {
        let source = r#"schema = 1
extends = "plain"
# 日本語
[text.summary]
size = "28pt"
[text.badge]
weight = 400
"#;
        let errors = parse(source).unwrap_err();
        assert_eq!(errors.len(), 2);
        for (error, (path, row)) in errors.iter().zip([("text.summary", 4), ("text.badge", 6)]) {
            assert_eq!(error.code, Code::ThemeSchema);
            assert_eq!(
                error.primary.as_ref().unwrap().span.start,
                LineColumn::new(row, 7)
            );
            assert!(error.notes.contains(&format!("at `{path}` in the theme")));
        }
    }

    #[test]
    fn a_child_default_sets_each_text_font_and_keeps_marks_and_code() {
        use sivi_core::theme::{FamilyName, FontStack};
        let source = "schema = 1\nextends = \"plain\"\n\n[typography]\nfont = ";
        for (value, names) in [
            (r#""Shippori Mincho""#, vec!["Shippori Mincho"]),
            (
                r#"["Montserrat", "BIZ UDPGothic"]"#,
                vec!["Montserrat", "BIZ UDPGothic"],
            ),
        ] {
            let child = parse(&format!("{source}{value}"));
            assert!(child.is_ok());
            let mut expected = parse(PLAIN).unwrap();
            let stack = FontStack::new(
                names
                    .into_iter()
                    .map(|name| FamilyName::new(name).unwrap())
                    .collect(),
            )
            .unwrap();
            for (_, style) in &mut expected.text {
                style.font = stack.clone();
            }
            assert_eq!(child.unwrap(), expected);
        }
        for (value, code, col) in [
            ("123", Code::ThemeSchema, 8),
            ("[]", Code::ThemeValue, 8),
            ("\"\"", Code::ThemeValue, 8),
            ("[\"Montserrat\", \"\"]", Code::ThemeValue, 23),
        ] {
            let errors = parse(&format!("{source}{value}")).unwrap_err();
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert_eq!(errors[0].code, code);
            assert_eq!(
                errors[0].primary.as_ref().unwrap().span.start,
                LineColumn::new(5, col),
                "{value}"
            );
        }
    }

    #[test]
    fn standalone_styles_can_choose_a_font_or_use_the_theme_default() {
        let line = r#"font = "BIZ UDPGothic""#;
        let local = PLAIN.replace("[typography]", "[typography]\nfont = \"Shippori Mincho\"");
        let expected = parse(PLAIN).unwrap();
        let actual = parse(&local);
        assert!(actual.is_ok());
        assert_eq!(actual.unwrap(), expected);
        let missing = PLAIN.replace("[text.body]\nfont = \"BIZ UDPGothic\"\n", "[text.body]\n");
        assert_ne!(PLAIN, missing);
        let absent = parse(&missing).unwrap_err();
        assert_eq!(absent[0].code, Code::ThemeSchema);
        assert!(absent[0].primary.is_some());
        let declared = missing.replace("[typography]", "[typography]\nfont = \"Shippori Mincho\"");
        let explicit = PLAIN.replace(
            &format!("[text.body]\n{line}"),
            "[text.body]\nfont = \"Shippori Mincho\"",
        );
        assert_eq!(parse(&declared).unwrap(), parse(&explicit).unwrap());
        let many = missing.replace(
            "[typography]",
            "[typography]\nfont = [\"Montserrat\", \"BIZ UDPGothic\"]",
        );
        let text = parse(&many).unwrap();
        let style = text.text_style(&StyleName::new("body").unwrap()).unwrap();
        assert_eq!(style.font.to_string(), "Montserrat, BIZ UDPGothic");
        for bad in ["[]", "123", "\"\""] {
            let source = local.replace("\"Shippori Mincho\"", bad);
            let errors = parse(&source).unwrap_err();
            assert_eq!(errors.len(), 1);
            let start = errors[0].primary.as_ref().unwrap().span.start;
            assert_eq!(start, LineColumn::new(22, 8));
        }
    }
}
