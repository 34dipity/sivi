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
    pub fn declared_digest(file: &crate::theme::FontFile, actual: &str) -> Option<Self> {
        (file.sha256.as_str() != actual).then(|| {
            Self::new(
                Code::FontDigest,
                format!(
                    "the font file `{}` does not match the `sha256` the theme declares",
                    file.path
                ),
            )
            .note(format!("the file's digest is {actual}"))
            .help(String::from(
                "write the digest of the file you ship, as `shasum -a 256` prints it",
            ))
        })
    }

    #[must_use]
    pub fn declared_family(
        file: &crate::theme::FontFile,
        actual: &crate::theme::FamilyName,
    ) -> Option<Self> {
        (&file.family != actual).then(|| {
            Self::new(
                Code::FamilyMismatch,
                format!(
                    "the font file `{}` names the family `{actual}`, not `{}`",
                    file.path, file.family
                ),
            )
            .help(String::from(
                "set `family` to the name the file carries, which the theme's styles then use",
            ))
        })
    }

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
    fn the_declared_digest_and_family_are_checked_separately() {
        use crate::theme::{DIGEST_DIGITS, Digest, FamilyName, FontFile};
        use alloc::string::String;
        let sha = "a".repeat(DIGEST_DIGITS);
        let file = FontFile {
            family: FamilyName::new("Ink").unwrap(),
            path: String::from("pen.ttf"),
            sha256: Digest::new(&sha).unwrap(),
        };
        assert_eq!(super::Diagnostic::declared_digest(&file, &sha), None);
        assert_eq!(
            super::Diagnostic::declared_family(&file, &file.family),
            None
        );
        let digest = super::Diagnostic::declared_digest(&file, "123").unwrap();
        assert_eq!(digest.code, Code::FontDigest);
        assert_eq!(digest.notes, ["the file's digest is 123"]);
        let family =
            super::Diagnostic::declared_family(&file, &FamilyName::new("Pen").unwrap()).unwrap();
        assert_eq!(family.code, Code::FamilyMismatch);
        assert_eq!(
            family.message,
            "the font file `pen.ttf` names the family `Pen`, not `Ink`"
        );
        assert!(family.helps[0].contains("`family`"));
    }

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
