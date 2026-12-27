//! The resource boundary of a verification worker.

use std::time::Duration;

pub const CPU_NANOS: i64 = 2_000_000_000;
pub const MEMORY_BYTES: i64 = 4_294_967_296;
pub const PROCESS_LIMIT: i64 = 256;
const CPU_COUNT: i64 = 2;
const FIRST_RESERVED_EXIT: i32 = 124;
const VERIFIER_FAILURE: u8 = 1;
const INCOMPLETE_RESULTS: u8 = 125;

pub(crate) const PREPARATION_LIMIT: Duration = Duration::from_mins(20);

pub(crate) const fn budget(verifier: Verifier) -> Duration {
    match verifier {
        Verifier::Kani | Verifier::Mutants => Duration::from_hours(2),
        Verifier::Miri => Duration::from_hours(1),
        Verifier::Fuzz => Duration::from_mins(30),
        Verifier::Quint => Duration::from_mins(15),
    }
}

pub(crate) fn run_deadline(
    verifier: Verifier,
    started: Duration,
    ready: Duration,
) -> Option<Duration> {
    if ready.checked_sub(started)? >= PREPARATION_LIMIT {
        return None;
    }
    ready.checked_add(budget(verifier))
}

/// One verifier of the obligation portfolio.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verifier {
    Kani,
    Quint,
    Miri,
    Fuzz,
    Mutants,
}

impl Verifier {
    pub const ALL: [Self; 5] = [
        Self::Kani,
        Self::Quint,
        Self::Miri,
        Self::Fuzz,
        Self::Mutants,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Kani => "kani",
            Self::Quint => "quint",
            Self::Miri => "miri",
            Self::Fuzz => "fuzz",
            Self::Mutants => "mutants",
        }
    }

    #[must_use]
    pub fn named(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|step| step.name() == word)
    }
}

#[derive(Debug)]
struct Refusal(String);

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub(crate) fn refusal(reason: String) -> anyhow::Error {
    anyhow::Error::msg(Refusal(reason))
}

/// A mutation worker reserves an incomplete exit for errors outside the test verdict.
#[must_use]
pub fn failure_code(step: &str, error: &anyhow::Error) -> u8 {
    if step == Verifier::Mutants.name() && !error.is::<Refusal>() {
        INCOMPLETE_RESULTS
    } else {
        VERIFIER_FAILURE
    }
}

pub(crate) enum Verdict {
    Held,
    Refused(anyhow::Error),
    Incomplete(anyhow::Error),
}

impl From<anyhow::Result<()>> for Verdict {
    fn from(result: anyhow::Result<()>) -> Self {
        match result {
            Ok(()) => Self::Held,
            Err(error) if error.is::<Refusal>() => Self::Refused(error),
            Err(error) => Self::Incomplete(error),
        }
    }
}

/// Whether an observed worker termination supplies a complete result.
#[must_use]
pub const fn completed(exit_code: i32, interrupted: bool) -> bool {
    !interrupted && exit_code >= 0 && exit_code < FIRST_RESERVED_EXIT
}

/// The hard limits Docker reports for a container.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Limits {
    pub cpu_nanos: i64,
    pub cpu_quota: i64,
    pub cpu_period: i64,
    pub memory: i64,
    pub memory_swap: i64,
    pub processes: i64,
}

impl Limits {
    pub const STANDARD: Self = Self {
        cpu_nanos: CPU_NANOS,
        cpu_quota: 0,
        cpu_period: 0,
        memory: MEMORY_BYTES,
        memory_swap: MEMORY_BYTES,
        processes: PROCESS_LIMIT,
    };

    /// Whether every resource has a hard ceiling within the campaign budget.
    #[must_use]
    pub const fn bounded(self) -> bool {
        let cpu = if self.cpu_nanos > 0 {
            self.cpu_nanos <= CPU_NANOS && self.cpu_quota == 0 && self.cpu_period == 0
        } else if self.cpu_nanos == 0 && self.cpu_quota > 0 && self.cpu_period > 0 {
            match self.cpu_period.checked_mul(CPU_COUNT) {
                Some(ceiling) => self.cpu_quota <= ceiling,
                None => false,
            }
        } else {
            false
        };
        cpu && self.memory > 0
            && self.memory <= MEMORY_BYTES
            && self.memory_swap == self.memory
            && self.processes > 0
            && self.processes <= PROCESS_LIMIT
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_active_verifiers_can_run_as_workers() {
        use super::Verifier;
        let names = Verifier::ALL.map(Verifier::name);
        assert_eq!(
            names.as_slice(),
            ["kani", "quint", "miri", "fuzz", "mutants"]
        );
        assert_eq!(Verifier::named("verus"), None);
    }

    #[test]
    fn incomplete_mutation_results_stop_the_campaign() {
        use super::{Verifier, completed, failure_code, refusal};
        let missing = anyhow::anyhow!("missing mutation results").context("run the tests");
        let missed = refusal("a mutant survived".into()).context("run the tests");
        for step in Verifier::ALL {
            assert_eq!(failure_code(step.name(), &missed), 1);
            let code = failure_code(step.name(), &missing);
            assert_ne!(code, 0);
            assert_eq!(completed(i32::from(code), false), step != Verifier::Mutants);
        }
    }

    #[test]
    fn preparation_cannot_consume_or_extend_a_verifier_budget() {
        use super::{Verifier, run_deadline};
        use crate::containers::{PREPARATION_LIMIT, budget};
        use std::time::Duration;
        let start = Duration::from_hours(3);
        let limit = start + PREPARATION_LIMIT;
        let last = limit.checked_sub(Duration::from_nanos(1)).unwrap();
        for verifier in Verifier::ALL {
            for ready in [start, last] {
                assert_eq!(
                    run_deadline(verifier, start, ready),
                    Some(ready + budget(verifier))
                );
            }
            for invalid in [Duration::ZERO, limit, Duration::MAX] {
                assert_eq!(run_deadline(verifier, start, invalid), None);
            }
            assert_eq!(run_deadline(verifier, Duration::MAX, Duration::MAX), None);
        }
    }
}
