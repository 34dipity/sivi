//! Diagnostics for the compiler and its output.
use super::{Code, Diagnostic};
use alloc::format;
use alloc::string::String;

/// Maximum length of the generated source excerpt, in characters.
const EXCERPT_CHARS: usize = 80;

impl Diagnostic {
    #[must_use]
    pub fn compiler_world(reason: &str) -> Self {
        Self::new(
            Code::Internal,
            format!("the compiler's world cannot be built: {reason}"),
        )
    }

    #[must_use]
    pub fn read_back(reason: &str) -> Self {
        Self::new(
            Code::MarkerMissing,
            format!("the layout could not be read back: {reason}"),
        )
        .help(String::from(
            "this is a defect of sivi; report it with the deck",
        ))
    }

    #[must_use]
    pub fn pdf_export(reason: &str) -> Self {
        Self::new(
            Code::PdfExport,
            format!("the PDF could not be written: {reason}"),
        )
    }

    #[must_use]
    pub fn publication(reason: &str) -> Self {
        Self::new(
            Code::Publish,
            format!("the output could not be published: {reason}"),
        )
        .help(String::from(
            "check that the directory of the output exists and is writable",
        ))
    }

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

#[cfg(test)]
mod tests {
    use super::{Code, Diagnostic};

    #[test]
    fn a_failed_stage_controls_the_code_and_the_remedy() {
        let reason = "unavailable";
        for (failure, code, help) in [
            (Diagnostic::compiler_world(reason), Code::Internal, None),
            (
                Diagnostic::read_back(reason),
                Code::MarkerMissing,
                Some("report it"),
            ),
            (Diagnostic::pdf_export(reason), Code::PdfExport, None),
            (
                Diagnostic::publication(reason),
                Code::Publish,
                Some("writable"),
            ),
        ] {
            assert_eq!(failure.code, code);
            assert!(failure.message.ends_with(reason));
            assert_eq!(failure.helps.len(), usize::from(help.is_some()));
            if let Some(term) = help {
                assert!(failure.helps[0].contains(term));
            }
        }
    }
}
