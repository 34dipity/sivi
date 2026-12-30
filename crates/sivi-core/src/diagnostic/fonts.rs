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
