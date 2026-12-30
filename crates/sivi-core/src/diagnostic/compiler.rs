//! Diagnostics for the compiler and its output.
use super::{Code, Diagnostic};
use alloc::format;
use alloc::string::String;

/// Maximum length of the generated source excerpt, in characters.
const EXCERPT_CHARS: usize = 80;

impl Diagnostic {
    #[must_use]
    pub fn typst_failure(
        message: &str,
        hints: &[String],
        source: &str,
        byte: Option<usize>,
    ) -> Self {
        let mut diagnostic = Self::new(
            Code::TypstCompile,
            format!("the generated Typst source failed to compile: {message}"),
        );
        if let Some(start) = byte {
            let excerpt: String = source
                .get(start..)
                .unwrap_or("")
                .chars()
                .take(EXCERPT_CHARS)
                .collect();
            diagnostic = diagnostic.note(format!(
                "at byte {start} of the generated source: `{}`",
                excerpt.replace('\n', " ")
            ));
        }
        for hint in hints {
            diagnostic = diagnostic.note(format!("Typst hints: {hint}"));
        }
        diagnostic.help(String::from(
            "this is a defect of sivi or of the theme; report it with the deck and the theme",
        ))
    }
}
