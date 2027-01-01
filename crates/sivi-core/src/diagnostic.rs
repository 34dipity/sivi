//! The diagnostics the compiler reports: a closed catalog of codes, each with a severity and a one-line summary.
//!
//! Every renderer, human or JSON, reads the same values, so the codes stay stable across releases.

mod compiler;
mod font_library;
mod fonts;
mod images;

use crate::span::Span;
use crate::text::Identifier;
use crate::ui_rules::Verdict;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
pub use fonts::FaceError;

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Severity {
    /// The build fails.
    Error,
    /// The build goes on unless warnings are denied.
    Warning,
}

/// The remedy for a failure, in order of increasing precedence.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Class {
    Content,
    Command,
    Environment,
    Defect,
}

/// What prevented the reader from delivering a complete file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadFailure {
    Missing,
    TooLarge,
    NotUtf8,
    System,
}

macro_rules! diagnostic_codes {
    ($(#[doc = $line:literal] $name:ident,)+) => {
        /// Every diagnostic the compiler can report, with its stable code.
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
        #[cfg_attr(kani, derive(kani::Arbitrary))]
        pub enum Code {
            $(#[doc = $line] $name,)+
        }

        impl Code {
            /// The code and the explanation from the catalog.
            #[must_use]
            pub const fn description(self) -> &'static str {
                match self {
                    $(Self::$name => $line.trim_ascii(),)+
                }
            }
        }
    };
}

diagnostic_codes! {
    /// E0001: an internal failure.
    Internal,
    /// E0101: the deck is not UTF-8.
    NotUtf8,
    /// E0102: a front matter block has no closing fence.
    UnclosedFrontMatter,
    /// E0103: a front matter line is not `key: value`.
    MalformedKeyValue,
    /// E0104: a front matter key is unknown or belongs elsewhere.
    UnknownKey,
    /// E0105: a front matter value leaves its grammar.
    InvalidValue,
    /// E0106: a front matter key repeats.
    DuplicateKey,
    /// E0107: two slides share an id.
    DuplicateSlideId,
    /// E0108: the deck holds no slide.
    NoSlides,
    /// E0110: an input exceeds a byte limit or a count limit.
    LimitExceeded,
    /// E0111: the deck path does not exist.
    DeckMissing,
    /// E0112: the operating system refused to read the deck.
    DeckUnreadable,
    /// E0201: a raw HTML block.
    HtmlBlock,
    /// E0202: raw inline HTML.
    HtmlInline,
    /// E0203: an HTML comment, which carries no directive.
    HtmlComment,
    /// E0204: a setext heading, whose underline reads as a separator.
    SetextHeading,
    /// E0205: a heading below level two.
    HeadingTooDeep,
    /// E0206: a footnote.
    Footnote,
    /// E0207: a task list item.
    TaskList,
    /// E0208: a math span.
    Math,
    /// E0209: an indented code block.
    IndentedCode,
    /// E0210: a link whose destination is not a web, mail, or slide address.
    LinkScheme,
    /// E0212: an image shares a paragraph or has an invalid relative path.
    ImagePlacement,
    /// E0213: a block quote with no blocks, multiple blocks, or one block other than a paragraph.
    QuoteContent,
    /// E0214: a hard line break.
    HardBreak,
    /// E0215: a second notes block on one slide.
    NotesCount,
    /// E0216: a thematic break that is not a separator.
    ThematicBreak,
    /// E0217: a construct outside the Markdown subset.
    OutsideSubset,
    /// E0218: a list item holding more than a paragraph and a nested list.
    ListItemContent,
    /// E0219: a table row whose cell count differs from the header's.
    TableCells,
    /// E0220: an empty heading or list item.
    EmptyBlock,
    /// E0221: a reference link without a definition.
    UnresolvedReference,
    /// E0222: an image needs a file name with a supported lowercase extension.
    ImageExtension,
    /// E0301: a slide without a master and a deck without a default.
    MasterMissing,
    /// E0302: a master the theme does not define.
    UnknownMaster,
    /// E0303: a block needs a section heading or no slot at its position accepts its kind.
    NoSlotForBlock,
    /// E0304: a required slot lacks content, even if a heading labels its section.
    RequiredSlotEmpty,
    /// E0305: the slide opens more sections than its master provides.
    SectionCount,
    /// E0306: the slot would exceed `max_blocks` or a list would exceed `max_depth`.
    CapacityExceeded,
    /// E0307: the title follows another block or the master has no title slot.
    TitlePosition,
    /// E0308: a link to a slide id no slide carries.
    UnknownSlideId,
    /// E0401: content past the top or bottom of its region or a mark past the top or bottom of the page.
    VerticalOverflow,
    /// E0402: content wider than its available space or a mark beyond either side of the page.
    HorizontalOverflow,
    /// E0403: a slide that spilled onto a second page.
    MultiplePages,
    /// E0404: text that extends beyond its decor box.
    DecorOverflow,
    /// E0501: a theme file that is not TOML.
    ThemeToml,
    /// E0502: a theme with an unsupported schema version, an unknown or missing key, or an invalid field type.
    ThemeSchema,
    /// E0503: a theme value outside its grammar.
    ThemeValue,
    /// E0504: a region outside the page.
    RegionOutsidePage,
    /// E0505: two slot regions that overlap.
    RegionOverlap,
    /// E0506: a text size below the theme's minimum.
    BelowMinimumSize,
    /// E0507: a reference to an undefined color, text style, or named area.
    UndefinedReference,
    /// E0508: slot bindings that contradict each other.
    BindingConflict,
    /// E0509: a theme without a master or a master without a slot.
    NoMasterOrSlot,
    /// E0510: a font face the theme needs but no font provides.
    MissingFace,
    /// E0511: a line pitch shorter than one em or the sample height.
    LineHeightBelowFace,
    /// E0512: a code theme the carried schemes lack.
    CodeThemeUnknown,
    /// E0513: text contrast below 4.5 to 1 on paper or over a scrim on a mid-gray image.
    LowContrast,
    /// E0514: a built-in theme name that sivi cannot find.
    UnknownTheme,
    /// E0515: a missing theme file or one outside the size or encoding limits.
    ThemeFile,
    /// E0601: a font file the theme names is missing.
    FontMissing,
    /// E0602: a font file whose digest differs from the theme's.
    FontDigest,
    /// E0603: a font file that cannot be read as a font.
    FontUnreadable,
    /// E0604: a character no font of the theme provides.
    MissingGlyph,
    /// E0605: an image file is missing.
    ImageMissing,
    /// E0606: an image file that cannot be decoded.
    ImageUnreadable,
    /// E0607: an image whose header does not match its extension.
    ImageKind,
    /// E0608: a font whose family name differs from the theme's.
    FamilyMismatch,
    /// E0609: a font family that is neither bundled, declared by the theme, nor in the catalog.
    FamilyUnknown,
    /// E0610: a catalog family the theme sets text in that is not installed.
    FontNotInstalled,
    /// E0701: the system failed to save the PDF.
    Publish,
    /// E0702: the operating system blocked access to a theme file.
    ThemeAccess,
    /// E0703: the operating system blocked access to an image or font file.
    ResourceAccess,
    /// E0901: Typst failed to compile the generated source or the layout failed to converge.
    TypstCompile,
    /// E0902: a marker or a box missing or malformed, or an item outside every box.
    MarkerMissing,
    /// E0903: a frame that differs from its measure or a baseline, shape, or picture outside its box.
    OracleDisagreement,
    /// E0904: the PDF export failed.
    PdfExport,
    /// W0101: a slide with no content.
    EmptySlide,
    /// W0103: an image below one hundred forty-four pixels per inch.
    LowResolution,
    /// W0104: a code language the highlighter does not know.
    UnknownLanguage,
    /// W0105: an image without alternative text.
    MissingAlt,
    /// W0106: a deck without a title.
    NoTitle,
    /// W0107: East Asian text in a deck whose language is not East Asian.
    CjkWithoutLang,
    /// W0108: a deck without a language.
    NoLang,
    /// W0502: a fallback family without the exact weight a style sets.
    FallbackWeight,
    /// W0503: more than three hue families among the theme's colors.
    ManyHues,
    /// W0504: a paper whose chroma tints every slide.
    VividPaper,
    /// W0505: a slot over a backdrop whose image has no scrim, so its text may read poorly on the image.
    BareBackdrop,
    /// W0901: Typst produced a document with a warning.
    TypstWarning,
}

impl Code {
    /// Every code, in the order of the catalog.
    pub const ALL: [Self; 89] = [
        Self::Internal,
        Self::NotUtf8,
        Self::UnclosedFrontMatter,
        Self::MalformedKeyValue,
        Self::UnknownKey,
        Self::InvalidValue,
        Self::DuplicateKey,
        Self::DuplicateSlideId,
        Self::NoSlides,
        Self::LimitExceeded,
        Self::DeckMissing,
        Self::DeckUnreadable,
        Self::HtmlBlock,
        Self::HtmlInline,
        Self::HtmlComment,
        Self::SetextHeading,
        Self::HeadingTooDeep,
        Self::Footnote,
        Self::TaskList,
        Self::Math,
        Self::IndentedCode,
        Self::LinkScheme,
        Self::ImagePlacement,
        Self::QuoteContent,
        Self::HardBreak,
        Self::NotesCount,
        Self::ThematicBreak,
        Self::OutsideSubset,
        Self::ListItemContent,
        Self::TableCells,
        Self::EmptyBlock,
        Self::UnresolvedReference,
        Self::ImageExtension,
        Self::MasterMissing,
        Self::UnknownMaster,
        Self::NoSlotForBlock,
        Self::RequiredSlotEmpty,
        Self::SectionCount,
        Self::CapacityExceeded,
        Self::TitlePosition,
        Self::UnknownSlideId,
        Self::VerticalOverflow,
        Self::HorizontalOverflow,
        Self::MultiplePages,
        Self::DecorOverflow,
        Self::ThemeToml,
        Self::ThemeSchema,
        Self::ThemeValue,
        Self::RegionOutsidePage,
        Self::RegionOverlap,
        Self::BelowMinimumSize,
        Self::UndefinedReference,
        Self::BindingConflict,
        Self::NoMasterOrSlot,
        Self::MissingFace,
        Self::LineHeightBelowFace,
        Self::CodeThemeUnknown,
        Self::LowContrast,
        Self::UnknownTheme,
        Self::ThemeFile,
        Self::FontMissing,
        Self::FontDigest,
        Self::FontUnreadable,
        Self::MissingGlyph,
        Self::ImageMissing,
        Self::ImageUnreadable,
        Self::ImageKind,
        Self::FamilyMismatch,
        Self::FamilyUnknown,
        Self::FontNotInstalled,
        Self::Publish,
        Self::ThemeAccess,
        Self::ResourceAccess,
        Self::TypstCompile,
        Self::MarkerMissing,
        Self::OracleDisagreement,
        Self::PdfExport,
        Self::EmptySlide,
        Self::LowResolution,
        Self::UnknownLanguage,
        Self::MissingAlt,
        Self::NoTitle,
        Self::CjkWithoutLang,
        Self::NoLang,
        Self::FallbackWeight,
        Self::ManyHues,
        Self::VividPaper,
        Self::BareBackdrop,
        Self::TypstWarning,
    ];

    /// The stable code, such as `E0401`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Internal => "E0001",
            Self::NotUtf8 => "E0101",
            Self::UnclosedFrontMatter => "E0102",
            Self::MalformedKeyValue => "E0103",
            Self::UnknownKey => "E0104",
            Self::InvalidValue => "E0105",
            Self::DuplicateKey => "E0106",
            Self::DuplicateSlideId => "E0107",
            Self::NoSlides => "E0108",
            Self::LimitExceeded => "E0110",
            Self::DeckMissing => "E0111",
            Self::DeckUnreadable => "E0112",
            Self::HtmlBlock => "E0201",
            Self::HtmlInline => "E0202",
            Self::HtmlComment => "E0203",
            Self::SetextHeading => "E0204",
            Self::HeadingTooDeep => "E0205",
            Self::Footnote => "E0206",
            Self::TaskList => "E0207",
            Self::Math => "E0208",
            Self::IndentedCode => "E0209",
            Self::LinkScheme => "E0210",
            Self::ImagePlacement => "E0212",
            Self::QuoteContent => "E0213",
            Self::HardBreak => "E0214",
            Self::NotesCount => "E0215",
            Self::ThematicBreak => "E0216",
            Self::OutsideSubset => "E0217",
            Self::ListItemContent => "E0218",
            Self::TableCells => "E0219",
            Self::EmptyBlock => "E0220",
            Self::UnresolvedReference => "E0221",
            Self::ImageExtension => "E0222",
            Self::MasterMissing => "E0301",
            Self::UnknownMaster => "E0302",
            Self::NoSlotForBlock => "E0303",
            Self::RequiredSlotEmpty => "E0304",
            Self::SectionCount => "E0305",
            Self::CapacityExceeded => "E0306",
            Self::TitlePosition => "E0307",
            Self::UnknownSlideId => "E0308",
            Self::VerticalOverflow => "E0401",
            Self::HorizontalOverflow => "E0402",
            Self::MultiplePages => "E0403",
            Self::DecorOverflow => "E0404",
            Self::ThemeToml => "E0501",
            Self::ThemeSchema => "E0502",
            Self::ThemeValue => "E0503",
            Self::RegionOutsidePage => "E0504",
            Self::RegionOverlap => "E0505",
            Self::BelowMinimumSize => "E0506",
            Self::UndefinedReference => "E0507",
            Self::BindingConflict => "E0508",
            Self::NoMasterOrSlot => "E0509",
            Self::MissingFace => "E0510",
            Self::LineHeightBelowFace => "E0511",
            Self::CodeThemeUnknown => "E0512",
            Self::LowContrast => "E0513",
            Self::UnknownTheme => "E0514",
            Self::ThemeFile => "E0515",
            Self::FontMissing => "E0601",
            Self::FontDigest => "E0602",
            Self::FontUnreadable => "E0603",
            Self::MissingGlyph => "E0604",
            Self::ImageMissing => "E0605",
            Self::ImageUnreadable => "E0606",
            Self::ImageKind => "E0607",
            Self::FamilyMismatch => "E0608",
            Self::FamilyUnknown => "E0609",
            Self::FontNotInstalled => "E0610",
            Self::Publish => "E0701",
            Self::ThemeAccess => "E0702",
            Self::ResourceAccess => "E0703",
            Self::TypstCompile => "E0901",
            Self::MarkerMissing => "E0902",
            Self::OracleDisagreement => "E0903",
            Self::PdfExport => "E0904",
            Self::EmptySlide => "W0101",
            Self::LowResolution => "W0103",
            Self::UnknownLanguage => "W0104",
            Self::MissingAlt => "W0105",
            Self::NoTitle => "W0106",
            Self::CjkWithoutLang => "W0107",
            Self::NoLang => "W0108",
            Self::FallbackWeight => "W0502",
            Self::ManyHues => "W0503",
            Self::VividPaper => "W0504",
            Self::BareBackdrop => "W0505",
            Self::TypstWarning => "W0901",
        }
    }

    /// Which kind of failure the code identifies.
    #[must_use]
    pub const fn class(self) -> Class {
        self.properties().0
    }

    /// Whether the code is an error or a warning, which its first letter spells.
    #[must_use]
    pub const fn severity(self) -> Severity {
        self.properties().1
    }

    const fn properties(self) -> (Class, Severity) {
        match self {
            Self::NotUtf8
            | Self::UnclosedFrontMatter
            | Self::MalformedKeyValue
            | Self::UnknownKey
            | Self::InvalidValue
            | Self::DuplicateKey
            | Self::DuplicateSlideId
            | Self::NoSlides
            | Self::LimitExceeded
            | Self::HtmlBlock
            | Self::HtmlInline
            | Self::HtmlComment
            | Self::SetextHeading
            | Self::HeadingTooDeep
            | Self::Footnote
            | Self::TaskList
            | Self::Math
            | Self::IndentedCode
            | Self::LinkScheme
            | Self::ImagePlacement
            | Self::QuoteContent
            | Self::HardBreak
            | Self::NotesCount
            | Self::ThematicBreak
            | Self::OutsideSubset
            | Self::ListItemContent
            | Self::TableCells
            | Self::EmptyBlock
            | Self::UnresolvedReference
            | Self::ImageExtension
            | Self::MasterMissing
            | Self::UnknownMaster
            | Self::NoSlotForBlock
            | Self::RequiredSlotEmpty
            | Self::SectionCount
            | Self::CapacityExceeded
            | Self::TitlePosition
            | Self::UnknownSlideId
            | Self::VerticalOverflow
            | Self::HorizontalOverflow
            | Self::MultiplePages
            | Self::DecorOverflow
            | Self::ThemeToml
            | Self::ThemeSchema
            | Self::ThemeValue
            | Self::RegionOutsidePage
            | Self::RegionOverlap
            | Self::BelowMinimumSize
            | Self::UndefinedReference
            | Self::BindingConflict
            | Self::NoMasterOrSlot
            | Self::MissingFace
            | Self::LineHeightBelowFace
            | Self::CodeThemeUnknown
            | Self::LowContrast
            | Self::UnknownTheme
            | Self::ThemeFile
            | Self::FontMissing
            | Self::FontDigest
            | Self::FontUnreadable
            | Self::MissingGlyph
            | Self::ImageMissing
            | Self::ImageUnreadable
            | Self::ImageKind
            | Self::FamilyMismatch
            | Self::FamilyUnknown
            | Self::FontNotInstalled => (Class::Content, Severity::Error),
            Self::EmptySlide
            | Self::LowResolution
            | Self::UnknownLanguage
            | Self::MissingAlt
            | Self::NoTitle
            | Self::CjkWithoutLang
            | Self::NoLang
            | Self::FallbackWeight
            | Self::ManyHues
            | Self::VividPaper
            | Self::BareBackdrop
            | Self::TypstWarning => (Class::Content, Severity::Warning),
            Self::DeckMissing => (Class::Command, Severity::Error),
            Self::DeckUnreadable | Self::Publish | Self::ThemeAccess | Self::ResourceAccess => {
                (Class::Environment, Severity::Error)
            }
            Self::Internal
            | Self::TypstCompile
            | Self::MarkerMissing
            | Self::OracleDisagreement
            | Self::PdfExport => (Class::Defect, Severity::Error),
        }
    }

    /// Whether the code refuses a Markdown construct, which the subset rules report.
    #[must_use]
    pub const fn is_rejection(self) -> bool {
        matches!(
            self,
            Self::HtmlBlock
                | Self::HtmlInline
                | Self::HtmlComment
                | Self::SetextHeading
                | Self::HeadingTooDeep
                | Self::Footnote
                | Self::TaskList
                | Self::Math
                | Self::IndentedCode
                | Self::LinkScheme
                | Self::ImagePlacement
                | Self::QuoteContent
                | Self::HardBreak
                | Self::NotesCount
                | Self::ThematicBreak
                | Self::OutsideSubset
                | Self::ListItemContent
                | Self::TableCells
                | Self::EmptyBlock
                | Self::UnresolvedReference
                | Self::ImageExtension
        )
    }
}

