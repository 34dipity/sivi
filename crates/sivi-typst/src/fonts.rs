//! The fonts the binary bundles, which every build uses instead of any font of the host.

use sivi_core::length::Length;
use typst::foundations::Bytes;
use typst::layout::Abs;
use typst::text::{Font, FontBook, FontStyle, FontVariant, FontVariations, FontWeight};

/// One bundled font file.
#[derive(Clone, Copy, Debug)]
pub struct BundledFont {
    /// The family name the theme refers to.
    pub family: &'static str,
    /// The file under `fonts/`, pinned by `fonts/manifest.toml`.
    pub file: &'static str,
    pub bytes: &'static [u8],
}

/// Every bundled font, in the order the font book lists them.
pub const BUNDLED: [BundledFont; 12] = [
    BundledFont {
        family: "BIZ UDPGothic",
        file: "BIZUDPGothic-Regular.ttf",
        bytes: include_bytes!("../../../fonts/BIZUDPGothic-Regular.ttf"),
    },
    BundledFont {
        family: "BIZ UDPGothic",
        file: "BIZUDPGothic-Bold.ttf",
        bytes: include_bytes!("../../../fonts/BIZUDPGothic-Bold.ttf"),
    },
    BundledFont {
        family: "JetBrains Mono",
        file: "JetBrainsMono-Regular.ttf",
        bytes: include_bytes!("../../../fonts/JetBrainsMono-Regular.ttf"),
    },
    BundledFont {
        family: "Shippori Mincho",
        file: "ShipporiMincho-Regular.ttf",
        bytes: include_bytes!("../../../fonts/ShipporiMincho-Regular.ttf"),
    },
    BundledFont {
        family: "Shippori Mincho",
        file: "ShipporiMincho-Bold.ttf",
        bytes: include_bytes!("../../../fonts/ShipporiMincho-Bold.ttf"),
    },
    BundledFont {
        family: "Zen Kaku Gothic New",
        file: "ZenKakuGothicNew-Regular.ttf",
        bytes: include_bytes!("../../../fonts/ZenKakuGothicNew-Regular.ttf"),
    },
    BundledFont {
        family: "Zen Kaku Gothic New",
        file: "ZenKakuGothicNew-Bold.ttf",
        bytes: include_bytes!("../../../fonts/ZenKakuGothicNew-Bold.ttf"),
    },
    BundledFont {
        family: "Zen Kaku Gothic New",
        file: "ZenKakuGothicNew-Black.ttf",
        bytes: include_bytes!("../../../fonts/ZenKakuGothicNew-Black.ttf"),
    },
    BundledFont {
        family: "Playfair Display",
        file: "PlayfairDisplay[wght].ttf",
        bytes: include_bytes!("../../../fonts/PlayfairDisplay[wght].ttf"),
    },
    BundledFont {
        family: "Playfair Display",
        file: "PlayfairDisplay-Italic[wght].ttf",
        bytes: include_bytes!("../../../fonts/PlayfairDisplay-Italic[wght].ttf"),
    },
    BundledFont {
        family: "Montserrat",
        file: "Montserrat[wght].ttf",
        bytes: include_bytes!("../../../fonts/Montserrat[wght].ttf"),
    },
    BundledFont {
        family: "Montserrat",
        file: "Montserrat-Italic[wght].ttf",
        bytes: include_bytes!("../../../fonts/Montserrat-Italic[wght].ttf"),
    },
];

/// The parsed bundled fonts, one per face.
#[must_use]
pub fn bundled() -> Vec<Font> {
    BUNDLED
        .iter()
        .flat_map(|font| Font::iter(Bytes::new(font.bytes)))
        .collect()
}

/// The faces of a font file a theme loads, in the order the file lists them.
#[must_use]
pub fn faces(bytes: Vec<u8>) -> Vec<Font> {
    Font::iter(Bytes::new(bytes)).collect()
}

/// The font book over `fonts`, which Typst consults for family and variant lookups.
#[must_use]
pub fn book(fonts: &[Font]) -> FontBook {
    FontBook::from_fonts(fonts)
}

