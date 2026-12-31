//! Byte positions in the TOML source of a theme.

use sivi_core::diagnostic::Diagnostic;
use sivi_core::span::{LineColumn, Source, Span};
use std::ops::Range;

pub(crate) struct LineStarts(Vec<usize>);

impl LineStarts {
    pub(crate) fn new(text: &str) -> Self {
        let breaks = text
            .match_indices('\n')
            .map(|(index, _)| index.saturating_add(1));
        Self(std::iter::once(0).chain(breaks).collect())
    }

    /// The last byte of a token can fall inside a multibyte character.
    pub(crate) fn position(&self, byte: usize) -> LineColumn {
        let line = self.0.partition_point(|start| *start <= byte);
        let start = self
            .0
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or_default();
        LineColumn::new(line, byte.saturating_sub(start).saturating_add(1))
    }

    pub(crate) fn locate(&self, diagnostic: Diagnostic, range: Option<Range<usize>>) -> Diagnostic {
        let Some(range) = range else {
            return diagnostic;
        };
        let last = range.end.saturating_sub(1).max(range.start);
        let span = Span::new(self.position(range.start), self.position(last));
        diagnostic.at(span.in_source(Source::Theme), String::from("here"))
    }
}
