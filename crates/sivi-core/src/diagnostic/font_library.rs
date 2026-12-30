//! Diagnostics for families in the local font library.
use super::{Code, Diagnostic};
use crate::master_rules::closest_text;
use alloc::format;
use alloc::string::String;

impl Diagnostic {
    #[must_use]
    pub fn unknown_family(name: &str, candidates: &[&str]) -> Self {
        let diagnostic = Self::new(
            Code::FamilyUnknown,
            format!("the family `{name}` is neither bundled nor in the font catalog"),
        );
        match closest_text(name, candidates.iter().copied()) {
            Some(closest) => diagnostic.help(format!("the closest family is `{closest}`")),
            None => diagnostic.help(String::from(
                "name a bundled family, a family of `sivi fonts list`, or a file under `[[fonts]]`",
            )),
        }
    }

    #[must_use]
    pub fn used_in_theme_text(self) -> Self {
        self.note(String::from("the theme sets text in it"))
    }
}
