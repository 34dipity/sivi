//! Faces and line heights for the theme check.

use sivi_core::diagnostic::{Code, Diagnostic};
use sivi_core::length::Length;
use sivi_core::theme::{FontStack, Mark, StyleName, TextStyle, Theme, Thousandths};
use sivi_core::theme_rules::samples_fit;
use sivi_theme::faces::{self, Face, FaceError};
use sivi_typst::fonts::{BUNDLED, LoadedFonts};
use std::collections::HashSet;

/// Why a font file could not be read as a face, for a person.
#[must_use]
pub const fn face_error(error: FaceError) -> &'static str {
    match error {
        FaceError::Unreadable => "not a font file",
        FaceError::NoFamily => "a font file that names no family",
        FaceError::Weight => "a font file whose weight lies outside 100 to 900",
    }
}

/// The faces of the bundled fonts.
///
/// # Errors
///
/// Returns which bundled file does not parse, which is a defect of the build.
pub fn bundled_faces() -> Result<Vec<Face>, String> {
    BUNDLED
        .iter()
        .map(|font| {
            faces::face(font.bytes)
                .map_err(|error| format!("the bundled font {} is {}", font.file, face_error(error)))
        })
        .collect()
}

type Run<'a> = (&'a FontStack, u16, bool);

fn marked<'a>((stack, weight, italic): Run<'a>, mark: &'a Mark) -> Run<'a> {
    (
        mark.font.as_ref().unwrap_or(stack),
        mark.weight.map_or(weight, sivi_core::theme::Weight::value),
        italic || mark.italic,
    )
}

/// Nested marks inherit every property they leave unset.
/// Inline code can occur inside a mark, but cannot contain another mark.
fn variants<'a>(theme: &'a Theme, name: &StyleName, style: &'a TextStyle) -> HashSet<Run<'a>> {
    let mut pending = vec![(&style.font, style.weight.value(), false)];
    if name == &theme.tables.text {
        pending.push((&style.font, theme.tables.header_weight.value(), false));
    }
    let inline = &theme.inline;
    let mut runs = HashSet::new();
    while let Some(run) = pending.pop() {
        if runs.insert(run) {
            for mark in [&inline.emphasis, &inline.strong, &inline.link, &inline.mark] {
                pending.push(marked(run, mark));
            }
        }
    }
    runs.extend(
        runs.clone()
            .into_iter()
            .map(|run| marked(run, &inline.code)),
    );
    runs
}

/// Solid fills reach the edges of the line box even where a face has shorter letters.
fn solid_box(inline: &sivi_core::theme::InlineStyles) -> Option<(i16, i16, u16)> {
    let sivi_core::theme::InlineStyles {
        emphasis,
        strong,
        code,
        link,
        mark,
    } = inline;
    [emphasis, strong, code, link, mark]
        .iter()
        .any(|run| run.background.is_some())
        .then_some((-120, 880, 1000))
}

/// One diagnostic per style whose baseline distance cannot hold the sample.
#[must_use]
pub fn tight_lines(theme: &Theme, fonts: &LoadedFonts) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let mut check = |name: String,
                     size: Length,
                     pitch,
                     runs: HashSet<Run<'_>>,
                     background: Option<(i16, i16, u16)>| {
        let mut samples = Vec::from_iter(background);
        let mut families = std::collections::BTreeSet::new();
        for (stack, weight, italic) in runs {
            for family in stack.families().chain(&theme.typography.fallback) {
                if let Some(bounds) = fonts.sample(family.as_str(), (weight, italic, size)) {
                    families.insert(family.as_str());
                    samples.push(bounds);
                }
            }
        }
        if !samples_fit(pitch, &samples) {
            let description = if families.is_empty() {
                String::from("no family provides a sample")
            } else {
                let names = families.into_iter().collect::<Vec<_>>().join(", ");
                format!("the sample uses {names}")
            };
            errors.push(
                Diagnostic::new(
                    Code::LineHeightBelowFace,
                    format!("the line pitch of `{name}` is too small"),
                )
                .note(String::from(
                    "the pitch must fit one em, the ÉÅÇgj国 sample across the font families, and any solid inline background",
                ))
                .note(description)
                .help(String::from(if samples_fit(Thousandths::ONE, &samples) {
                    "set `line_height` to at least 1 in the theme"
                } else {
                    "raise `line_height` in the theme"
                })),
            );
        }
    };
    let background = solid_box(&theme.inline);
    for (name, style) in &theme.text {
        let runs = variants(theme, name, style);
        check(
            format!("text.{name}"),
            style.size,
            style.line_height,
            runs,
            background,
        );
    }
    let code = &theme.code;
    let mut runs = HashSet::from([(&code.font, 400, false)]);
    if code.highlight && code.theme.is_none() {
        runs.extend([
            (&code.font, 700, false),
            (&code.font, 400, true),
            (&code.font, 700, true),
        ]);
    }
    check(
        String::from("code"),
        code.size,
        code.line_height,
        runs,
        None,
    );
    errors
}

