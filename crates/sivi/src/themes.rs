//! Loading the theme a deck names or the command line chooses: the built-in theme, or a directory with `theme.toml` and its font files.

use crate::args::{Format, Rendering};
use crate::cli::{INTERNAL_EXIT_CODE, Run, SUCCESS_EXIT_CODE};
use crate::digest::sha256_hex;
use crate::fonts;
use crate::io;
use crate::library;
use sivi_core::diagnostic::{Diagnostic, has_error};
use sivi_core::text::ThemeRef;
use sivi_core::theme::{FamilyName, FontFile, Theme};
use sivi_theme::faces::{self, Face};
use std::path::{Path, PathBuf};

/// The file a theme directory holds.
pub const THEME_FILE: &str = "theme.toml";
/// The JSON listing's format name and version.
pub const LISTING_FORMAT: &str = "sivi.themes";
pub const LISTING_VERSION: u32 = 1;

/// The names of the carried themes, each in backticks, joined with commas.
fn builtin_names() -> String {
    sivi_theme::BUILTINS
        .iter()
        .map(|theme| format!("`{}`", theme.name))
        .collect::<Vec<_>>()
        .join(", ")
}

/// One carried theme as the listing shows it: its name, its summary, and its master names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Listed {
    pub name: &'static str,
    pub summary: &'static str,
    pub masters: Vec<String>,
}

/// Every carried theme with its masters, read from the text the binary embeds.
///
/// # Errors
///
/// Returns the diagnostics of the first carried theme that fails to load, which is a defect of the build.
pub fn listed() -> Result<Vec<Listed>, Vec<Diagnostic>> {
    sivi_theme::BUILTINS
        .iter()
        .map(|theme| {
            let loaded = sivi_theme::parse(theme.text)?;
            Ok(Listed {
                name: theme.name,
                summary: theme.summary,
                masters: loaded
                    .masters
                    .iter()
                    .map(|master| String::from(master.name.as_str()))
                    .collect(),
            })
        })
        .collect()
}

/// The listing for a person: one line per theme with its summary, and its masters beneath.
#[must_use]
pub fn human_listing(found: &[Listed]) -> String {
    let width = found
        .iter()
        .map(|theme| theme.name.chars().count())
        .max()
        .unwrap_or(0);
    found
        .iter()
        .map(|theme| {
            format!(
                "{:<width$}  {}\n{:width$}  masters: {}\n",
                theme.name,
                theme.summary,
                "",
                theme.masters.join(", ")
            )
        })
        .collect::<Vec<_>>()
        .concat()
}

/// The listing as one JSON document.
#[must_use]
pub fn json_listing(found: &[Listed]) -> String {
    let entries: Vec<serde_json::Value> = found
        .iter()
        .map(|theme| {
            serde_json::json!({
                "name": theme.name,
                "summary": theme.summary,
                "masters": theme.masters,
            })
        })
        .collect();
    let document = serde_json::json!({
        "format": LISTING_FORMAT,
        "version": LISTING_VERSION,
        "themes": entries,
    });
    format!("{document}\n")
}

/// Runs `theme list`.
#[must_use]
pub fn listing(rendering: Rendering) -> Run {
    let found = match listed() {
        Ok(found) => found,
        Err(diagnostics) => {
            return Run {
                stdout: Vec::new(),
                stderr: format!(
                    "error: a carried theme does not load: {}\n",
                    diagnostics
                        .iter()
                        .map(|diagnostic| diagnostic.message.as_str())
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
                code: INTERNAL_EXIT_CODE,
            };
        }
    };
    let stdout = match rendering.format {
        Format::Human => human_listing(&found),
        Format::Json => json_listing(&found),
    };
    Run {
        stdout: stdout.into_bytes(),
        stderr: String::new(),
        code: SUCCESS_EXIT_CODE,
    }
}

/// Which theme to load.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Choice {
    Builtin(String),
    Dir(PathBuf),
}

/// A theme with its text, its label for diagnostics, its directory, its font files, and every face available to it.
#[derive(Clone, Debug)]
pub struct LoadedTheme {
    pub theme: Theme,
    pub text: String,
    /// The built-in name or the path of the theme file, as diagnostics name it.
    pub label: String,
    pub dir: Option<PathBuf>,
    pub fonts: sivi_typst::fonts::LoadedFonts,
    pub faces: Vec<Face>,
}

