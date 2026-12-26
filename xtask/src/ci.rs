//! The hosted entry points, which run the same checks as the local commands.

use crate::{check, proofs, tool};
use anyhow::{Context, Result, bail};
use std::path::Path;

fn proof_base() -> Result<Option<String>> {
    match std::env::var("PROOF_BASE") {
        Ok(base) if base.is_empty() => Ok(None),
        Ok(base) => Ok(Some(base)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error).context("read PROOF_BASE"),
    }
}

fn proof_options() -> Result<proofs::Options> {
    let full = match std::env::var("PROOF_FULL") {
        Ok(value) if value == "true" => true,
        Ok(value) if value == "false" || value.is_empty() => false,
        Err(std::env::VarError::NotPresent) => false,
        Ok(value) => bail!("invalid PROOF_FULL value {value}"),
        Err(error) => return Err(error).context("read PROOF_FULL"),
    };
    Ok(proofs::Options {
        ci: !full,
        only: None,
        base: if full { None } else { proof_base()? },
        plan: false,
    })
}

/// Runs one hosted entry point.
///
/// # Errors
///
/// Returns an error when the entry point is unknown or its checks fail.
pub fn run(root: &Path, words: &[&str]) -> Result<()> {
    match words {
        ["check"] => check::run(root, check::Scope::Everything),
        ["test"] => tool::succeed(
            tool::Tool::Cargo.command(root).args([
                "nextest",
                "run",
                "--locked",
                "--workspace",
                "--all-targets",
                "--no-tests=fail",
            ]),
            "cargo nextest",
        ),
        ["proofs"] => proofs::run(root, &proof_options()?),
        _ => bail!("usage: cargo xtask ci check|test|proofs"),
    }
}

#[cfg(test)]
mod tests {
    use super::run;
    use std::path::Path;

    #[test]
    fn job_results_are_judged_by_the_workflow_itself() {
        let refusal = run(Path::new("."), &["gate", "ci"]).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            "usage: cargo xtask ci check|test|proofs"
        );
    }
}
