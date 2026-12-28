//! The faces and line boxes of the bundled fonts and of a theme's files, as the theme check and the emitter read them.

use sivi_core::diagnostic::{Code, Diagnostic};
use sivi_core::emit::LineBoxes;
use sivi_core::length::Length;
use sivi_core::theme::{FontStack, Mark, StyleName, TextStyle, Theme, Thousandths};
use sivi_core::theme_rules::samples_fit;
use sivi_theme::faces::{self, Face, FaceError};
use sivi_typst::fonts::{BUNDLED, LoadedFonts};
use std::collections::HashSet;

const THOUSAND: i64 = 1000;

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

/// The natural line box of a face as a multiple of its size, in thousandths.
fn line_box(face: &Face) -> Thousandths {
    let units = i64::from(face.ascender).saturating_sub(i64::from(face.descender));
    Thousandths(
        units
            .saturating_mul(THOUSAND)
            .checked_div(i64::from(face.units_per_em))
            .unwrap_or(THOUSAND),
    )
}

/// The line box of each family, from the first face listed for it.
#[must_use]
pub fn line_boxes(faces: &[Face]) -> LineBoxes {
    let mut boxes = Vec::new();
    for face in faces {
        if boxes.iter().any(|(family, _)| family == &face.family) {
            continue;
        }
        boxes.push((face.family.clone(), line_box(face)));
    }
    LineBoxes::new(boxes)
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

/// One diagnostic per style whose baseline distance cannot hold the sample.
#[must_use]
pub fn tight_lines(theme: &Theme, fonts: &LoadedFonts) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let mut check = |name: String, size: Length, pitch, runs: HashSet<Run<'_>>| {
        let mut samples = Vec::new();
        for (stack, weight, italic) in runs {
            for family in stack.families().chain(&theme.typography.fallback) {
                samples.extend(fonts.sample(family.as_str(), (weight, italic, size)));
            }
        }
        if !samples_fit(pitch, &samples) {
            errors.push(
                Diagnostic::new(
                    Code::LineHeightBelowFace,
                    format!("the line pitch of `{name}` is too small"),
                )
                .note(String::from(
                    "the pitch must fit one em and the full height of ÉÅÇgj国 across the font families",
                ))
                .help(String::from(if samples_fit(Thousandths::ONE, &samples) {
                    "set `line_height` to at least 1 in the theme"
                } else {
                    "raise `line_height` in the theme"
                })),
            );
        }
    };
    for (name, style) in &theme.text {
        let runs = variants(theme, name, style);
        check(format!("text.{name}"), style.size, style.line_height, runs);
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
    check(String::from("code"), code.size, code.line_height, runs);
    errors
}

#[cfg(test)]
mod tests {
    use super::{bundled_faces, line_boxes};
    use sivi_core::theme::{FamilyName, Thousandths};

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
    fn the_bundled_fonts_describe_six_families_with_line_boxes_of_at_least_one_em() {
        let faces = bundled_faces().unwrap();
        assert_eq!(faces.len(), 12);
        let boxes = line_boxes(&faces);
        let gothic = boxes.of(&FamilyName::new("BIZ UDPGothic").unwrap());
        let mono = boxes.of(&FamilyName::new("JetBrains Mono").unwrap());
        assert!(gothic >= Thousandths::ONE, "{gothic:?}");
        assert!(mono > Thousandths::ONE, "{mono:?}");
        assert_eq!(
            boxes.of(&FamilyName::new("Nowhere").unwrap()),
            Thousandths::ONE
        );
    }
}
