//! The effective settings a theme declares, in source order within each table.

use super::{Locations, toml_error};
use serde::{Deserialize, de::IntoDeserializer};
use sivi_core::diagnostic::{Code, Diagnostic};
use sivi_core::span::Span;
use toml::{Spanned, Value, de::DeValue};

/// One declared setting and the token that supplied its value.
#[derive(Debug)]
pub struct Setting {
    pub path: String,
    pub value: Value,
    pub span: Span,
}

impl Setting {
    fn is_effective(&self, file: &crate::schema::ThemeFile) -> bool {
        let Some((name, field)) = self
            .path
            .strip_prefix("text.")
            .and_then(|key| key.split_once('.'))
        else {
            return true;
        };
        file.text.get(name).is_some_and(|style| match field {
            "align" => style.align.is_some(),
            "font" => style.font.is_some(),
            _ => true,
        })
    }
}

impl Locations<'_> {
    pub(super) fn settings(
        &self,
        file: &crate::schema::ThemeFile,
    ) -> Result<Vec<Setting>, Vec<Diagnostic>> {
        let mut rows = Vec::new();
        if let Some(parent) = self.masters {
            for (key, item) in &parent.resolved {
                self.visit((key.get_ref(), item), true, &mut rows)?;
            }
        }
        for (key, item) in self.table {
            let name: &str = key.get_ref();
            if !matches!(name, "extends" | "masters") || self.masters.is_none() {
                self.visit((name, item), false, &mut rows)?;
            }
        }
        rows.retain(|row| row.is_effective(file));
        Ok(rows)
    }

    fn visit(
        &self,
        (path, item): (&str, &Spanned<DeValue<'_>>),
        inherited: bool,
        rows: &mut Vec<Setting>,
    ) -> Result<(), Vec<Diagnostic>> {
        if let Some(table) = item.get_ref().as_table() {
            for (name, child) in table {
                let key = format!("{path}.{}", name.get_ref());
                self.visit((&key, child), inherited, rows)?;
            }
            return Ok(());
        }
        if let Some(items) = item.get_ref().as_array()
            && items
                .iter()
                .any(|element| element.get_ref().as_table().is_some())
        {
            for (index, child) in items.iter().enumerate() {
                let key = format!("{path}[{index}]");
                self.visit((&key, child), inherited, rows)?;
            }
            return Ok(());
        }
        let span = if inherited {
            match self.inherited(path) {
                Some(span) => span,
                None if path.starts_with("masters.") => self.lines.span(item.span()),
                None => return Ok(()),
            }
        } else {
            self.lines.span(item.span())
        };
        let path = String::from(path);
        let value = Value::deserialize(item.clone().into_deserializer())
            .map_err(|error| vec![toml_error(self.lines, Code::ThemeSchema, &error)])?;
        rows.push(Setting { path, value, span });
        Ok(())
    }
}
