//! Diagnostics for the image files a deck or theme names.
use super::{Code, Diagnostic, SlideRef};
use crate::ir::AssetRef;
use crate::span::Span;
use alloc::format;
use alloc::string::String;

impl Diagnostic {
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
