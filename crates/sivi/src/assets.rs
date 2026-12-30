//! Read the files that the deck and theme name and check each deck image against its extension.

use crate::io;
use sivi_core::bind::BoundSlide;
use sivi_core::diagnostic::{Code, Diagnostic, SlideRef, has_error};
use sivi_core::emit::{AssetOrigin, AssetUse};
use sivi_core::ir::{AssetRef, BlockBody, Deck, Slide};
use sivi_core::protocol::SlideIndex;
use sivi_core::span::{Source, Span};
use sivi_core::theme::Decor;
use sivi_typst::{Asset, SiviWorld};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
const JPEG_SIGNATURE: [u8; 3] = [0xff, 0xd8, 0xff];
const UTF8_BOM: [u8; 3] = [0xef, 0xbb, 0xbf];

/// Where the deck and the theme live, which their relative paths start from.
#[derive(Clone, Copy, Debug)]
pub struct Dirs<'a> {
    pub deck: &'a Path,
    pub theme: Option<&'a Path>,
}

/// The files the source names, with the diagnostics their reading earned; no file when any diagnostic is an error.
#[derive(Debug, Default)]
pub struct Loaded {
    pub assets: Vec<Asset>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Whether `bytes` start as a file of `extension` does.
#[must_use]
pub fn kind_matches(extension: &str, bytes: &[u8]) -> bool {
    match extension {
        "png" => bytes.starts_with(&PNG_SIGNATURE),
        "jpg" | "jpeg" => bytes.starts_with(&JPEG_SIGNATURE),
        "svg" => bytes
            .strip_prefix(&UTF8_BOM)
            .unwrap_or(bytes)
            .trim_ascii_start()
            .starts_with(b"<"),
        _ => false,
    }
}

fn reference(slide: &Slide) -> SlideRef {
    SlideRef {
        number: slide.number,
        id: slide.id.clone(),
        master: slide.master.clone(),
    }
}

/// The first image block that names `path`, for the span and slide of its diagnostics.
fn site<'a>(
    mut slides: impl Iterator<Item = &'a Slide>,
    path: &AssetRef,
) -> Option<(Span, SlideRef)> {
    slides.find_map(|slide| {
        slide.blocks.iter().find_map(|block| match &block.body {
            BlockBody::Image(image) if image.path == *path => Some((block.span, reference(slide))),
            BlockBody::Image(_)
            | BlockBody::Heading(_)
            | BlockBody::Paragraph(_)
            | BlockBody::List(_)
            | BlockBody::Code(_)
            | BlockBody::Quote(_)
            | BlockBody::Table(_) => None,
        })
    })
}

fn located(diagnostic: Diagnostic, site: Option<(Span, SlideRef)>) -> Box<Diagnostic> {
    Box::new(match site {
        Some((span, slide)) => diagnostic
            .at(span, String::from("this image names the file"))
            .on_slide(slide),
        None => diagnostic,
    })
}

fn read_error(error: &io::ReadError, name: &str, source: Source) -> Diagnostic {
    let path = io::path_label(&error.path);
    Diagnostic::image_file(error.failure(), source, name, &path, error.to_string())
}

fn deck_image(
    dir: &Path,
    reference: &AssetRef,
    site: Option<(Span, SlideRef)>,
) -> Result<Vec<u8>, Box<Diagnostic>> {
    let name = reference.as_str();
    let path = dir.join(name);
    let bytes = io::read(&path)
        .map_err(|error| located(read_error(&error, name, Source::Deck), site.clone()))?;
    if !kind_matches(reference.extension(), &bytes) {
        return Err(located(
            Diagnostic::new(
                Code::ImageKind,
                format!(
                    "the image `{}` is not a {} file",
                    reference.as_str(),
                    reference.extension()
                ),
            )
            .help(String::from(
                "name the file by the kind it holds: png, jpg, jpeg, or svg",
            )),
            site,
        ));
    }
    Ok(bytes)
}

fn theme_image(theme_dir: Option<&Path>, path: &str) -> Result<Vec<u8>, Box<Diagnostic>> {
    let Some(dir) = theme_dir else {
        return Err(Box::new(Diagnostic::new(
            Code::ImageMissing,
            format!("the built-in theme names the image `{path}`, which it cannot carry"),
        )));
    };
    let full = dir.join(path);
    io::read(&full).map_err(|error| {
        Box::new(
            read_error(&error, path, Source::Theme).note(String::from("the theme names the image")),
        )
    })
}

fn load_one<'a>(
    slides: impl Iterator<Item = &'a Slide>,
    dirs: Dirs<'_>,
    used: &AssetUse,
) -> Result<Asset, Box<Diagnostic>> {
    let bytes = match &used.origin {
        AssetOrigin::Deck(reference) => deck_image(dirs.deck, reference, site(slides, reference))?,
        AssetOrigin::Theme(path) => theme_image(dirs.theme, path)?,
    };
    Ok(Asset {
        path: used.path.clone(),
        bytes,
    })
}

