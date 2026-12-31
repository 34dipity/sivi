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

struct Declaration<'src> {
    path: String,
    key: Range<usize>,
    value: &'src Spanned<DeValue<'src>>,
}

pub(crate) struct Locations<'src> {
    declaration: Option<Declaration<'src>>,
    pub(crate) lines: &'src LineStarts,
    table: &'src DeTable<'src>,
}

impl<'src> Locations<'src> {
    pub(crate) const fn new(lines: &'src LineStarts, table: &'src DeTable<'src>) -> Self {
        Self {
            lines,
            table,
            declaration: None,
        }
    }

    /// Look up the literal name before interpreting any dots or brackets in field paths.
    pub(crate) fn named(&self, parent: &str, name: &str) -> Option<Self> {
        let entries = self.value(parent)?.get_ref().as_table()?;
        let (key, value) = entries.get_key_value(name)?;
        Some(Self {
            lines: self.lines,
            table: self.table,
            declaration: Some(Declaration {
                path: format!("{parent}.{name}"),
                key: key.span(),
                value,
            }),
        })
    }

    pub(crate) fn value(&self, path: &str) -> Option<&'src Spanned<DeValue<'src>>> {
        let (mut table, path) = if let Some(item) = &self.declaration {
            let suffix = path.strip_prefix(&item.path)?;
            if suffix.is_empty() {
                return Some(item.value);
            }
            (item.value.get_ref().as_table()?, suffix.strip_prefix('.')?)
        } else {
            (self.table, path)
        };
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

    pub(crate) fn key_at(&self, path: &str, index: usize) -> Option<Range<usize>> {
        let table = self.value(path)?.get_ref().as_table()?;
        table.keys().nth(index).map(Spanned::span)
    }

    pub(crate) fn key(&self, path: &str) -> Option<Range<usize>> {
        let item = self.declaration.as_ref()?;
        (path == item.path).then(|| item.key.clone())
    }

    pub(crate) fn range(&self, path: &str) -> Option<Range<usize>> {
        if let Some(value) = self.value(path) {
            return Some(value.span());
        }
        let item = self.declaration.as_ref()?;
        path.strip_prefix(&item.path)?.strip_prefix('.')?;
        Some(item.key.clone())
    }
}
