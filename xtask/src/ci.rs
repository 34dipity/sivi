//! The hosted entry points, which run the same checks as the local commands.

use crate::{check, tool};
use anyhow::{Result, bail};
use std::path::Path;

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
        _ => bail!("usage: cargo xtask ci check|test"),
    }
}

#[cfg(test)]
mod tests {
    use super::run;
    use std::path::Path;

    #[test]
    fn job_results_are_judged_by_the_workflow_itself() {
        for words in [["gate", "ci"], ["proofs", "--plan"]] {
            let refusal = run(Path::new("."), &words).unwrap_err();
            assert_eq!(refusal.to_string(), "usage: cargo xtask ci check|test");
        }
    }
}
