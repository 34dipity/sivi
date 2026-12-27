//! Notices kept in dependency source trees include the licenses of nested assets.

use crate::{fs, portable};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, path::Path};

fn is_notice(name: &str) -> bool {
    name.split(|ch: char| !ch.is_ascii_alphabetic())
        .any(|word| {
            matches!(
                word.to_ascii_lowercase().as_str(),
                "license"
                    | "licence"
                    | "copying"
                    | "notice"
                    | "authors"
                    | "copyright"
                    | "unlicense"
            )
        })
}

fn collect(root: &Path, directory: &Path, files: &mut BTreeMap<String, String>) -> Result<()> {
    for path in fs::entries(directory)? {
        let name = path
            .file_name()
            .and_then(|base| base.to_str())
            .context("invalid source name")?;
        ensure!(
            !name.contains(['\\', ':']) && !name.contains(char::is_control),
            "invalid source name {name:?}"
        );
        if fs::entry_kind(&path)? == fs::Kind::Directory {
            collect(root, &path, files)?;
        } else if is_notice(name) {
            let relative = portable(path.strip_prefix(root)?);
            let text = fs::read_to_string(&path)?;
            ensure!(
                !text.trim().is_empty() && !text.contains('\0'),
                "invalid notice {relative}"
            );
            files.insert(relative, text);
        }
    }
    Ok(())
}

/// Reads individual notice files from one unpacked package.
///
/// # Errors
///
/// Rejects an absent source tree, symbolic links, invalid names, and unreadable notices.
pub fn source_notices(root: &Path) -> Result<BTreeMap<String, String>> {
    ensure!(
        fs::entry_kind(root)? == fs::Kind::Directory,
        "expected package directory"
    );
    let mut files = BTreeMap::new();
    collect(root, root, &mut files)?;
    Ok(files)
}
