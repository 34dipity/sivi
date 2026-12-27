//! Project licenses keep their paths relative to the checkout.

use crate::{code_themes, fonts, fs};
use anyhow::{Result, ensure};
use std::{collections::BTreeMap, path::Path};

const PROJECT: [&str; 2] = ["LICENSE-APACHE", "LICENSE-MIT"];
const DIRECTORIES: [&str; 3] = [fonts::DIRECTORY, "themes", "themes/code"];

fn file(root: &Path, name: &str) -> Result<()> {
    ensure!(
        fs::entry_kind(&root.join(name))? == fs::Kind::File,
        "expected a file at {name}"
    );
    Ok(())
}

fn font(root: &Path, name: &str) -> Result<String> {
    ensure!(
        Path::new(name).file_name().is_some_and(|base| base == name)
            && !name.contains(['\\', ':'])
            && !name.contains(char::is_control),
        "invalid font asset {name:?}"
    );
    let path = format!("{}/{name}", fonts::DIRECTORY);
    file(root, &path)?;
    Ok(path)
}

/// Collects the project and asset licenses for the archive.
///
/// # Errors
///
/// Rejects an invalid asset or a missing, unreadable, or empty license.
pub fn licenses(root: &Path) -> Result<BTreeMap<String, String>> {
    for directory in DIRECTORIES {
        ensure!(
            fs::entry_kind(&root.join(directory))? == fs::Kind::Directory,
            "expected a directory at {directory}"
        );
    }
    file(root, fonts::MANIFEST)?;
    file(root, code_themes::SCHEMES)?;
    let assets: fonts::Manifest =
        toml::from_str(&fs::read_to_string(&root.join(fonts::MANIFEST))?)?;
    ensure!(
        !assets.font.is_empty() && !assets.license.is_empty(),
        "missing bundled fonts or licenses"
    );
    for face in &assets.font {
        font(root, &face.file)?;
    }
    let mut files = BTreeMap::new();
    let project = PROJECT
        .into_iter()
        .chain([code_themes::LICENSE])
        .map(|name| {
            file(root, name)?;
            Ok(name.to_owned())
        });
    for entry in project.chain(
        assets
            .license
            .iter()
            .map(|license| font(root, &license.file)),
    ) {
        let name = entry?;
        let text = fs::read_to_string(&root.join(&name))?;
        ensure!(!text.trim().is_empty(), "empty license at {name}");
        ensure!(
            files.insert(name.clone(), text).is_none(),
            "duplicate license at {name}"
        );
    }
    fonts::verify(root)?;
    code_themes::verify(root)?;
    Ok(files)
}