/// Report missing or unreadable files, size limits, and mismatched image types.
#[must_use]
pub fn load(uses: &[AssetUse], deck: &Deck, dirs: Dirs<'_>) -> Loaded {
    let mut loaded = load_from(uses, || deck.slides.iter(), dirs);
    if has_error(&loaded.diagnostics) {
        loaded.assets.clear();
    }
    Loaded {
        assets: loaded.assets,
        diagnostics: loaded.diagnostics,
    }
}

#[derive(Debug, Default)]
pub(crate) struct Placed {
    pub(crate) assets: Vec<Asset>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    failed: HashSet<AssetOrigin>,
}

impl Placed {
    pub(crate) fn reject(
        &mut self,
        slides: &[BoundSlide<'_, '_>],
        emitted: &sivi_core::emit::Emitted,
        failure: &sivi_typst::compile::Failure,
    ) -> bool {
        let error = &failure.diagnostic;
        let call = error
            .range
            .as_ref()
            .and_then(|range| emitted.source.as_str().get(range.start..))
            .and_then(|text| text.strip_prefix("image("));
        let Some(used) = emitted.assets.iter().find(|used| {
            if let Some(path) = &failure.external_path {
                return SiviWorld::same_file(path, &used.path);
            }
            call.is_some_and(|args| {
                let path = sivi_core::escape_rules::string_literal(&used.path);
                args.strip_prefix(path.as_str())
                    .is_some_and(|rest| rest.starts_with(','))
            })
        }) else {
            return false;
        };
        if !self.failed.insert(used.origin.clone()) {
            return true;
        }
        self.failed.extend(
            emitted
                .assets
                .iter()
                .filter(|other| SiviWorld::same_file(&used.path, &other.path))
                .map(|other| other.origin.clone()),
        );
        let (name, location) = match &used.origin {
            AssetOrigin::Deck(path) => (
                path.as_str(),
                site(slides.iter().map(BoundSlide::source), path),
            ),
            AssetOrigin::Theme(path) => (path.as_str(), None),
        };
        let mut diagnostic = Diagnostic::new(
            Code::ImageUnreadable,
            format!("cannot decode the image `{name}`"),
        )
        .note(error.message.trim().to_owned())
        .help(String::from("repair the image or replace the file"));
        if let AssetOrigin::Theme(file) = &used.origin {
            diagnostic = diagnostic.note(String::from("the theme names the image"));
            if let Some(slide) = slides.iter().find(|slide| {
                slide
                    .master()
                    .decor
                    .iter()
                    .any(|item| matches!(item, Decor::Image { path, .. } if path == file))
            }) {
                diagnostic = diagnostic.on_slide(reference(slide.source()));
            }
        }
        self.diagnostics.push(*located(diagnostic, location));
        true
    }

    pub(crate) fn affected(&self, slides: &[BoundSlide<'_, '_>]) -> BTreeSet<SlideIndex> {
        let mut deck = HashSet::new();
        let mut theme = HashSet::new();
        for origin in &self.failed {
            match origin {
                AssetOrigin::Deck(reference) => deck.insert(reference),
                AssetOrigin::Theme(path) => theme.insert(path),
            };
        }
        slides
            .iter()
            .filter(|slide| {
                slide.source().blocks.iter().any(|block| {
                    matches!(&block.body, BlockBody::Image(image) if deck.contains(&image.path))
                }) || slide.master().decor.iter().any(|item| {
                    matches!(item, Decor::Image { path, .. } if theme.contains(path))
                })
            })
            .map(|slide| slide.index)
            .collect()
    }
}

pub(crate) fn load_placed(
    uses: &[AssetUse],
    slides: &[BoundSlide<'_, '_>],
    dirs: Dirs<'_>,
) -> Placed {
    load_from(uses, || slides.iter().map(BoundSlide::source), dirs)
}

