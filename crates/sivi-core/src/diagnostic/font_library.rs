//! Diagnostics for families in the local font library.
use super::{Code, Diagnostic};
use crate::master_rules::closest_text;
use alloc::format;
use alloc::string::String;

fn install_command(name: &str) -> String {
    format!("sivi fonts install \"{name}\"")
}

impl Diagnostic {
    #[must_use]
    pub fn font_not_installed(
        name: &str,
        listing: &str,
        size: &str,
        license: &str,
        configured: bool,
    ) -> Self {
        let command = install_command(name);
        let help = if configured {
            format!("run `{command}`")
        } else {
            format!("set SIVI_HOME to a directory for installed fonts, then run `{command}`")
        };
        Self::new(
            Code::FontNotInstalled,
            format!("the family `{name}` is not installed"),
        )
        .note(format!(
            "`{listing}` is {size} from Google Fonts under {license}"
        ))
        .help(help)
    }

    #[must_use]
    pub fn installed_digest(name: &str, file: &str, expected: &str, actual: &str) -> Option<Self> {
        (expected != actual).then(|| {
            let message = format!(
                "the installed file `{file}` of `{name}` does not match the digest the catalog pins"
            );
            Self::new(Code::FontDigest, message)
                .note(format!("the file's digest is {actual}"))
                .help(format!("run `{}` again", install_command(name)))
        })
    }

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

#[cfg(test)]
mod tests {
    use super::{Code, Diagnostic};

    #[test]
    fn repair_the_font_library_under_its_configured_home() {
        let absent = |home| Diagnostic::font_not_installed("Ink", "Pen", "1.1 MB", "OFL", home);
        assert_eq!(absent(false).code, Code::FontNotInstalled);
        assert!(absent(false).helps[0].contains("SIVI_HOME"));
        let known = absent(true);
        assert_eq!(known.helps, ["run `sivi fonts install \"Ink\"`"]);
        assert_eq!(known.notes, ["`Pen` is 1.1 MB from Google Fonts under OFL"]);
        let check = |found: &str| Diagnostic::installed_digest("Ink", "a.ttf", "abc", found);
        assert_eq!(check("abc"), None);
        let stale = check("old").unwrap();
        assert_eq!(stale.code, Code::FontDigest);
        assert_eq!(stale.notes, ["the file's digest is old"]);
        assert_eq!(stale.helps, ["run `sivi fonts install \"Ink\"` again"]);
    }
}