impl fmt::Display for Code {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A span with the words that explain it.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Label {
    pub span: Span,
    pub text: String,
}

/// The slide a diagnostic belongs to.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct SlideRef {
    /// The slide's number in the deck, counted from one.
    pub number: usize,
    pub id: Option<Identifier>,
    pub master: Option<Identifier>,
}

/// One diagnostic: a code, a message, the spans it points at, and the notes and helps that follow.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Diagnostic {
    pub code: Code,
    pub message: String,
    /// The span the message is about.
    pub primary: Option<Label>,
    /// Further spans that explain the message.
    pub secondary: Vec<Label>,
    pub notes: Vec<String>,
    pub helps: Vec<String>,
    pub slide: Option<SlideRef>,
}

impl Diagnostic {
    #[must_use]
    pub fn image_path(url: &str, fault: crate::ir::InvalidAsset, span: Span) -> Self {
        use crate::ir::{IMAGE_EXTENSIONS, InvalidAsset};
        let reason = match fault {
            InvalidAsset::Empty => "the path is empty",
            InvalidAsset::Absolute => "the path is absolute",
            InvalidAsset::Backslash => "the path holds a backslash",
            InvalidAsset::DotSegment => "the path holds a `.` or `..` segment",
            InvalidAsset::Colon => "the path holds a colon, as a scheme or a drive would",
            InvalidAsset::Extension => {
                return Self::new(
                    Code::ImageExtension,
                    String::from("the image needs a name with a supported extension"),
                )
                .at(span, alloc::format!("`{url}` is the image path"))
                .help(alloc::format!(
                    "use a file name with one of the lowercase extensions `.{}`",
                    IMAGE_EXTENSIONS.join("`, `.")
                ));
            }
        };
        Self::new(Code::ImagePlacement, alloc::format!("an image path that does not stay beside the deck: {reason}"))
            .at(span, alloc::format!("`{url}` is this path"))
            .help(String::from("name the image relative to the deck, with `/` between directories, and keep it inside the deck's directory"))
    }

