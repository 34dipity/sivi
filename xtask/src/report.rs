//! A sequence of named steps that runs every step and then reports each failure together.

use anyhow::{Result, ensure};
use std::fmt;

/// The reason a step did not run on this host, which a report lists apart from the failures.
#[derive(Debug)]
pub struct Skipped(pub String);

impl fmt::Display for Skipped {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "skipped, {}", self.0)
    }
}

impl std::error::Error for Skipped {}

/// The outcome of the steps run so far.
#[derive(Debug, Default)]
pub struct Report {
    failures: Vec<String>,
    skipped: Vec<String>,
}

impl Report {
    /// Runs one step, recording a failure or a skip without stopping the later steps.
    pub fn stage(&mut self, name: &str, run: impl FnOnce() -> Result<()>) {
        eprintln!("==> {name}");
        let Err(error) = run() else { return };
        eprintln!("{name}: {error:#}");
        let steps = if error.is::<Skipped>() {
            &mut self.skipped
        } else {
            &mut self.failures
        };
        steps.push(name.to_owned());
    }

    /// The names of the steps that failed.
    #[must_use]
    pub fn failures(&self) -> &[String] {
        &self.failures
    }

    /// The closing line of a sequence without a failure, which names each skipped step.
    #[must_use]
    pub fn summary(&self, what: &str) -> String {
        if self.skipped.is_empty() {
            return format!("{what}: clean");
        }
        format!("{what}: clean; skipped: {}", self.skipped.join(", "))
    }

    /// Succeeds when no step failed, and otherwise names each failed step.
    ///
    /// # Errors
    ///
    /// Returns an error listing the failed steps.
    pub fn finish(self, what: &str) -> Result<()> {
        ensure!(
            self.failures.is_empty(),
            "{what} failed: {}",
            self.failures.join(", ")
        );
        eprintln!("{}", self.summary(what));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Report;
    use anyhow::anyhow;

    #[test]
    fn every_step_runs_and_each_failure_is_named() {
        let mut report = Report::default();
        let mut ran = Vec::new();
        report.stage("first", || {
            ran.push("first");
            Err(anyhow!("broken"))
        });
        report.stage("second", || {
            ran.push("second");
            Ok(())
        });
        assert_eq!(ran, ["first", "second"]);
        assert_eq!(report.failures(), ["first"]);
        let error = report.finish("steps").unwrap_err();
        assert_eq!(error.to_string(), "steps failed: first");
        Report::default().finish("steps").unwrap();
    }
}
