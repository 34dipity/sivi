//! The resource boundary of a verification worker.

pub const CPU_NANOS: i64 = 2_000_000_000;
pub const MEMORY_BYTES: i64 = 4_294_967_296;
pub const PROCESS_LIMIT: i64 = 256;
const CPU_COUNT: i64 = 2;
const FIRST_RESERVED_EXIT: i32 = 124;

/// One verifier of the obligation portfolio.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verifier {
    Kani,
    Verus,
    Smt,
    Alloy,
    Quint,
    Prolog,
    Tla,
    Miri,
    Fuzz,
    Mutants,
}

impl Verifier {
    pub const ALL: [Self; 10] = [
        Self::Kani,
        Self::Verus,
        Self::Smt,
        Self::Alloy,
        Self::Quint,
        Self::Prolog,
        Self::Tla,
        Self::Miri,
        Self::Fuzz,
        Self::Mutants,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Kani => "kani",
            Self::Verus => "verus",
            Self::Smt => "smt",
            Self::Alloy => "alloy",
            Self::Quint => "quint",
            Self::Prolog => "prolog",
            Self::Tla => "tla",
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

/// Whether an observed worker termination supplies a complete result.
#[must_use]
pub const fn completed(exit_code: i32, oom: bool, infrastructure_error: bool) -> bool {
    !oom && !infrastructure_error && exit_code >= 0 && exit_code < FIRST_RESERVED_EXIT
}

/// The hard limits Docker reports for a container.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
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

#[cfg(kani)]
mod proofs {
    use super::{CPU_NANOS, FIRST_RESERVED_EXIT, Limits, MEMORY_BYTES, PROCESS_LIMIT, completed};

    #[kani::proof]
    fn every_admitted_worker_has_hard_cpu_memory_and_process_ceilings() {
        let limits: Limits = kani::any();
        if limits.bounded() {
            assert!(limits.memory > 0 && limits.memory <= MEMORY_BYTES);
            assert_eq!(limits.memory_swap, limits.memory);
            assert!(limits.processes > 0 && limits.processes <= PROCESS_LIMIT);
            if limits.cpu_nanos > 0 {
                assert!(limits.cpu_nanos <= CPU_NANOS);
            } else {
                assert_eq!(limits.cpu_nanos, 0);
                assert!(limits.cpu_quota > 0 && limits.cpu_period > 0);
                assert!(
                    i128::from(limits.cpu_quota) <= i128::from(limits.cpu_period).wrapping_mul(2)
                );
            }
        }
        kani::cover!(limits.bounded());
        kani::cover!(!limits.bounded());
    }

    #[kani::proof]
    fn rejects_a_worker_with_unlimited_memory() {
        kani::assert(
            Limits {
                memory: 0,
                ..Limits::STANDARD
            }
            .bounded(),
            "NEGATIVE_VERIFICATION_CONTROL",
        );
    }

    #[kani::proof]
    fn exhausted_workers_never_supply_a_complete_verdict() {
        let exit: i32 = kani::any();
        let oom: bool = kani::any();
        let infrastructure_error: bool = kani::any();
        let complete = completed(exit, oom, infrastructure_error);
        if oom || infrastructure_error || !(0..FIRST_RESERVED_EXIT).contains(&exit) {
            assert!(!complete);
        }
        if complete {
            assert!(!oom && !infrastructure_error);
            assert!((0..FIRST_RESERVED_EXIT).contains(&exit));
        }
        kani::cover!(complete && exit != 0);
        kani::cover!(!complete && exit == 0);
    }
}

#[cfg(test)]
mod tests {
    use super::{CPU_NANOS, Limits, MEMORY_BYTES, PROCESS_LIMIT, Verifier};

    #[test]
    fn only_verifier_names_select_a_verifier() {
        for step in Verifier::ALL {
            assert_eq!(Verifier::named(step.name()), Some(step));
        }
        for name in ["unknown", "specs/a.als", "Cargo.lock", "specs/a.qnt"] {
            assert_eq!(Verifier::named(name), None);
        }
    }

    #[test]
    fn a_status_alone_never_overrides_exhaustion() {
        use super::completed;
        for exit in [0, 1, 12, 42, 123] {
            assert!(completed(exit, false, false));
            assert!(!completed(exit, true, false));
            assert!(!completed(exit, false, true));
        }
        for exit in [
            i32::MIN,
            -1,
            124,
            125,
            126,
            127,
            130,
            137,
            143,
            255,
            i32::MAX,
        ] {
            assert!(!completed(exit, false, false));
        }
    }

    #[test]
    fn the_standard_budget_and_a_smaller_budget_are_admitted() {
        assert!(Limits::STANDARD.bounded());
        assert!(
            Limits {
                cpu_nanos: 1,
                memory: 1,
                memory_swap: 1,
                processes: 1,
                ..Limits::STANDARD
            }
            .bounded()
        );
        assert!(
            Limits {
                cpu_nanos: 0,
                cpu_quota: 200_000,
                cpu_period: 100_000,
                ..Limits::STANDARD
            }
            .bounded()
        );
    }

    #[test]
    fn each_missing_or_excessive_limit_is_refused() {
        assert!(
            !Limits {
                cpu_quota: 1,
                ..Limits::STANDARD
            }
            .bounded()
        );
        assert!(
            !Limits {
                cpu_period: 1,
                ..Limits::STANDARD
            }
            .bounded()
        );
        for value in [i64::MIN, -1, 0, CPU_NANOS + 1, i64::MAX] {
            assert!(
                !Limits {
                    cpu_nanos: value,
                    ..Limits::STANDARD
                }
                .bounded()
            );
        }
        for value in [i64::MIN, -1, 0, MEMORY_BYTES + 1, i64::MAX] {
            assert!(
                !Limits {
                    memory: value,
                    ..Limits::STANDARD
                }
                .bounded()
            );
        }
        for value in [i64::MIN, -1, 0, PROCESS_LIMIT + 1, i64::MAX] {
            assert!(
                !Limits {
                    processes: value,
                    ..Limits::STANDARD
                }
                .bounded()
            );
        }
        for value in [i64::MIN, -1, 0, MEMORY_BYTES + 1, i64::MAX] {
            assert!(
                !Limits {
                    memory_swap: value,
                    ..Limits::STANDARD
                }
                .bounded()
            );
        }
        assert!(
            !Limits {
                cpu_nanos: 0,
                cpu_quota: 300_000,
                cpu_period: 100_000,
                ..Limits::STANDARD
            }
            .bounded()
        );
    }
}