fn selected(
    faces: &[Font],
    book: &FontBook,
    family: &str,
    (weight, italic, size): (u16, bool, Length),
) -> Option<(i16, i16, u16)> {
    let variant = FontVariant {
        weight: FontWeight::from_number(weight),
        style: if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
        ..FontVariant::default()
    };
    let index = book.select(&family.to_lowercase(), variant)?;
    let Ok(points) = size.to_string().strip_suffix("pt")?.parse() else {
        return None;
    };
    let instance =
        faces
            .get(index)?
            .clone()
            .instantiate(variant, Abs::pt(points), &FontVariations::default());
    let (low, high) = crate::frames::sample_bounds(&instance);
    Some((low, high, instance.ttf().units_per_em()))
}

/// The bundled and theme faces in the same order for layout and for theme checks.
#[derive(Clone, Debug)]
pub struct LoadedFonts {
    faces: Vec<Font>,
    book: FontBook,
    files: Vec<Bytes>,
}

impl LoadedFonts {
    #[must_use]
    pub fn bundled() -> Self {
        let faces = bundled();
        Self {
            book: book(&faces),
            faces,
            files: Vec::new(),
        }
    }

    pub fn push(&mut self, file: Vec<u8>) {
        let bytes = Bytes::new(file);
        for face in Font::iter(bytes.clone()) {
            self.book.push(face.info().clone());
            self.faces.push(face);
        }
        self.files.push(bytes);
    }

    pub(crate) fn into_parts(self) -> (Vec<Font>, FontBook) {
        (self.faces, self.book)
    }

    pub fn files(&self) -> impl Iterator<Item = &[u8]> {
        self.files.iter().map(Bytes::as_slice)
    }

    /// The low and high sample coordinates and the number of font units per em.
    #[must_use]
    pub fn sample(&self, family: &str, variant: (u16, bool, Length)) -> Option<(i16, i16, u16)> {
        selected(&self.faces, &self.book, family, variant)
    }
}

#[cfg(test)]
mod tests {
    use super::{BUNDLED, book, bundled};

    #[test]
    fn the_world_reads_the_same_font_files_in_the_order_of_the_digest() {
        use typst::World;

        let mut fonts = super::LoadedFonts::bundled();
        for file in BUNDLED.iter().rev().take(2) {
            fonts.push(file.bytes.to_vec());
        }
        let files: Vec<_> = fonts.files().collect();
        assert_eq!(
            files,
            BUNDLED
                .iter()
                .rev()
                .take(2)
                .map(|f| f.bytes)
                .collect::<Vec<_>>()
        );
        let world = crate::SiviWorld::with_fonts("", Vec::new(), fonts.clone()).unwrap();
        for (i, bytes) in files.iter().enumerate() {
            let index = BUNDLED.len() + i;
            let face = world.font(index).unwrap();
            assert_eq!(world.book().info(index), Some(face.info()));
            assert_eq!(face.data().as_slice(), *bytes);
        }
        assert!(world.font(BUNDLED.len() + files.len()).is_none());
    }

    #[test]
    fn every_bundled_file_parses_as_one_face_with_its_declared_family() {
        let fonts = bundled();
        assert_eq!(fonts.len(), BUNDLED.len());
        for (font, bundled) in fonts.iter().zip(BUNDLED.iter()) {
            assert_eq!(font.info().family, bundled.family, "{}", bundled.file);
        }
        let book = book(&fonts);
        assert!(book.contains_family("biz udpgothic"));
        assert!(book.contains_family("jetbrains mono"));
        assert!(book.contains_family("shippori mincho"));
        assert!(book.contains_family("zen kaku gothic new"));
        assert!(book.contains_family("playfair display"));
        assert!(book.contains_family("montserrat"));
        assert!(!book.contains_family("libertinus serif"));
    }
    #[test]
    fn the_sample_follows_typst_weight_and_style_selection() {
        let faces = bundled();
        let book = book(&faces);
        let sample = |family: &str, weight, italic| {
            let size = sivi_core::length::Length(24_000);
            super::selected(&faces, &book, family, (weight, italic, size))
        };
        assert_eq!(sample("Montserrat", 400, false), Some((-220, 951, 1000)));
        assert_eq!(sample("Montserrat", 700, false), Some((-231, 980, 1000)));
        assert_eq!(
            sample("Playfair Display", 400, true),
            Some((-195, 938, 1000))
        );
        assert_eq!(
            sample("Playfair Display", 400, false),
            Some((-188, 939, 1000))
        );
        assert_eq!(
            sample("BIZ UDPGothic", 700, false),
            Some((-244, 1800, 2048))
        );
        assert_eq!(sample("Missing", 400, false), None);
    }
}
