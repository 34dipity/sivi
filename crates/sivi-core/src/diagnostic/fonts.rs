//! Diagnostics for the fonts a theme loads or needs.
use super::{Code, Diagnostic};
use alloc::format;
use alloc::string::String;

/// Why a font file could not be read as a face.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum FaceError {
    /// Not a font file this reader understands.
    Unreadable,
    /// The font names no family in Unicode.
    NoFamily,
    /// The font declares a weight outside one hundred to nine hundred.
    Weight,
}

impl FaceError {
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Unreadable => "not a font file",
            Self::NoFamily => "a font file that names no family",
            Self::Weight => "a font file whose weight lies outside 100 to 900",
        }
    }

    #[must_use]
    pub fn bundled_file(self, file: &str) -> String {
        format!("the bundled font {file} is {}", self.reason())
    }

    #[must_use]
    pub fn declared_file(self, file: &str) -> Diagnostic {
        Diagnostic::new(
            Code::FontUnreadable,
            format!("the font file `{file}` is {}", self.reason()),
        )
    }

    #[must_use]
    pub fn installed_file(self, family: &str) -> Diagnostic {
        Diagnostic::new(
            Code::FontUnreadable,
            format!("an installed file of `{family}` is {}", self.reason()),
        )
    }
}

impl Diagnostic {
    #[must_use]
    pub const fn builtin_font_failure(reason: String) -> Self {
        Self::new(Code::Internal, reason)
    }

    #[must_use]
    pub fn builtin_font(path: &str) -> Self {
        Self::new(
            Code::FontMissing,
            format!("the built-in theme names the font file `{path}`, which it cannot carry"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Code, FaceError};

    #[test]
    fn only_an_invalid_bundled_face_reports_a_compiler_defect() {
        let detail = FaceError::Unreadable.bundled_file("book.ttf");
        let failure = super::Diagnostic::builtin_font_failure(detail);
        assert_eq!(failure.code, Code::Internal);
        assert_eq!(
            failure.message,
            "the bundled font book.ttf is not a font file"
        );
        let file = FaceError::NoFamily.declared_file("book.ttf");
        assert_eq!(file.code, Code::FontUnreadable);
        assert_eq!(
            file.message,
            "the font file `book.ttf` is a font file that names no family"
        );
        let library = FaceError::Weight.installed_file("Book");
        assert_eq!(library.code, Code::FontUnreadable);
        assert!(library.message.contains("`Book`"));
        assert!(library.message.contains("100 to 900"));
    }
}
