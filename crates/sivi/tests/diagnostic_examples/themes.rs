//! Theme diagnostics that depend on a particular value or a failed resource read.

use super::{Codes, record, write};
use sivi::digest::sha256_hex;
use sivi::themes::{self, Choice};
use sivi_core::diagnostic::Code;
use std::path::Path;

const FONT: &str = "fonts/JetBrainsMono-Regular.ttf";
const INVALID: &[u8] = b"missing data";
const FILE: &str = "theme.toml";
const BACKDROP: &str = r#"
[masters.only.slots.backdrop]
binds = "flow"
accepts = ["image"]
layer = "back"
region = { x = "0pt", y = "0pt", width = "100%", height = "100%" }
text = "body"
max_blocks = 1
image = { fit = "cover" }"#;
const COLORS: &str = r##"[colors]
red = "#ff0000"
green = "#00c000"
blue = "#0000ff"
yellow = "#f0e000""##;

fn inspect(seen: &mut Codes, dir: &Path, expected: Code) {
    let diagnostics = match themes::inspect(&Choice::Dir(dir.to_path_buf()), None) {
        Ok((_, warnings)) => warnings,
        Err(failure) => failure.diagnostics,
    };
    record(seen, &diagnostics, expected);
}

fn sample(seen: &mut Codes, text: &str, expected: Code) {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join(FILE), text.as_bytes());
    inspect(seen, dir.path(), expected);
}

pub(super) fn settings(seen: &mut Codes) {
    let path = Path::new(crate::THEMES).join("missing-face").join(FILE);
    let base = sivi::io::read_to_string(&path)
        .unwrap()
        .replace("weight = 300", "weight = 400");
    for (before, after, expected) in [
        ("100pt", "1furlong", Code::ThemeValue),
        ("24pt", "17pt", Code::BelowMinimumSize),
        (
            "color = \"ink\"",
            "color = \"unknown\"",
            Code::UndefinedReference,
        ),
        (
            "binds = \"flow\"",
            "binds = \"flow\"\nfollows = \"nowhere\"",
            Code::BindingConflict,
        ),
        (
            "line_height = 1.4",
            "line_height = 0.9",
            Code::LineHeightBelowFace,
        ),
        ("BIZ UDPGothic", "Unknown Family", Code::FamilyUnknown),
        ("BIZ UDPGothic", "Zen Maru Gothic", Code::FontNotInstalled),
        ("[colors]", COLORS, Code::ManyHues),
        ("#ffffff", "#ffb0b0", Code::VividPaper),
    ] {
        sample(seen, &base.replacen(before, after, 1), expected);
    }
    let fallback = base
        .replace(
            "\"BIZ UDPGothic\"",
            "[\"BIZ UDPGothic\", \"JetBrains Mono\"]",
        )
        .replace("weight = 400", "weight = 700");
    sample(seen, &fallback, Code::FallbackWeight);
    let (before, _) = base.split_once("[masters.").unwrap();
    sample(seen, &format!("{before}[masters]"), Code::NoMasterOrSlot);
    sample(seen, &format!("{base}{BACKDROP}"), Code::BareBackdrop);
    sample(seen, "[unclosed", Code::ThemeToml);
}

pub(super) fn resources(seen: &mut Codes) {
    let blocked = tempfile::tempdir().unwrap();
    sivi::io::create_dir_all(&blocked.path().join(FILE)).unwrap();
    inspect(seen, blocked.path(), Code::ThemeAccess);

    let fixture = Path::new(crate::THEMES).join("custom-font");
    let text = sivi::io::read_to_string(&fixture.join(FILE)).unwrap();
    let bytes = sivi::io::read(&fixture.join(FONT)).unwrap();
    for expected in [
        Code::FontMissing,
        Code::ResourceAccess,
        Code::FamilyMismatch,
        Code::FontUnreadable,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let font = dir.path().join(FONT);
        sivi::io::create_dir_all(&dir.path().join("fonts")).unwrap();
        let mut source = text.clone();
        if expected == Code::ResourceAccess {
            sivi::io::create_dir_all(&font).unwrap();
        } else if expected == Code::FamilyMismatch {
            write(&font, &bytes);
            source = source.replacen("JetBrains Mono", "Other Family", 1);
        } else if expected == Code::FontUnreadable {
            write(&font, INVALID);
            source = source.replace(&sha256_hex(&[&bytes]), &sha256_hex(&[INVALID]));
        }
        write(&dir.path().join(FILE), source.as_bytes());
        inspect(seen, dir.path(), expected);
    }
}
