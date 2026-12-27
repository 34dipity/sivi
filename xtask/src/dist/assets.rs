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
    Ok(checked_assets(root)?.0)
}

fn checked_assets(root: &Path) -> Result<(BTreeMap<String, String>, fonts::Manifest)> {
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
    Ok((files, assets))
}

const TYPESETTER: &str = "sivi-typst";
const THEME: &str = "sivi-theme";
const FONT_LICENSE: &str = "OFL-1.1";
const SCHEME_LICENSE: &str = "MIT";

fn asset(name: &str, digest: &str, license: &str) -> serde_json::Value {
    serde_json::json!({
        "type":"file", "name":name, "bom-ref":format!("asset:sha256:{digest}"),
        "hashes":[{"alg":"SHA-256","content":digest}],
        "licenses":[{"license":{"id":license}}]
    })
}

/// Lists the bundled files by the package that embeds them.
///
/// # Errors
///
/// Reports an incomplete asset set, a missing license, or an unreadable file.
pub fn asset_components(root: &Path) -> Result<BTreeMap<&'static str, Vec<serde_json::Value>>> {
    let (_, manifest) = checked_assets(root)?;
    let mut faces = Vec::new();
    for face in manifest.font {
        let path = format!("{}/{}", fonts::DIRECTORY, face.file);
        faces.push(asset(&path, &face.sha256, FONT_LICENSE));
    }
    let schemes = code_themes::SCHEMES;
    let digest = fonts::digest(&fs::read(&root.join(schemes))?);
    Ok(BTreeMap::from([
        (TYPESETTER, faces),
        (THEME, vec![asset(schemes, &digest, SCHEME_LICENSE)]),
    ]))
}
