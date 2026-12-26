//! Run the committed parser inputs against the same checks as the separate verification worker.

use anyhow::{Context, Result, ensure};
use std::path::Path;

#[path = "../../../fuzz/replay.rs"]
pub mod targets;

const CORPUS: &str = "../../fuzz/corpus";
const SOURCES: &str = "../../fuzz/fuzz_targets";
const DECK: [&str; 2] = ["deck_scanner", "markdown_ir"];
const THEME: [&str; 3] = ["schemes_toml", "theme_toml", "theme_units"];
const CORE: [&str; 2] = ["front_matter", "image_header"];

fn replay_directory(directory: &Path, check: fn(&[u8])) -> Result<usize> {
    let mut count = 0_usize;
    for path in sivi::io::entries(directory)? {
        let kind = std::fs::symlink_metadata(&path)?.file_type();
        if kind.is_dir() {
            count = count.strict_add(replay_directory(&path, check)?);
        } else {
            ensure!(kind.is_file(), "unsupported input {}", path.display());
            check(&sivi::io::read(&path)?);
            count = count.strict_add(1);
        }
    }
    Ok(count)
}

fn replay(name: &str) -> Result<usize> {
    let check = targets::checker(name).with_context(|| format!("missing check for {name}"))?;
    replay_directory(&Path::new(CORPUS).join(name), check)
}

#[test]
fn deck_inputs_reach_the_scanner_and_the_markdown_parser() {
    for name in DECK {
        assert!(replay(name).unwrap() > 0, "no inputs reached {name}");
    }
}

#[test]
fn the_theme_loader_reads_themes_code_schemes_and_units() {
    for name in THEME {
        assert!(replay(name).unwrap() > 0, "no inputs reached {name}");
    }
}

#[test]
fn the_core_reads_front_matter_and_image_headers() {
    for name in CORE {
        assert!(replay(name).unwrap() > 0, "no inputs reached {name}");
    }
}

#[test]
fn every_target_has_a_native_replay() {
    let mut replayed: Vec<_> = DECK.into_iter().chain(THEME).chain(CORE).collect();
    replayed.sort_unstable();
    let sources = sivi::io::entries(Path::new(SOURCES)).unwrap();
    let mut names: Vec<_> = sources
        .iter()
        .filter_map(|path| path.file_name()?.to_str()?.strip_suffix(".rs"))
        .collect();
    names.sort_unstable();
    assert_eq!(names, replayed);
}

#[test]
fn only_corpus_files_count_as_replayed_inputs() {
    let root = tempfile::tempdir().unwrap();
    let nested = root.path().join("nested");
    sivi::io::create_dir_all(&nested).unwrap();
    let check = targets::checker("front_matter").unwrap();
    assert_eq!(replay_directory(root.path(), check).unwrap(), 0);
    let _input = tempfile::NamedTempFile::new_in(&nested).unwrap();
    assert_eq!(replay_directory(root.path(), check).unwrap(), 1);
    let missing = replay("unregistered");
    assert!(matches!(missing, Err(error) if error.to_string().contains("missing check")));
}
