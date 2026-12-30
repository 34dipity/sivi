//! Compile a deck and keep offsets into other files separate from ranges in the generated source.

use crate::world::SiviWorld;
use std::fmt;
use std::ops::Range;
use typst::WorldExt;
use typst::diag::{SourceDiagnostic, Warned};
use typst_layout::PagedDocument;

/// A compiled deck and the warnings Typst raised while compiling it.
#[derive(Debug)]
pub struct Compiled {
    pub document: PagedDocument,
    pub warnings: Vec<Diagnostic>,
}

/// One message from Typst, located in the generated source when it has a location.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub message: String,
    /// The byte range in the generated source, when the message points into it.
    pub range: Option<Range<usize>>,
    pub hints: Vec<String>,
}

/// Why Typst could not compile the deck.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CompileError {
    Typst(Vec<Diagnostic>),
}

impl fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Typst(diagnostics) => {
                write!(formatter, "the generated Typst source failed to compile:")?;
                for diagnostic in diagnostics {
                    write!(formatter, "\n  {}", diagnostic.message)?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for CompileError {}

fn diagnostic(world: &SiviWorld, source: &SourceDiagnostic) -> Diagnostic {
    Diagnostic {
        message: source.message.to_string(),
        range: match source.span.id() {
            Some(id) if id == world.source_text().id() => world.range(source.span),
            _ => None,
        },
        hints: source.hints.iter().map(|hint| hint.v.to_string()).collect(),
    }
}

/// Compiles the world's main source into pages.
///
/// # Errors
///
/// Returns every error Typst reported when the source does not compile.
pub fn compile(world: &SiviWorld) -> Result<Compiled, CompileError> {
    compile_with_sources(world).map_err(|failures| {
        CompileError::Typst(
            failures
                .into_iter()
                .map(|failure| failure.diagnostic)
                .collect(),
        )
    })
}

/// A compiler error and the file it concerns.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Failure {
    pub diagnostic: Diagnostic,
    /// The virtual path when the error belongs to a file outside the generated source.
    pub external_path: Option<String>,
}

/// Compile the deck and preserve the source of each error.
///
/// # Errors
///
/// Returns every error, including the virtual path of any external file it concerns.
pub fn compile_with_sources(world: &SiviWorld) -> Result<Compiled, Vec<Failure>> {
    let Warned { output, warnings } = typst::compile::<PagedDocument>(world);
    let warnings = warnings
        .iter()
        .map(|warning| diagnostic(world, warning))
        .collect();
    match output {
        Ok(document) => Ok(Compiled { document, warnings }),
        Err(errors) => Err(errors
            .iter()
            .map(|error| Failure {
                diagnostic: diagnostic(world, error),
                external_path: error
                    .span
                    .id()
                    .filter(|id| *id != world.source_text().id())
                    .map(|id| id.vpath().get_without_slash().to_owned()),
            })
            .collect()),
    }
}