    const READ_PERMISSIONS: &str = "check the file and its read permissions";

    #[must_use]
    pub fn deck_file(problem: ReadFailure, reason: String) -> Self {
        let (code, help) = match problem {
            ReadFailure::Missing => (Code::DeckMissing, "check the deck path in the command"),
            ReadFailure::System => (Code::DeckUnreadable, Self::READ_PERMISSIONS),
            ReadFailure::TooLarge => (Code::LimitExceeded, "reduce the deck to the byte limit"),
            ReadFailure::NotUtf8 => (Code::NotUtf8, "save the deck as UTF-8"),
        };
        Self::new(code, reason).help(String::from(help))
    }

    fn resource_access(reason: String) -> Self {
        Self::new(Code::ResourceAccess, reason).help(String::from(Self::READ_PERMISSIONS))
    }

    #[must_use]
    pub fn missing_font(file: &crate::theme::FontFile, path: &str) -> Self {
        Self::new(
            Code::FontMissing,
            alloc::format!(
                "the font file `{}` of family `{}` is missing at {path}",
                file.path,
                file.family,
            ),
        )
        .help(String::from(
            "put the file beside the theme, or correct its `path`",
        ))
    }

    /// Only a missing file calls for the theme or installation advice in `missing`.
    #[must_use]
    pub fn font_file(problem: ReadFailure, reason: String, missing: Self) -> Self {
        match problem {
            ReadFailure::Missing => missing,
            ReadFailure::TooLarge => Self::new(Code::LimitExceeded, reason),
            ReadFailure::NotUtf8 => Self::new(Code::FontUnreadable, reason),
            ReadFailure::System => Self::resource_access(reason),
        }
    }

