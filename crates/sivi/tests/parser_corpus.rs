//! Run the committed parser inputs against the same checks as the separate verification worker.

use anyhow::Result;
use std::path::Path;

#[path = "../../../fuzz/replay.rs"]
pub mod targets;

const CORPUS: &str = "../../fuzz/corpus";

fn replay(name: &str) -> Result<usize> {
    let Some(check) = targets::checker(name) else {
        return Ok(0);
    };
    let mut count = 0_usize;
    for entry in std::fs::read_dir(Path::new(CORPUS).join(name))? {
        let path = entry?.path();
        check(&sivi::io::read(&path)?);
        count = count.strict_add(1);
    }
    Ok(count)
}

#[test]
fn deck_inputs_reach_the_scanner_and_the_markdown_parser() {
    for name in ["deck_scanner", "markdown_ir"] {
        assert!(replay(name).unwrap() > 0);
    }
}

#[test]
fn the_theme_loader_reads_themes_code_schemes_and_units() {
    for name in ["schemes_toml", "theme_toml", "theme_units"] {
        assert!(replay(name).unwrap() > 0);
    }
}

#[test]
fn the_core_reads_front_matter_and_image_headers() {
    for name in ["front_matter", "image_header"] {
        assert!(replay(name).unwrap() > 0);
    }
}
