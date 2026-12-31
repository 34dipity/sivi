//! Byte positions in the TOML source of a theme.

use sivi_core::span::LineColumn;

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
}