    #[must_use]
    pub fn image_file(
        problem: ReadFailure,
        source: crate::span::Source,
        name: &str,
        path: &str,
        reason: String,
    ) -> Self {
        use crate::span::Source;

        match problem {
            ReadFailure::Missing => Self::new(
                Code::ImageMissing,
                alloc::format!("the image `{name}` is missing at {path}"),
            )
            .help(String::from(match source {
                Source::Deck => "check the path, which is relative to the deck",
                Source::Theme | Source::ParentTheme(_) => {
                    "check the path relative to the theme directory"
                }
            })),
            ReadFailure::TooLarge => {
                Self::new(Code::LimitExceeded, reason).help(String::from("shrink the image"))
            }
            ReadFailure::NotUtf8 => Self::new(Code::ImageUnreadable, reason),
            ReadFailure::System => Self::resource_access(reason),
        }
    }

    #[must_use]
    pub fn unknown_theme(name: &str, choices: &str) -> Self {
        Self::new(
            Code::UnknownTheme,
            alloc::format!("no built-in theme is named `{name}`"),
        )
        .help(alloc::format!("the built-in themes are {choices}"))
        .help(String::from(
            "for a custom theme, name a directory with `theme.toml`",
        ))
    }

    #[must_use]
    pub fn theme_file(problem: ReadFailure, reason: String) -> Self {
        let (code, help) = match problem {
            ReadFailure::Missing => (
                Code::ThemeFile,
                "name a directory that holds `theme.toml`, or a built-in theme",
            ),
            ReadFailure::TooLarge => (Code::ThemeFile, "reduce the theme file to the byte limit"),
            ReadFailure::NotUtf8 => (Code::ThemeFile, "save the theme file as UTF-8"),
            ReadFailure::System => (Code::ThemeAccess, Self::READ_PERMISSIONS),
        };
        Self::new(code, reason).help(String::from(help))
    }