#[cfg(test)]
mod tests {
    use super::bundled_faces;
    use sivi_core::theme::Thousandths;

    #[test]
    fn solid_inline_fills_clear_low_descenders_and_high_accents() {
        use sivi_core::theme::{InlineStyles, Mark};
        let mut styles = sivi_theme::parse(sivi_theme::PLAIN).unwrap().inline;
        let color = styles.code.background.take().unwrap();
        let check = |style: &InlineStyles, bounds, height| {
            let mut sample = vec![bounds];
            sample.extend(super::solid_box(style));
            super::samples_fit(Thousandths(height), &sample)
        };
        assert!(check(&styles, (-200, 800, 1000), 1000));
        let marks: [fn(&mut InlineStyles) -> &mut Mark; 5] = [
            |s| &mut s.code,
            |s| &mut s.strong,
            |s| &mut s.emphasis,
            |s| &mut s.link,
            |s| &mut s.mark,
        ];
        for mark in marks {
            let mut fills = styles.clone();
            mark(&mut fills).background = Some(color.clone());
            assert!(!check(&fills, (-200, 800, 1000), 1079));
            assert!(check(&fills, (-200, 800, 1000), 1080));
            assert!(!check(&fills, (-80, 920, 1000), 1039));
            assert!(check(&fills, (-80, 920, 1000), 1040));
        }
    }

    #[test]
    fn an_inline_face_and_a_fallback_can_raise_the_pitch_a_line_needs() {
        let fonts = sivi_typst::fonts::LoadedFonts::bundled();
        let mut theme = sivi_theme::parse(sivi_theme::EDITORIAL).unwrap();
        let mut check = |height| {
            theme.code.line_height = Thousandths(height);
            super::tight_lines(&theme, &fonts)
        };
        assert_eq!(check(1251), Vec::new());
        let errors = check(1250);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("`code`"));
        assert_eq!(
            errors[0].notes.get(1).map(String::as_str),
            Some("the sample uses BIZ UDPGothic, JetBrains Mono, Shippori Mincho")
        );
        let mut plain = sivi_theme::parse(sivi_theme::PLAIN).unwrap();
        plain.text[0].1.line_height = Thousandths(1196);
        assert_eq!(super::tight_lines(&plain, &fonts).len(), 1);
        plain.inline.code.font = None;
        assert_eq!(super::tight_lines(&plain, &fonts), Vec::new());
    }

    #[test]
    fn the_one_em_help_applies_only_if_one_em_holds_the_sample() {
        let fonts = sivi_typst::fonts::LoadedFonts::bundled();
        let mut plain = sivi_theme::parse(sivi_theme::PLAIN).unwrap();
        plain.text[0].1.line_height = Thousandths(999);
        let raised = super::tight_lines(&plain, &fonts);
        plain.inline.code.font = None;
        let floor = super::tight_lines(&plain, &fonts);
        assert_eq!(
            floor[0].helps,
            ["set `line_height` to at least 1 in the theme"]
        );
        assert_ne!(raised[0].helps, floor[0].helps);
    }

    #[test]
    fn the_bundled_fonts_describe_six_families() {
        let faces = bundled_faces().unwrap();
        assert_eq!(faces.len(), 12);
        let families: std::collections::HashSet<_> = faces.iter().map(|f| &f.family).collect();
        assert_eq!(families.len(), 6);
    }
}
