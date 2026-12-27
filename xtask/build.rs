//! Give the worker and its image recipes a common set of verification tools.

use anyhow::{Result, ensure};
use std::collections::BTreeMap;

type Tools = BTreeMap<String, BTreeMap<String, String>>;

#[cfg(not(test))]
pub use raw::instruction;

#[cfg(not(test))]
mod raw {
    #[expect(
        clippy::disallowed_macros,
        reason = "Cargo reads build script instructions from standard output"
    )]
    pub fn instruction(message: &str) {
        println!("cargo::{message}");
    }
}

#[cfg(not(test))]
fn main() -> Result<()> {
    instruction("rerun-if-changed=../verification/tools.toml");
    for (key, value) in settings(include_str!("../verification/tools.toml"))? {
        instruction(&format!("rustc-env=SIVI_{key}={value}"));
    }
    Ok(())
}

/// The versions and build arguments shared by the builder and the verifier.
///
/// # Errors
///
/// Rejects malformed entries before writing any Cargo instruction.
pub fn settings(source: &str) -> Result<BTreeMap<String, String>> {
    let tools: Tools = toml::from_str(source)?;
    let mut settings = BTreeMap::new();
    for (group, entries) in tools {
        ensure!(
            matches!(group.as_str(), "rust" | "quint" | "runner"),
            "unknown group {group}"
        );
        let prefix = group.to_ascii_uppercase();
        let mut arguments = Vec::new();
        for (key, value) in entries {
            ensure!(
                !key.is_empty()
                    && key != "ARGS"
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                    && !value.is_empty()
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._:/+@".contains(&b)),
                "invalid verification tool in {group}"
            );
            arguments.push(format!("{key}={value}"));
            settings.insert(format!("{prefix}_{key}"), value);
        }
        settings.insert(format!("{prefix}_ARGS"), arguments.join(" "));
    }
    Ok(settings)
}