    /// Typst 0.15.1 identifies unstable layout by a summary followed by detailed warnings.
    #[must_use]
    pub fn typst_warning(message: &str, hints: &[String]) -> Self {
        const UNSTABLE_LAYOUT: &str = "document did not converge within five attempts";
        let mut diagnostic = if message == UNSTABLE_LAYOUT {
            Self::new(Code::TypstCompile, String::from(message)).help(String::from(
                "report the layout failure with the deck and theme",
            ))
        } else {
            Self::new(Code::TypstWarning, String::from(message))
        };
        diagnostic.notes.extend_from_slice(hints);
        diagnostic
    }

    /// A diagnostic with its code and message and nothing else yet.
    #[must_use]
    pub const fn new(code: Code, message: String) -> Self {
        Self {
            code,
            message,
            primary: None,
            secondary: Vec::new(),
            notes: Vec::new(),
            helps: Vec::new(),
            slide: None,
        }
    }

    /// The same diagnostic pointing at `span` with `text` beside it.
    #[must_use]
    pub fn at(mut self, span: Span, text: String) -> Self {
        self.primary = Some(Label { span, text });
        self
    }

    /// The same diagnostic with a further span explained by `text`.
    #[must_use]
    pub fn also_at(mut self, span: Span, text: String) -> Self {
        self.secondary.push(Label { span, text });
        self
    }

    #[must_use]
    pub fn note(mut self, text: String) -> Self {
        self.notes.push(text);
        self
    }

    #[must_use]
    pub fn help(mut self, text: String) -> Self {
        self.helps.push(text);
        self
    }

    #[must_use]
    pub fn on_slide(mut self, slide: SlideRef) -> Self {
        self.slide = Some(slide);
        self
    }

    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.code.severity()
    }
}

