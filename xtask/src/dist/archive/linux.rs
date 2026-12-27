//! GNU readelf can report a dynamic section for a static position-independent executable.

use crate::dist::Target;
use anyhow::{Result, ensure};

const NO_DYNAMIC: &str = "There is no dynamic section in this file.";
const DYNAMIC: &str = "Dynamic section at offset ";

/// Checks the ELF header, program headers, and dynamic section from GNU readelf.
///
/// # Errors
///
/// Rejects the wrong architecture, an interpreter, or a shared library dependency.
pub fn verify_elf(target: Target, header: &str, programs: &str, dynamic: &str) -> Result<()> {
    let machine = match target {
        Target::LinuxArm => "AArch64",
        Target::LinuxX64 => "Advanced Micro Devices X86-64",
        Target::MacArm | Target::WindowsX64 => anyhow::bail!("expected an ELF target"),
    };
    let field = |key: &str, value: &str| {
        let mut entries = header
            .lines()
            .filter_map(|line| line.trim().strip_prefix(key));
        entries.next().map(str::trim) == Some(value) && entries.next().is_none()
    };
    ensure!(
        field("Class:", "ELF64") && field("Machine:", machine),
        "expected an ELF64 binary for {machine}"
    );
    let segment = |kind| {
        programs
            .lines()
            .any(|line| line.split_whitespace().next() == Some(kind))
    };
    ensure!(
        segment("LOAD") && !segment("INTERP"),
        "expected a loadable ELF file without an interpreter"
    );
    let section = dynamic.trim();
    ensure!(
        (section == NO_DYNAMIC || section.starts_with(DYNAMIC)) && !section.contains("(NEEDED)"),
        "expected an ELF file without shared library dependencies"
    );
    Ok(())
}
