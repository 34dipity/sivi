//! Archive members use forward slashes and portable file names.

use crate::{code_themes, dist::Target, fonts, fs};
use anyhow::{Result, ensure};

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