/// The theme to load: the command line's choice, else the deck's `theme:`, else the built-in theme.
#[must_use]
pub fn choose(option: Option<&str>, head: Option<&ThemeRef>, deck_dir: &Path) -> Choice {
    if let Some(chosen) = option {
        return if sivi_theme::builtin(chosen).is_some() {
            Choice::Builtin(String::from(chosen))
        } else {
            Choice::Dir(PathBuf::from(chosen))
        };
    }
    match head {
        Some(ThemeRef::Builtin(name)) => Choice::Builtin(String::from(name.as_str())),
        Some(ThemeRef::Path(path)) => Choice::Dir(deck_dir.join(path.as_str())),
        None => Choice::Builtin(String::from(sivi_theme::PLAIN_NAME)),
    }
}

/// Reads one font file of the theme, checking its digest, its face, and its family.
fn font(dir: &Path, file: &FontFile, loaded: &mut LoadedTheme) -> Option<Diagnostic> {
    let path = dir.join(&file.path);
    let bytes = match io::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Some(Diagnostic::font_file(
                error.failure(),
                error.to_string(),
                Diagnostic::missing_font(file, &io::path_label(&path)),
            ));
        }
    };
    let digest = sha256_hex(&[&bytes]);
    if let Some(error) = Diagnostic::declared_digest(file, &digest) {
        return Some(error);
    }
    let face = match faces::face(&bytes) {
        Ok(face) => face,
        Err(error) => return Some(error.declared_file(&file.path)),
    };
    if let Some(error) = Diagnostic::declared_family(file, &face.family) {
        return Some(error);
    }
    loaded.faces.push(face);
    loaded.fonts.push(bytes);
    None
}

fn text_of(choice: &Choice) -> Result<(String, String, Option<PathBuf>), Vec<Diagnostic>> {
    match choice {
        Choice::Builtin(name) => sivi_theme::builtin(name).map_or_else(
            || Err(vec![Diagnostic::unknown_theme(name, &builtin_names())]),
            |text| Ok((String::from(text), name.clone(), None)),
        ),
        Choice::Dir(dir) => {
            let path = dir.join(THEME_FILE);
            match io::read_to_string(&path) {
                Ok(text) => Ok((text, io::path_label(&path), Some(dir.clone()))),
                Err(error) => Err(vec![Diagnostic::theme_file(
                    error.failure(),
                    error.to_string(),
                )]),
            }
        }
    }
}

/// What reading the catalog families left: the diagnostics, and the families no face could be read for.
struct CatalogFonts {
    diagnostics: Vec<Diagnostic>,
    absent: Vec<FamilyName>,
}

/// Reads every family the theme sets text in that neither the bundled fonts nor its own files provide, from the library.
fn catalog_fonts(loaded: &mut LoadedTheme, fonts_dir: Option<&Path>) -> CatalogFonts {
    let mut found = CatalogFonts {
        diagnostics: Vec::new(),
        absent: Vec::new(),
    };
    let catalog = match sivi_theme::catalog::catalog() {
        Ok(catalog) => catalog,
        Err(message) => {
            found
                .diagnostics
                .push(Diagnostic::builtin_font_failure(message));
            return found;
        }
    };
    let declared: Vec<FamilyName> = loaded
        .theme
        .fonts
        .iter()
        .map(|file| file.family.clone())
        .collect();
    let wanted: Vec<FamilyName> = loaded.theme.families().into_iter().cloned().collect();
    let bundled = library::bundled_names();
    for family in wanted {
        if declared.contains(&family) || loaded.faces.iter().any(|face| face.family == family) {
            continue;
        }
        let Some(entry) = catalog.family(family.as_str()) else {
            found.diagnostics.push(
                library::unknown_family(family.as_str(), catalog, &bundled).used_in_theme_text(),
            );
            found.absent.push(family);
            continue;
        };
        let Some(dir) = fonts_dir else {
            found.diagnostics.push(library::not_installed(entry, None));
            found.absent.push(family);
            continue;
        };
        match library::read_installed(entry, dir) {
            Ok(files) => {
                for bytes in files {
                    match faces::face(&bytes) {
                        Ok(face) => {
                            loaded.faces.push(face);
                            loaded.fonts.push(bytes);
                        }
                        Err(error) => found.diagnostics.push(error.installed_file(&entry.name)),
                    }
                }
            }
            Err(diagnostic) => {
                found.diagnostics.push(*diagnostic);
                found.absent.push(family);
            }
        }
    }
    found
}

