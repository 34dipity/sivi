//! Byte positions in the TOML source of a theme.

use sivi_core::diagnostic::Diagnostic;
use sivi_core::span::{LineColumn, Source, Span};
use std::ops::Range;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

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

pub(crate) struct Locations<'src> {
    pub(crate) lines: &'src LineStarts,
    table: &'src DeTable<'src>,
}

impl<'src> Locations<'src> {
    pub(crate) const fn new(lines: &'src LineStarts, table: &'src DeTable<'src>) -> Self {
        Self { lines, table }
    }

    pub(crate) fn value(&self, path: &str) -> Option<&'src Spanned<DeValue<'src>>> {
        let mut table = self.table;
        let mut fields = path.split('.').peekable();
        while let Some(field) = fields.next() {
            let value = if let Some((name, suffix)) = field.split_once('[') {
                let index = suffix.strip_suffix(']')?.parse::<usize>().ok()?;
                table.get(name)?.get_ref().get(index)?
            } else {
                table.get(field)?
            };
            if fields.peek().is_none() {
                return Some(value);
            }
            table = value.get_ref().as_table()?;
        }
        None
    }

    pub(crate) fn locate(&self, path: &str, diagnostic: Diagnostic) -> Diagnostic {
        self.lines
            .locate(diagnostic, self.value(path).map(Spanned::span))
    }
}
