//! Diagnostics for the image files a deck or theme names.
use super::{Code, Diagnostic, SlideRef};
use crate::ir::AssetRef;
use crate::span::Span;
use alloc::format;
use alloc::string::String;

impl Diagnostic {
    #[must_use]
    pub fn image_decode(name: &str, message: &str) -> Self {
        Self::new(
            Code::ImageUnreadable,
            format!("cannot decode the image `{name}`"),
        )
        .note(String::from(message.trim()))
        .help(String::from("repair the image or replace the file"))
    }

    #[must_use]
    pub fn at_theme_image(self, slide: Option<SlideRef>) -> Self {
        let diagnostic = self.note(String::from("the theme names the image"));
        match slide {
            Some(at) => diagnostic.on_slide(at),
            None => diagnostic,
        }
    }

    #[must_use]
    pub fn image_kind(reference: &AssetRef) -> Self {
        Self::new(
            Code::ImageKind,
            format!(
                "the image `{}` is not a {} file",
                reference.as_str(),
                reference.extension()
            ),
        )
        .help(String::from(
            "name the file by the kind it holds: png, jpg, jpeg, or svg",
        ))
    }

    #[must_use]
    pub fn at_deck_image(self, site: Option<(Span, SlideRef)>) -> Self {
        match site {
            Some((span, slide)) => self
                .at(span, String::from("this image names the file"))
                .on_slide(slide),
            None => self,
        }
    }

    #[must_use]
    pub fn builtin_image(path: &str) -> Self {
        Self::new(
            Code::ImageMissing,
            format!("the built-in theme names the image `{path}`, which it cannot carry"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Code, Diagnostic, SlideRef};
    #[test]
    fn the_theme_image_keeps_the_decoder_reason_before_the_location_note() {
        let failure = Diagnostic::image_decode("sky.png", " bad header\n");
        assert_eq!(failure.code, Code::ImageUnreadable);
        assert_eq!(failure.message, "cannot decode the image `sky.png`");
        assert_eq!(failure.notes, ["bad header"]);
        assert_eq!(failure.helps, ["repair the image or replace the file"]);
        let unused = failure.clone().at_theme_image(None);
        assert!(unused.slide.is_none());
        assert_eq!(unused.notes, ["bad header", "the theme names the image"]);
        let slide = SlideRef {
            number: 4,
            id: None,
            master: None,
        };
        let used = failure.at_theme_image(Some(slide.clone()));
        assert_eq!(used.slide, Some(slide));
        assert_eq!(used.notes, unused.notes);
    }
}