/// Put primary spans in source order without reordering ties or diagnostics without a location.
pub fn sort_by_position(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by_key(|diagnostic| {
        let start = diagnostic
            .primary
            .as_ref()
            .map(|label| (label.span.source, label.span.start));
        (start.is_none(), start)
    });
}

/// The most urgent remedy, if the build has to stop.
#[must_use]
pub fn failure_class(diagnostics: &[Diagnostic], deny_warnings: bool) -> Option<Class> {
    diagnostics
        .iter()
        .filter(|item| deny_warnings || item.severity() == Severity::Error)
        .map(|item| item.code.class())
        .max()
}

/// Whether any diagnostic is an error.
#[must_use]
pub fn has_error(diagnostics: &[Diagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity() == Severity::Error)
}

/// How many errors and warnings belong to one slide.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SlideCounts {
    pub errors: usize,
    pub warnings: usize,
}

/// Count only diagnostics that refer to a slide.
#[must_use]
pub fn counts_by_slide(diagnostics: &[Diagnostic]) -> BTreeMap<usize, SlideCounts> {
    let mut totals = BTreeMap::<usize, SlideCounts>::new();
    for diagnostic in diagnostics {
        if let Some(at) = &diagnostic.slide {
            let counts = totals.entry(at.number).or_default();
            match diagnostic.severity() {
                Severity::Error => counts.errors = counts.errors.saturating_add(1),
                Severity::Warning => counts.warnings = counts.warnings.saturating_add(1),
            }
        }
    }
    totals
}

/// The terminal build accepts warnings.
#[must_use]
pub fn build_verdict(diagnostics: &[Diagnostic]) -> Verdict {
    if has_error(diagnostics) {
        Verdict::Failed
    } else {
        Verdict::Passed
    }
}

#[cfg(test)]
mod tests {
    use super::{Code, Diagnostic, Severity, has_error};
    use crate::span::Span;
    use alloc::string::String;
    use alloc::vec;

    #[test]
    fn rejected_image_urls_name_the_fault_at_the_url() {
        use crate::ir::InvalidAsset;
        let site = Span::line(7, 10);
        for (url, why, term) in [
            ("", InvalidAsset::Empty, "empty"),
            ("/a.png", InvalidAsset::Absolute, "absolute"),
            (r"folder\a.png", InvalidAsset::Backslash, "backslash"),
            ("../a.png", InvalidAsset::DotSegment, "segment"),
            ("x:a.png", InvalidAsset::Colon, "colon"),
        ] {
            let error = Diagnostic::image_path(url, why, site);
            assert_eq!(error.code, Code::ImagePlacement);
            assert!(error.message.contains(term));
            let label = error.primary.unwrap();
            assert_eq!(label.span, site);
            assert!(label.text.contains(url));
            assert!(error.helps[0].contains("relative to the deck"));
        }
        let bad = Diagnostic::image_path("a.txt", InvalidAsset::Extension, site);
        assert_eq!(bad.code, Code::ImageExtension);
        assert_eq!(bad.primary.unwrap().span, site);
        assert!(bad.helps[0].contains(".png"));
    }

    #[test]
    fn deck_and_theme_read_failures_explain_the_right_repair() {
        use super::ReadFailure::{Missing, NotUtf8, System, TooLarge};
        for (failure, code, help) in [
            (Missing, Code::DeckMissing, "deck path"),
            (System, Code::DeckUnreadable, "permissions"),
            (TooLarge, Code::LimitExceeded, "reduce the deck"),
            (NotUtf8, Code::NotUtf8, "save the deck as UTF-8"),
        ] {
            let error = Diagnostic::deck_file(failure, String::from("talk.md"));
            assert_eq!(error.code, code);
            assert_eq!(error.message, "talk.md");
            assert!(error.helps[0].contains(help));
        }
        for (failure, code, help) in [
            (Missing, Code::ThemeFile, "theme.toml"),
            (System, Code::ThemeAccess, "permissions"),
            (TooLarge, Code::ThemeFile, "reduce the theme file"),
            (NotUtf8, Code::ThemeFile, "save the theme file as UTF-8"),
        ] {
            let error = Diagnostic::theme_file(failure, String::from("theme.toml"));
            assert_eq!(error.code, code);
            assert_eq!(error.message, "theme.toml");
            assert!(error.helps[0].contains(help));
        }
        let error = Diagnostic::unknown_theme("plan", "plain, studio");
        assert_eq!(error.code, Code::UnknownTheme);
        assert!(error.message.contains("plan"));
        assert!(error.helps[0].contains("plain, studio"));
        assert!(error.helps[1].contains("theme.toml"));
    }

