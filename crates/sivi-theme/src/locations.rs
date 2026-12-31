//! Byte positions in the TOML source of a theme.

use crate::{Declaration, LineStarts, Locations};
use sivi_core::diagnostic::Diagnostic;
use sivi_core::span::{LineColumn, Source, Span};
use std::collections::BTreeMap;
use std::ops::Range;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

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
        diagnostic.at(self.span(range), String::from("here"))
    }

    pub(crate) fn span(&self, range: Range<usize>) -> Span {
        let last = range.end.saturating_sub(1).max(range.start);
        Span::new(self.position(range.start), self.position(last)).in_source(Source::Theme)
    }
}

/// Theme declarations that the font checks can cite after parsing.
#[derive(Debug, Default)]
pub struct FontLocations {
    fields: BTreeMap<String, Span>,
    members: BTreeMap<String, Vec<Span>>,
    extends: Option<Span>,
}

impl FontLocations {
    pub(crate) fn read(file: &crate::schema::ThemeFile, locations: &Locations<'_>) -> Self {
        let mut fields = BTreeMap::new();
        let mut members = BTreeMap::new();
        let mut record = |key: String| {
            if let Some(range) = locations.range(&key) {
                if let Some(items) = locations.members(&key) {
                    members.insert(key.clone(), items);
                }
                fields.insert(key, locations.lines.span(range));
            }
        };
        for key in [
            "typography.font",
            "code.font",
            "code.line_height",
            "inline.strong.weight",
            "inline.emphasis.style",
            "inline.code.font",
        ] {
            record(String::from(key));
        }
        for name in file.text.keys() {
            record(format!("text.{name}.font"));
            record(format!("text.{name}.weight"));
            record(format!("text.{name}.line_height"));
        }
        Self {
            fields,
            members,
            ..Self::default()
        }
    }

    pub(crate) fn inherited(mut self, parent: &'static str, extends: Span, local: Self) -> Self {
        for field in self
            .fields
            .values_mut()
            .chain(self.members.values_mut().flatten())
        {
            *field = field.in_source(Source::ParentTheme(parent));
        }
        self.extends = Some(extends);
        for name in local.fields.keys() {
            self.members.remove(name);
        }
        self.fields.extend(local.fields);
        self.members.extend(local.members);
        self
    }

    fn selected_font(&self, style: &str) -> Option<(String, Span)> {
        let site = self.font(style);
        if style.starts_with("text.")
            && let Some((_, span)) = &site
            && matches!(span.source, Source::ParentTheme(_))
            && let Some(default) = self.fields.get("typography.font")
            && default.source == Source::Theme
        {
            return Some((String::from("typography.font"), *default));
        }
        site
    }

    pub(crate) fn face(
        &self,
        source: crate::faces::FaceSource<'_>,
        diagnostic: Diagnostic,
    ) -> Diagnostic {
        let crate::faces::FaceSource {
            style,
            constraint,
            index,
        } = source;
        let Some((mut name, mut font)) = self.selected_font(style) else {
            return diagnostic;
        };
        if let Some(item) = self.members.get(&name).and_then(|rows| rows.get(index)) {
            font = *item;
            name = format!("{name}[{index}]");
        }
        let other = constraint.and_then(|key| self.fields.get(key).map(|at| (key, *at)));
        if let Some(parent) = self.extends
            && font.source != Source::Theme
        {
            if let Some((key, at)) = other
                && at.source == Source::Theme
            {
                return diagnostic.at(at, String::from(key)).also_at(font, name);
            }
            font = parent;
            name = String::from("extends");
        }
        let issue = diagnostic.at(font, name);
        if let Some((path, at)) = other {
            issue.also_at(at, String::from(path))
        } else {
            issue
        }
    }

    fn font(&self, style: &str) -> Option<(String, Span)> {
        let key = format!("{style}.font");
        if let Some(span) = self.fields.get(&key) {
            return Some((key, *span));
        }
        self.fields
            .get("typography.font")
            .map(|span| (String::from("typography.font"), *span))
    }

    /// Locate the short line height and the font of the affected style.
    #[must_use]
    pub fn line_height(&self, style: &str, diagnostic: Diagnostic) -> Diagnostic {
        let path = format!("{style}.line_height");
        let Some(height) = self.fields.get(&path) else {
            return diagnostic;
        };
        let site = self.selected_font(style);
        if let Some(parent) = self.extends
            && height.source != Source::Theme
        {
            let (name, span) = site
                .filter(|(_, span)| span.source == Source::Theme)
                .unwrap_or_else(|| (String::from("extends"), parent));
            return diagnostic.at(span, name).also_at(*height, path);
        }
        let issue = diagnostic.at(*height, path);
        if let Some((name, span)) = site {
            issue.also_at(span, name)
        } else {
            issue
        }
    }
}

impl<'src> Locations<'src> {
    pub(crate) const fn new(lines: &'src LineStarts, table: &'src DeTable<'src>) -> Self {
        Self {
            lines,
            table,
            declaration: None,
            masters: None,
        }
    }

    /// Look up the literal name before interpreting any dots or brackets in field paths.
    pub(crate) fn named(&self, parent: &str, name: &str) -> Option<Self> {
        let entries = self.value(parent)?.get_ref().as_table()?;
        let (key, value) = entries.get_key_value(name)?;
        Some(Self {
            lines: self.lines,
            table: self.table,
            masters: self.masters,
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
                let Ok(index) = suffix.strip_suffix(']')?.parse::<usize>() else {
                    return None;
                };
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

    /// Read complete master and slot definitions, but locate changes in the original file.
    pub(crate) fn resolved(&self, path: &str) -> Option<&'src Spanned<DeValue<'src>>> {
        if let Some(masters) = self.masters
            && path.starts_with("masters.")
        {
            return Self::new(self.lines, &masters.resolved)
                .value(path)
                .or_else(|| self.value(path));
        }
        self.value(path)
    }

    pub(crate) fn removed_section(&self, path: &str, number: u32) -> Option<String> {
        let masters = self.masters?.original.as_ref()?.get_ref();
        let master = masters.get(path.strip_prefix("masters.")?)?.get_ref();
        let slots = master.get("slots")?.get_ref().as_table()?;
        for (key, slot) in slots {
            let section = slot
                .get_ref()
                .get("section")
                .and_then(|v| v.get_ref().as_integer());
            if section.is_some_and(|n| n.as_str().parse() == Ok(number)) {
                let target = format!("{path}.slots.{}", key.get_ref());
                let field = format!("{target}.section");
                return if self.value(&field).is_some() {
                    Some(field)
                } else {
                    Some(target)
                };
            }
        }
        None
    }
    pub(crate) fn inherited(&self, path: &str) -> Option<Span> {
        let masters = self.masters?;
        if self.value(path).is_some() {
            return None;
        }
        let field = Self::new(&masters.lines, &masters.resolved).value(path)?;
        Some(
            masters
                .lines
                .span(field.span())
                .in_source(Source::ParentTheme(masters.parent)),
        )
    }

    pub(crate) fn key_at(&self, path: &str, index: usize) -> Option<Range<usize>> {
        let table = self.resolved(path)?.get_ref().as_table()?;
        table.keys().nth(index).map(Spanned::span)
    }

    pub(crate) fn key(&self, path: &str) -> Option<Range<usize>> {
        let item = self.declaration.as_ref()?;
        (path == item.path).then(|| item.key.clone())
    }

    fn members(&self, key: &str) -> Option<Vec<Span>> {
        let values = self.value(key)?.get_ref().as_array()?;
        Some(
            values
                .iter()
                .map(|item| self.lines.span(item.span()))
                .collect(),
        )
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