fn load_from<'a, Slides: Iterator<Item = &'a Slide>>(
    uses: &[AssetUse],
    slides: impl Fn() -> Slides,
    dirs: Dirs<'_>,
) -> Placed {
    let mut loaded = Placed::default();
    for used in uses {
        if loaded.failed.contains(&used.origin) {
            continue;
        }
        match load_one(slides(), dirs, used) {
            Ok(asset) => loaded.assets.push(asset),
            Err(diagnostic) => {
                loaded.failed.insert(used.origin.clone());
                loaded.diagnostics.push(*diagnostic);
            }
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::{Dirs, kind_matches, load};
    use sivi_core::diagnostic::Code;
    use sivi_core::emit::{AssetOrigin, AssetUse};
    use sivi_core::ir::{AssetRef, Deck, Head};
    use std::path::Path;

    #[test]
    fn a_failed_theme_image_keeps_the_deck_file_with_the_same_name() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"<svg/>";
        crate::publish::publish(
            &mut crate::publish::Disk::default(),
            &dir.path().join("boat.svg"),
            bytes,
        )
        .unwrap();
        let dirs = Dirs {
            deck: dir.path(),
            theme: Some(&dir.path().join("absent")),
        };
        let photo = AssetUse {
            path: String::from("deck/boat.svg"),
            origin: AssetOrigin::Deck(AssetRef::new("boat.svg").unwrap()),
        };
        let logo = AssetUse {
            path: String::from("theme/boat.svg"),
            origin: AssetOrigin::Theme(String::from("boat.svg")),
        };
        let files = [logo.clone(), photo, logo];
        let partial = super::load_placed(&files, &[], dirs);
        assert_eq!(partial.assets.len(), 1);
        assert_eq!(partial.assets[0].path, "deck/boat.svg");
        assert_eq!(partial.assets[0].bytes, bytes);
        assert_eq!(partial.diagnostics.len(), 1);
        assert_eq!(partial.diagnostics[0].code, Code::ImageMissing);
        let deck = Deck {
            head: Head::default(),
            slides: Vec::new(),
        };
        let strict = load(&files, &deck, dirs);
        assert_eq!(strict.assets, Vec::new());
        assert_eq!(strict.diagnostics, partial.diagnostics);
        let present = Dirs {
            theme: Some(dir.path()),
            ..dirs
        };
        let complete = super::load_placed(&files, &[], present);
        assert_eq!(complete.diagnostics, Vec::new());
        assert_eq!(complete.assets.len(), 3);
        assert_eq!(complete.assets[0], complete.assets[2]);
        assert_eq!(complete.assets[1], partial.assets[0]);
    }

    #[test]
    fn a_missing_image_points_to_the_first_slide_that_uses_it() {
        let source = b"---\ndefault_master: blank\n---\nmaster: missing\n---\n![Out](sea.png)\n\n---\n\n![In](sea.png)\n";
        let draft = sivi_markdown::inspect(source).draft.unwrap();
        let theme = sivi_theme::parse(sivi_theme::PLAIN).unwrap();
        let (layouts, errors) =
            sivi_core::bind::bind_for_preview(draft.deck(), &theme, draft.excluded());
        assert_eq!(errors.len(), 1);
        assert_eq!(layouts.bindings().len(), 1);
        let emitted = layouts.typst_source().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs {
            deck: dir.path(),
            theme: None,
        };
        let loaded = super::load_placed(&emitted.assets, layouts.bindings(), dirs);
        assert_eq!(loaded.assets, Vec::new());
        assert_eq!(loaded.diagnostics.len(), 1);
        let missing = &loaded.diagnostics[0];
        assert_eq!(missing.code, Code::ImageMissing);
        assert_eq!(missing.slide.as_ref().unwrap().number, 2);
        assert_eq!(
            missing.primary.as_ref().unwrap().span,
            draft.deck().slides[1].blocks[0].span
        );
    }

    #[test]
    fn each_kind_is_told_by_its_first_bytes() {
        assert!(kind_matches("png", b"\x89PNG\r\n\x1a\nrest"));
        assert!(kind_matches("jpg", b"\xff\xd8\xff\xe0"));
        assert!(kind_matches("jpeg", b"\xff\xd8\xff\xe1"));
        assert!(kind_matches("svg", b"\xef\xbb\xbf  <svg/>"));
        assert!(!kind_matches("svg", b"\x89PNG"));
        assert!(!kind_matches("png", b"<svg/>"));
        assert!(!kind_matches("gif", b"GIF89a"));
    }

    #[test]
    fn a_directory_in_place_of_an_image_is_a_read_error() {
        let dir = tempfile::tempdir().unwrap();
        let name = "drawing.png";
        let path = dir.path().join(name);
        let theme = || super::theme_image(Some(dir.path()), name).unwrap_err();
        let missing = theme();
        crate::io::create_dir_all(&path).unwrap();
        let image = AssetRef::new(name).unwrap();
        let deck = super::deck_image(dir.path(), &image, None).unwrap_err();
        for error in [deck, theme()] {
            assert_eq!(error.code.as_str(), "E0703");
            assert!(error.message.contains(&crate::io::path_label(&path)));
            assert!(error.helps[0].contains("read"));
        }
        assert_eq!(missing.code, Code::ImageMissing);
        assert!(missing.helps[0].contains("theme"));
    }

    #[test]
    fn a_missing_image_is_named_with_its_path() {
        let deck = Deck {
            head: Head::default(),
            slides: Vec::new(),
        };
        let used = AssetUse {
            path: String::from("deck/missing.png"),
            origin: AssetOrigin::Deck(AssetRef::new("missing.png").unwrap()),
        };
        let dirs = Dirs {
            deck: Path::new("/nonexistent/sivi"),
            theme: None,
        };
        let loaded = load(&[used], &deck, dirs);
        assert_eq!(loaded.assets, Vec::new());
        assert_eq!(loaded.diagnostics[0].code, Code::ImageMissing);
        assert!(loaded.diagnostics[0].message.contains("missing.png"));
        let themed = AssetUse {
            path: String::from("theme/logo.png"),
            origin: AssetOrigin::Theme(String::from("logo.png")),
        };
        assert_eq!(
            load(&[themed], &deck, dirs).diagnostics[0].code,
            Code::ImageMissing
        );
    }
}