    #[test]
    fn image_and_font_reads_keep_the_resource_and_failure_distinct() {
        use super::ReadFailure::{Missing, NotUtf8, System, TooLarge};
        use crate::span::Source;
        use crate::theme::{DIGEST_DIGITS, Digest, FamilyName, FontFile};
        let file = FontFile {
            family: FamilyName::new("Ink").unwrap(),
            path: String::from("pen.ttf"),
            sha256: Digest::new(&"a".repeat(DIGEST_DIGITS)).unwrap(),
        };
        let absent = Diagnostic::missing_font(&file, "fonts/pen.ttf");
        assert_eq!(absent.code, Code::FontMissing);
        for term in ["Ink", "pen.ttf", "fonts/pen.ttf"] {
            assert!(absent.message.contains(term));
        }
        assert!(absent.helps[0].contains("beside the theme"));
        let font = |failure| Diagnostic::font_file(failure, String::from("reason"), absent.clone());
        let image = |failure, source| {
            Diagnostic::image_file(
                failure,
                source,
                "ink",
                "images/ink.png",
                String::from("reason"),
            )
        };
        assert_eq!(font(Missing), absent);
        for (source, base) in [
            (Source::Deck, "deck"),
            (Source::Theme, "theme directory"),
            (Source::ParentTheme("plain"), "theme directory"),
        ] {
            let error = image(Missing, source);
            assert_eq!(error.code, Code::ImageMissing);
            assert!(error.message.contains("images/ink.png"));
            assert!(error.helps[0].contains(base));
        }
        for (failure, font_code, image_code) in [
            (System, Code::ResourceAccess, Code::ResourceAccess),
            (TooLarge, Code::LimitExceeded, Code::LimitExceeded),
            (NotUtf8, Code::FontUnreadable, Code::ImageUnreadable),
        ] {
            let face = font(failure);
            let picture = image(failure, Source::Deck);
            assert_eq!(face.code, font_code);
            assert_eq!(picture.code, image_code);
            for error in [face, picture] {
                assert_eq!(error.message, "reason");
                if failure == System {
                    assert!(error.helps[0].contains("permissions"));
                }
            }
        }
    }

    #[test]
    fn only_the_convergence_summary_stops_layout() {
        let hints = [String::from("first"), String::from("second")];
        for (message, expected) in [
            (
                "document did not converge within five attempts",
                Code::TypstCompile,
            ),
            (
                "document did not converge within five attempts.",
                Code::TypstWarning,
            ),
            ("unsupported element", Code::TypstWarning),
        ] {
            let warning = Diagnostic::typst_warning(message, &hints);
            assert_eq!(warning.code, expected);
            assert_eq!(warning.notes, hints);
            assert_eq!(warning.message, message);
            assert_eq!(warning.helps.is_empty(), expected == Code::TypstWarning);
        }
    }

    #[test]
    fn the_most_urgent_failure_wins_under_both_warning_policies() {
        use super::{Class, failure_class};
        let make = |code| Diagnostic::new(code, String::new());
        assert_eq!(failure_class(&[], true), None);
        let warnings = [make(Code::TypstWarning)];
        assert_eq!(failure_class(&warnings, false), None);
        assert_eq!(failure_class(&warnings, true), Some(Class::Content));
        let mut mixed = warnings.to_vec();
        for (code, class) in [
            (Code::HtmlBlock, Class::Content),
            (Code::DeckMissing, Class::Command),
            (Code::ThemeAccess, Class::Environment),
            (Code::TypstCompile, Class::Defect),
        ] {
            mixed.push(make(code));
            for deny in [false, true] {
                assert_eq!(failure_class(&mixed, deny), Some(class));
                mixed.reverse();
                assert_eq!(failure_class(&mixed, deny), Some(class));
            }
        }
    }

    #[test]
    fn only_a_unique_nearby_font_family_is_suggested() {
        let nearby = Diagnostic::unknown_family("Bank", &["Bark", "Shippori"]);
        assert_eq!(nearby.code, Code::FamilyUnknown);
        assert_eq!(nearby.helps, ["the closest family is `Bark`"]);
        assert_eq!(nearby.notes, vec::Vec::<String>::new());
        let tied = Diagnostic::unknown_family("Bank", &["Bark", "Band"]).used_in_theme_text();
        assert!(tied.helps[0].contains("sivi fonts list"));
        assert_eq!(tied.notes, ["the theme sets text in it"]);
    }

    #[test]
    fn a_builtin_font_failure_differs_from_a_missing_theme_file() {
        let broken = Diagnostic::builtin_font_failure(String::from("bad catalog"));
        assert_eq!(broken.code, Code::Internal);
        assert_eq!(broken.message, "bad catalog");
        let missing = Diagnostic::builtin_font("serif.ttf");
        assert_eq!(missing.code, Code::FontMissing);
        assert_eq!(
            missing.message,
            "the built-in theme names the font file `serif.ttf`, which it cannot carry"
        );
    }

    #[test]
    fn a_deck_image_points_at_its_first_use_and_names_the_expected_format() {
        use crate::ir::AssetRef;
        let slide = super::SlideRef {
            number: 7,
            id: None,
            master: None,
        };
        let path = AssetRef::new("images/map.png").unwrap();
        let mismatch = Diagnostic::image_kind(&path);
        assert_eq!(mismatch.code, Code::ImageKind);
        assert_eq!(
            mismatch.message,
            "the image `images/map.png` is not a png file"
        );
        assert!(mismatch.helps[0].contains("jpeg"));
        assert_eq!(mismatch.clone().at_deck_image(None), mismatch);
        let span = Span::line(39, 12);
        let at = mismatch.at_deck_image(Some((span, slide.clone())));
        assert_eq!(at.slide, Some(slide));
        assert_eq!(at.primary.unwrap().span, span);
        let absent = Diagnostic::builtin_image("photo.jpg");
        assert_eq!(absent.code, Code::ImageMissing);
        assert!(absent.message.contains("`photo.jpg`"));
    }