/// Loads and checks the chosen theme, with the warnings it earned, reading catalog families from the library under `fonts_dir`.
///
/// # Errors
///
/// Returns every diagnostic when the theme cannot be read, does not validate, or lacks a font or face it needs.
pub fn load(
    choice: &Choice,
    fonts_dir: Option<&Path>,
) -> Result<(LoadedTheme, Vec<Diagnostic>), Vec<Diagnostic>> {
    inspect(choice, fonts_dir).map_err(|failure| failure.diagnostics)
}

/// The text and location of a rejected theme, including errors found after parsing.
#[derive(Debug)]
pub struct RejectedTheme {
    pub text: String,
    pub label: String,
    pub diagnostics: Vec<Diagnostic>,
}

/// Read and validate a theme while keeping the source for diagnostic excerpts.
///
/// # Errors
///
/// A read failure keeps the requested name and leaves the text empty.
/// A validation failure keeps the exact text that the parser saw.
pub fn inspect(
    choice: &Choice,
    fonts_dir: Option<&Path>,
) -> Result<(LoadedTheme, Vec<Diagnostic>), RejectedTheme> {
    inspect_with_settings(choice, fonts_dir, None)
}

pub(crate) fn inspect_with_settings(
    choice: &Choice,
    fonts_dir: Option<&Path>,
    rows: Option<&mut Vec<sivi_theme::Setting>>,
) -> Result<(LoadedTheme, Vec<Diagnostic>), RejectedTheme> {
    let (text, label, dir) = text_of(choice).map_err(|diagnostics| RejectedTheme {
        text: String::new(),
        label: match choice {
            Choice::Builtin(name) => name.clone(),
            Choice::Dir(path) => io::path_label(path),
        },
        diagnostics,
    })?;
    let parsed = sivi_theme::inspect(&text, rows).and_then(|(theme, locations)| {
        fonts::bundled_faces()
            .map(|faces| (theme, locations, faces))
            .map_err(|message| vec![Diagnostic::builtin_font_failure(message)])
    });
    let (theme, locations, faces) = match parsed {
        Ok(pair) => pair,
        Err(diagnostics) => {
            return Err(RejectedTheme {
                text,
                label,
                diagnostics,
            });
        }
    };
    let mut loaded = LoadedTheme {
        theme,
        text,
        label,
        dir,
        fonts: sivi_typst::fonts::LoadedFonts::bundled(),
        faces,
    };
    let mut diagnostics = Vec::new();
    let files = loaded.theme.fonts.clone();
    for file in &files {
        let Some(theme_dir) = loaded.dir.clone() else {
            diagnostics.push(Diagnostic::builtin_font(&file.path));
            continue;
        };
        if let Some(diagnostic) = font(&theme_dir, file, &mut loaded) {
            diagnostics.push(diagnostic);
        }
    }
    let from_catalog = catalog_fonts(&mut loaded, fonts_dir);
    diagnostics.extend(from_catalog.diagnostics);
    diagnostics.extend(faces::check_availability_at(
        &loaded.theme,
        &loaded.faces,
        &from_catalog.absent,
        &locations,
    ));
    diagnostics.extend(fonts::tight_lines_at(
        &loaded.theme,
        &loaded.fonts,
        &locations,
    ));
    diagnostics.extend(sivi_theme::design::lints(&loaded.theme));
    if has_error(&diagnostics) {
        Err(RejectedTheme {
            text: loaded.text,
            label: loaded.label,
            diagnostics,
        })
    } else {
        Ok((loaded, diagnostics))
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, choose, human_listing, json_listing, listed, load};
    use sivi_core::diagnostic::Code;
    use sivi_core::text::ThemeRef;
    use std::path::{Path, PathBuf};

    #[test]
    fn the_listing_names_every_carried_theme_with_its_fifteen_masters() {
        let found = listed().unwrap();
        assert_eq!(found.len(), sivi_theme::BUILTINS.len());
        for theme in &found {
            assert_eq!(theme.masters.len(), sivi_theme::MASTERS, "{}", theme.name);
            assert_eq!(theme.masters[0], "title");
        }
        let human = human_listing(&found);
        assert!(human.starts_with("plain      BIZ UDPGothic"), "{human}");
        assert!(
            human.contains("\n           masters: title, section, bullets, comparison, figure, quote, code, blank, hero, image-left, image-right, image-full, grid-2, grid-3, statement\n"),
            "{human}"
        );
        let json = json_listing(&found);
        assert!(
            json.starts_with("{\"format\":\"sivi.themes\",\"themes\":["),
            "{json}"
        );
        assert!(json.ends_with("],\"version\":1}\n"), "{json}");
        assert!(json.contains("\"name\":\"editorial\""), "{json}");
        let unknown = super::text_of(&Choice::Builtin(String::from("studioo"))).unwrap_err();
        assert_eq!(unknown[0].code.as_str(), "E0514");
        assert!(
            unknown[0].helps.iter().any(|help| help
                .contains("the built-in themes are `plain`, `blank`, `editorial`, `studio`")),
            "{unknown:?}"
        );
    }

    #[test]
    fn the_choice_prefers_the_option_then_the_deck_then_the_built_in_theme() {
        let deck_dir = Path::new("decks");
        assert_eq!(
            choose(Some("plain"), None, deck_dir),
            Choice::Builtin(String::from("plain"))
        );
        assert_eq!(
            choose(Some("themes/mine"), None, deck_dir),
            Choice::Dir(PathBuf::from("themes/mine"))
        );
        let relative = ThemeRef::new("../themes/mine").unwrap();
        assert_eq!(
            choose(None, Some(&relative), deck_dir),
            Choice::Dir(PathBuf::from("decks/../themes/mine"))
        );
        assert_eq!(
            choose(None, None, deck_dir),
            Choice::Builtin(String::from("plain"))
        );
    }

    #[test]
    fn the_built_in_theme_loads_with_the_bundled_faces_and_an_unknown_name_is_refused() {
        let (loaded, warnings) = load(&Choice::Builtin(String::from("plain")), None).unwrap();
        assert_eq!(loaded.label, "plain");
        assert_eq!(loaded.faces.len(), 12);
        assert_eq!(warnings, Vec::new());
        let refused = load(&Choice::Builtin(String::from("nope")), None).unwrap_err();
        assert_eq!(refused[0].code.as_str(), "E0514");
    }

    #[test]
    fn a_theme_read_failure_distinguishes_missing_data_from_an_operating_system_error() {
        let dir = tempfile::tempdir().unwrap();
        let choice = Choice::Dir(dir.path().to_path_buf());
        let path = dir.path().join(super::THEME_FILE);
        let read = || super::text_of(&choice).unwrap_err().remove(0);
        assert_eq!(read().code.as_str(), "E0515");
        let mut disk = crate::publish::Disk::default();
        crate::publish::publish(&mut disk, &path, &[0xff]).unwrap();
        assert_eq!(read().code.as_str(), "E0515");
        crate::publish::publish(&mut disk, &path, b"[unclosed").unwrap();
        assert_eq!(load(&choice, None).unwrap_err()[0].code, Code::ThemeToml);
        let blocked = tempfile::tempdir().unwrap();
        crate::io::create_dir_all(&blocked.path().join(super::THEME_FILE)).unwrap();
        let error = super::text_of(&Choice::Dir(blocked.path().to_path_buf())).unwrap_err();
        assert_eq!(error[0].code.as_str(), "E0702");
    }

    #[test]
    fn the_code_pitch_can_be_smaller_than_the_fonts_ascent_plus_descent() {
        let dir = tempfile::tempdir().unwrap();
        let load_code = |height: &str| {
            let (head, code) = sivi_theme::PLAIN.split_once("[code]").unwrap();
            let code = code.replacen("line_height = 1.35", height, 1);
            let text = format!("{head}[code]{code}");
            crate::publish::publish(
                &mut crate::publish::Disk::default(),
                &dir.path().join(super::THEME_FILE),
                text.as_bytes(),
            )
            .unwrap();
            load(&Choice::Dir(dir.path().to_path_buf()), None)
        };
        assert_eq!(
            load_code("line_height = 1.197").map(|(_, warnings)| warnings),
            Ok(Vec::new())
        );
        let errors = load_code("line_height = 1.196").unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, Code::LineHeightBelowFace);
    }

    /// A copy of the plain theme whose styles are set in `family`, written under a fresh directory.
    fn theme_in(family: &str) -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("theme");
        crate::io::create_dir_all(&dir).unwrap();
        let text = sivi_theme::PLAIN.replace(
            "font = \"BIZ UDPGothic\"",
            &format!("font = [\"{family}\", \"BIZ UDPGothic\"]"),
        );
        crate::publish::publish(
            &mut crate::publish::Disk::default(),
            &dir.join(super::THEME_FILE),
            text.as_bytes(),
        )
        .unwrap();
        (root, dir)
    }

    #[test]
    fn a_short_pitch_reports_the_line_height_and_font_in_a_standalone_theme() {
        use sivi_core::span::{LineColumn, Source};
        let (_root, dir) = theme_in("Shippori Mincho");
        let errors = load(&Choice::Dir(dir), None).unwrap_err();
        let first = errors
            .iter()
            .find(|d| d.code == Code::LineHeightBelowFace)
            .unwrap();
        assert!(first.message.contains("text.display"));
        assert_eq!(
            first.primary.as_ref().map(|l| l.span.start),
            Some(LineColumn::new(31, 15))
        );
        assert_eq!(first.secondary[0].span.source, Source::Theme);
        assert_eq!(first.secondary[0].span.start, LineColumn::new(27, 8));
    }

    #[test]
    fn the_child_font_points_back_to_the_parent_line_height() {
        use sivi_core::span::{LineColumn, Source};
        let text = "# ⏳\r\nschema = 1\r\nextends = \"plain\"\r\n[typography]\r\nfont = \"Shippori Mincho\"\r\n";
        let root = tempfile::tempdir().unwrap();
        let choice = Choice::Dir(root.path().to_owned());
        crate::publish::publish(
            &mut crate::publish::Disk::default(),
            &root.path().join(super::THEME_FILE),
            text.as_bytes(),
        )
        .unwrap();
        let errors = load(&choice, None).unwrap_err();
        let first = errors
            .iter()
            .find(|d| d.code == Code::LineHeightBelowFace)
            .unwrap();
        assert_eq!(
            first.primary.as_ref().map(|l| l.span.start),
            Some(LineColumn::new(5, 8))
        );
        assert_eq!(first.secondary[0].span.source, Source::ParentTheme("plain"));
        assert_eq!(first.secondary[0].span.start, LineColumn::new(31, 15));
        assert_eq!(first.secondary[0].text, "text.display.line_height");
    }

    #[test]
    fn a_missing_face_cites_the_weight_in_the_bundled_style() {
        use sivi_core::span::{LineColumn, Source};
        let text = "schema = 1\nextends = \"studio\"\n\n[typography]\nfont = \"BIZ UDPGothic\"\n";
        let root = tempfile::tempdir().unwrap();
        let choice = Choice::Dir(root.path().to_owned());
        crate::publish::publish(
            &mut crate::publish::Disk::default(),
            &root.path().join(super::THEME_FILE),
            text.as_bytes(),
        )
        .unwrap();
        let errors = load(&choice, None).unwrap_err();
        let first = errors.iter().find(|d| d.code == Code::MissingFace).unwrap();
        assert_eq!(
            first.primary.as_ref().map(|l| l.span.start),
            Some(LineColumn::new(5, 8))
        );
        assert_eq!(
            first.secondary[0].span.source,
            Source::ParentTheme("studio")
        );
        assert_eq!(first.secondary[0].span.start, LineColumn::new(30, 10));
        assert_eq!(first.secondary[0].text, "text.display.weight");
    }

    #[test]
    fn repeated_fallback_warnings_point_to_separate_family_names() {
        use sivi_core::span::LineColumn;
        let text = "schema = 1\nextends = \"studio\"\n\n[typography]\nfont = [\"Playfair Display\", \"BIZ UDPGothic\", \"BIZ UDPGothic\"]\n";
        let root = tempfile::tempdir().unwrap();
        let choice = Choice::Dir(root.path().to_owned());
        crate::publish::publish(
            &mut crate::publish::Disk::default(),
            &root.path().join(super::THEME_FILE),
            text.as_bytes(),
        )
        .unwrap();
        let (_, warnings) = load(&choice, None).unwrap();
        let sites: Vec<_> = warnings
            .iter()
            .filter(|d| d.code == Code::FallbackWeight)
            .take(2)
            .map(|d| d.primary.as_ref().unwrap().span.start)
            .collect();
        assert_eq!(sites, [LineColumn::new(5, 29), LineColumn::new(5, 46)]);
    }

    #[test]
    fn a_bold_face_cites_the_inline_weight_and_the_child_family() {
        use sivi_core::span::{LineColumn, Source};
        let text = "schema = 1\nextends = \"plain\"\n[typography]\nfont = [\"JetBrains Mono\"]\n";
        let root = tempfile::tempdir().unwrap();
        let choice = Choice::Dir(root.path().to_owned());
        crate::publish::publish(
            &mut crate::publish::Disk::default(),
            &root.path().join(super::THEME_FILE),
            text.as_bytes(),
        )
        .unwrap();
        let errors = load(&choice, None).unwrap_err();
        let first = errors
            .iter()
            .find(|d| {
                d.code == Code::MissingFace && d.message.contains("inline.strong in text.body")
            })
            .unwrap();
        assert_eq!(
            first.primary.as_ref().map(|l| l.span.start),
            Some(LineColumn::new(4, 9))
        );
        assert_eq!(first.secondary[0].span.source, Source::ParentTheme("plain"));
        assert_eq!(first.secondary[0].span.start, LineColumn::new(126, 21));
        assert_eq!(first.secondary[0].text, "inline.strong.weight");
    }

    #[test]
    fn a_fallback_label_includes_the_index_in_the_default_font_list() {
        let text = "schema = 1\nextends = \"studio\"\n\n[typography]\nfont = [\"Playfair Display\", \"BIZ UDPGothic\"]\n";
        let root = tempfile::tempdir().unwrap();
        let choice = Choice::Dir(root.path().to_owned());
        crate::publish::publish(
            &mut crate::publish::Disk::default(),
            &root.path().join(super::THEME_FILE),
            text.as_bytes(),
        )
        .unwrap();
        let (_, warnings) = load(&choice, None).unwrap();
        let first = warnings
            .iter()
            .find(|d| d.code == Code::FallbackWeight)
            .unwrap();
        assert_eq!(first.primary.as_ref().unwrap().text, "typography.font[1]");
    }

    #[test]
    fn the_system_can_refuse_a_declared_or_an_installed_font() {
        let name = "Zen Maru Gothic";
        let (root, theme) = theme_in(name);
        let family = sivi_theme::catalog::catalog()
            .unwrap()
            .family(name)
            .unwrap();
        let installed = crate::library::installed_path(root.path(), family, &family.file[0].name);
        crate::io::create_dir_all(&installed).unwrap();

        let custom = root.path().join("custom");
        let declared = custom.join("fonts/JetBrainsMono-Regular.ttf");
        crate::io::create_dir_all(&declared).unwrap();
        crate::publish::publish(
            &mut crate::publish::Disk::default(),
            &custom.join(super::THEME_FILE),
            include_bytes!("../../../fixtures/themes/custom-font/theme.toml"),
        )
        .unwrap();

        for (dir, file) in [(custom, declared), (theme, installed)] {
            let errors = load(&Choice::Dir(dir), Some(root.path())).unwrap_err();
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].code.as_str(), "E0703");
            assert!(errors[0].message.contains(&crate::io::path_label(&file)));
            assert!(errors[0].helps[0].contains("read"));
        }
    }

    #[test]
    fn a_catalog_family_that_is_not_installed_is_named_once_with_its_command() {
        let (root, dir) = theme_in("Zen Maru Gothic");
        let empty = root.path().join("fonts");
        let refused = load(&Choice::Dir(dir.clone()), Some(&empty)).unwrap_err();
        let codes: Vec<Code> = refused.iter().map(|d| d.code).collect();
        assert_eq!(codes, vec![Code::FontNotInstalled], "{refused:?}");
        assert!(
            refused[0]
                .helps
                .iter()
                .any(|help| help.contains("sivi fonts install \"Zen Maru Gothic\""))
        );
        let nowhere = load(&Choice::Dir(dir), None).unwrap_err();
        assert_eq!(nowhere[0].code, Code::FontNotInstalled);
        assert!(
            nowhere[0]
                .helps
                .iter()
                .any(|help| help.contains("SIVI_HOME"))
        );
    }

    #[test]
    fn a_family_outside_every_source_is_named_once_with_its_closest_name() {
        let (_root, dir) = theme_in("Zen Maru Gothik");
        let refused = load(&Choice::Dir(dir), None).unwrap_err();
        let codes: Vec<Code> = refused.iter().map(|d| d.code).collect();
        assert_eq!(codes, vec![Code::FamilyUnknown], "{refused:?}");
        assert!(
            refused[0]
                .helps
                .iter()
                .any(|help| help.contains("`Zen Maru Gothic`"))
        );
        assert!(
            refused[0]
                .notes
                .iter()
                .any(|note| note.contains("sets text in it"))
        );
    }
}
