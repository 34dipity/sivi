//! Build and check each archive on its native platform.

mod comparison;
mod contents;
mod linux;
mod output;
mod verify;

use super::Target;
use crate::tool::{self, Tool};
use anyhow::{Context, Result};
pub use comparison::compare_archives;
pub use contents::{archive_files, encode, member_mode, unpack};
pub use linux::verify_elf;
pub use output::{destination, read_fixture_digest, write_outputs};
use std::path::Path;
pub use verify::{check_executable, fixture_digest, verify_embedded};

/// Checks static linking for Linux archives on the native runner.
///
/// # Errors
///
/// Reports an unavailable tool, unreadable headers, or an unexpected dependency.
pub fn verify_linkage(target: Target, path: &Path) -> Result<()> {
    match target {
        Target::MacArm | Target::WindowsX64 => return Ok(()),
        Target::LinuxArm | Target::LinuxX64 => {}
    }
    let directory = path.parent().context("readelf needs an executable path")?;
    let inspect = |part: &str| {
        let mut command = Tool::ReadElf.command(directory);
        command.env("LC_ALL", "C").arg(part).arg(path);
        tool::capture(&mut command, &format!("readelf {part} {}", path.display()))
    };
    verify_elf(target, &inspect("-hW")?, &inspect("-lW")?, &inspect("-dW")?)
}