    #[test]
    fn a_compile_failure_quotes_characters_at_a_byte_offset_before_the_hints() {
        use alloc::format;
        let excerpt = "語".repeat(78);
        let source = format!("国A\n{excerpt}X");
        let hints = [String::from("first"), String::from("second")];
        let failure = Diagnostic::typst_failure("bad call", &hints, &source, Some(3));
        assert_eq!(failure.code, Code::TypstCompile);
        assert_eq!(
            failure.message,
            "the generated Typst source failed to compile: bad call"
        );
        assert_eq!(
            failure.notes,
            [
                format!("at byte 3 of the generated source: `A {excerpt}`"),
                String::from("Typst hints: first"),
                String::from("Typst hints: second"),
            ]
        );
        assert_eq!(
            failure.helps,
            ["this is a defect of sivi or of the theme; report it with the deck and the theme"]
        );
        let missing = Diagnostic::typst_failure("failed", &[], &source, None);
        assert_eq!(missing.notes, vec::Vec::<String>::new());
        let split = Diagnostic::typst_failure("failed", &[], &source, Some(1));
        assert_eq!(split.notes, ["at byte 1 of the generated source: ``"]);
    }

    #[test]
    fn the_verdict_counts_global_errors_but_slide_totals_do_not() {
        use super::{SlideRef, build_verdict, counts_by_slide};
        use crate::ui_rules::Verdict;
        let at = |number| SlideRef {
            number,
            id: None,
            master: None,
        };
        let warning = Diagnostic::new(Code::EmptySlide, String::new()).on_slide(at(2));
        let error = Diagnostic::new(Code::UnknownMaster, String::new()).on_slide(at(5));
        let global = Diagnostic::new(Code::Internal, String::new());
        assert_eq!(
            build_verdict(core::slice::from_ref(&warning)),
            Verdict::Passed
        );
        let global_only = [warning.clone(), global];
        assert_eq!(build_verdict(&global_only), Verdict::Failed);
        assert_eq!(counts_by_slide(&global_only).len(), 1);
        let mixed = [warning.clone(), error, warning];
        assert_eq!(build_verdict(&mixed), Verdict::Failed);
        let totals = counts_by_slide(&mixed);
        assert_eq!(totals.len(), 2);
        let second = totals.get(&2).unwrap();
        let fifth = totals.get(&5).unwrap();
        assert_eq!((second.errors, second.warnings), (0, 2));
        assert_eq!((fifth.errors, fifth.warnings), (1, 0));
    }

    #[test]
    fn source_order_uses_only_the_primary_start_and_keeps_ties() {
        use crate::span::{LineColumn, Source};

        let fault = |name| Diagnostic::new(Code::ThemeSchema, String::from(name));
        let at = |name, span| fault(name).at(span, String::new());
        let start = Span::line(1, 1);
        let second = LineColumn::new(2, 5);
        let mut messages = [
            fault("first note"),
            at("parent", start.in_source(Source::ParentTheme("plain"))),
            at("theme", start.in_source(Source::Theme)).also_at(start, String::new()),
            at("column", Span::new(second, second)),
            at("longer", Span::line(2, 4)),
            fault("second note"),
            at("shorter", Span::line(2, 1)),
            at("deck", start),
        ];
        super::sort_by_position(&mut messages);
        assert_eq!(
            messages.map(|d| d.message),
            [
                "deck",
                "longer",
                "shorter",
                "column",
                "theme",
                "parent",
                "first note",
                "second note"
            ]
        );
    }

    #[test]
    fn the_catalog_omits_the_line_estimate_and_fill_warning() {
        let codes = Code::ALL.map(Code::as_str);
        assert_eq!(
            codes
                .iter()
                .find(|&&code| matches!(code, "E0405" | "W0102")),
            None
        );
        assert!(codes.contains(&"E0404"));
        assert!(codes.contains(&"W0103"));
    }

    #[test]
    fn publication_has_an_output_code() {
        assert_eq!(Code::Publish.as_str(), "E0701");
    }

    #[test]
    fn codes_spell_their_severity_and_read_back() {
        assert_eq!(Code::VerticalOverflow.as_str(), "E0401");
        assert_eq!(Code::VerticalOverflow.severity(), Severity::Error);
        assert_eq!(Code::EmptySlide.as_str(), "W0101");
        assert_eq!(Code::EmptySlide.severity(), Severity::Warning);
        assert_eq!(alloc::format!("{}", Code::HtmlComment), "E0203");
        assert!(Code::HtmlComment.is_rejection());
        assert!(!Code::VerticalOverflow.is_rejection());
    }

    #[test]
    fn a_diagnostic_collects_its_spans_notes_and_helps() {
        let diagnostic = Diagnostic::new(Code::HtmlBlock, String::from("raw HTML"))
            .at(Span::line(3, 5), String::from("here"))
            .also_at(Span::line(1, 2), String::from("and here"))
            .note(String::from("a note"))
            .help(String::from("a help"));
        assert_eq!(
            diagnostic.primary.as_ref().map(|label| label.span),
            Some(Span::line(3, 5))
        );
        assert_eq!(diagnostic.secondary.len(), 1);
        assert_eq!(diagnostic.notes, vec![String::from("a note")]);
        assert_eq!(diagnostic.helps, vec![String::from("a help")]);
        assert!(has_error(core::slice::from_ref(&diagnostic)));
        let warning = Diagnostic::new(Code::EmptySlide, String::from("empty"));
        assert!(!has_error(&[warning]));
        assert!(!has_error(&[]));
    }
}
