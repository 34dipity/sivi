//! Archive members use forward slashes and portable file names.

use crate::{code_themes, dist::Target, fonts, fs};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

const NOTICES: &str = "THIRD-PARTY-NOTICES.txt";
const PROJECT_LICENSES: [&str; 2] = ["LICENSE-APACHE", "LICENSE-MIT"];
const FONT_LICENSE_SUFFIX: &str = "-OFL.txt";

fn font_license(name: &str) -> bool {
    let Some((fonts::DIRECTORY, file)) = name.split_once('/') else {
        return false;
    };
    file.strip_suffix(FONT_LICENSE_SUFFIX)
        .is_some_and(|family| {
            !family.is_empty()
                && family
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

/// Selects permissions for the executable and its license documents.
///
/// # Errors
///
/// Rejects an unexpected entry or a path outside the archive.
pub fn member_mode(target: Target, name: &str) -> Result<u32> {
    if name == target.executable_name() {
        return Ok(fs::EXECUTABLE_MODE);
    }
    ensure!(
        matches!(name, NOTICES | code_themes::LICENSE)
            || PROJECT_LICENSES.contains(&name)
            || font_license(name),
        "unsupported archive path {name:?}"
    );
    Ok(fs::DOCUMENT_MODE)
}

fn validate_files(target: Target, files: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    let mut folded = BTreeSet::new();
    for (name, data) in files {
        let mode = member_mode(target, name)?;
        ensure!(
            folded.insert(name.to_ascii_lowercase()),
            "duplicate path {name}"
        );
        if mode == fs::DOCUMENT_MODE {
            let text = std::str::from_utf8(data)?;
            ensure!(
                !text.trim().is_empty() && !text.contains('\0'),
                "invalid document {name}"
            );
        } else {
            ensure!(!data.is_empty(), "empty executable");
        }
    }
    let required = [target.executable_name(), NOTICES, code_themes::LICENSE];
    for name in required.into_iter().chain(PROJECT_LICENSES) {
        ensure!(files.contains_key(name), "missing archive entry {name}");
    }
    ensure!(
        files.keys().any(|name| font_license(name)),
        "missing font license"
    );
    Ok(())
}

/// Collects the original bytes of each archive entry in file name order.
///
/// # Errors
///
/// Rejects missing files, invalid documents, or conflicting paths.
pub fn archive_files(
    target: Target,
    program: Vec<u8>,
    licenses: BTreeMap<String, String>,
    notices: String,
) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::from([
        (target.executable_name().to_owned(), program),
        (NOTICES.to_owned(), notices.into_bytes()),
    ]);
    for (name, text) in licenses {
        ensure!(
            files.insert(name, text.into_bytes()).is_none(),
            "duplicate archive entry"
        );
    }
    validate_files(target, &files)?;
    Ok(files)
}

/// Writes a ZIP file in name order with fixed timestamps and permissions.
///
/// # Errors
///
/// Rejects invalid members and reports a failure to write the archive.
pub fn encode(target: Target, files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>> {
    use std::io::{Cursor, Write};
    use zip::{CompressionMethod, DateTime, System, ZipWriter, write::SimpleFileOptions};

    validate_files(target, files)?;
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::DEFAULT
        .system(System::Unix)
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::DEFAULT);
    for (name, data) in files {
        let mode = member_mode(target, name)?;
        archive.start_file(name.as_str(), options.unix_permissions(mode))?;
        archive.write_all(data)?;
    }
    Ok(archive.finish()?.into_inner())
}
