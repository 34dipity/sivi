//! The verification obligation manifest, which names every property, its verifier, and its negative control.

use crate::fs;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::Path;

/// Where the manifest lives.
pub const MANIFEST: &str = "verification/obligations.toml";

/// Every obligation of the repository.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default)]
    pub obligation: Vec<Obligation>,
}

/// One obligation and the verifier that discharges it.
#[derive(Debug, Deserialize)]
#[serde(tag = "verifier", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Obligation {
    /// Every harness in `source` must pass with its covers reached, and every probe must fail on its assertion.
    Kani {
        source: String,
        harnesses: Vec<Harness>,
        #[serde(default)]
        probes: Vec<Probe>,
    },
    /// Every function listed must verify under the pinned Verus with its specification, for inputs of any size.
    Verus {
        source: String,
        functions: Vec<Specification>,
    },
    /// The model must hold its invariant in every reachable state, witness every outcome, and reproduce its traces.
    Quint(QuintModel),
}

/// A Quint model, its probe, and the runs that bind it to the implementation.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuintModel {
    pub spec: String,
    /// The module the gate checks.
    pub main: String,
    /// The module that breaks the invariant, which the model checker must refute.
    pub probe: String,
    pub invariant: String,
    /// The outcomes every simulation must reach.
    pub witnesses: Vec<String>,
    /// The seed of the simulation, which makes the traces repeatable.
    pub seed: String,
    pub samples: u32,
    pub steps: u32,
    /// The distinct states the model checker finds, which a model change must update.
    pub distinct_states: u64,
    /// How many traces of `main` the repository commits under `specs/traces`.
    pub traces: usize,
}

/// A function Verus verifies, with the property its specification states.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Specification {
    pub name: String,
    pub contract: String,
}

/// A Kani harness, with the contract it states and the input domain it admits.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Harness {
    pub name: String,
    /// How many `kani::cover!` checks the harness reaches, which rules out contradictory assumptions.
    pub covers: u64,
    pub contract: String,
    pub input_domain: String,
    pub bound: String,
}

/// A rejecting probe: a harness that asserts a false claim and must fail on the named assertion.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub harness: String,
    pub assertion: String,
}

/// The manifest of a checkout, or an empty one when the file is absent.
///
/// # Errors
///
/// Returns an error when the manifest is present but malformed.
pub fn load(root: &Path) -> Result<Manifest> {
    let path = root.join(MANIFEST);
    if !fs::is_file(&path)? {
        return Ok(Manifest::default());
    }
    let text = fs::read_to_string(&path)?;
    toml::from_str(&text).with_context(|| format!("parse {MANIFEST}"))
}

#[cfg(test)]
mod tests {
    use super::{Manifest, Obligation};

    #[test]
    fn the_manifest_keeps_the_section_and_follower_checks() {
        let manifest = super::load(&crate::root().unwrap());
        assert!(manifest.is_ok());
        let manifest = manifest.unwrap();
        for name in [
            "proofs::sections_are_exactly_one_to_their_count_each_once",
            "proofs::a_follows_chain_ends_inside_its_master_or_names_the_fault",
        ] {
            assert!(manifest.obligation.iter().any(|entry| matches!(
                entry,
                Obligation::Kani { source, harnesses, .. }
                    if source == "crates/sivi-core/src/theme_rules.rs"
                        && harnesses.iter().any(|harness| harness.name == name)
            )));
        }
    }

    #[test]
    fn the_manifest_rejects_the_retired_binding_reference() {
        let source = r#"
[[obligation]]
verifier = "prolog"
spec = "specs/binding.pl"
generated = 200
seed = 42
"#;
        assert!(matches!(
            toml::from_str::<Manifest>(source),
            Err(error) if error.message().contains("unknown variant `prolog`")
        ));
    }

    #[test]
    fn both_replay_models_keep_their_required_outcomes() {
        let manifest = super::load(&crate::root().unwrap()).unwrap();
        for (name, outcomes) in [
            ("binder", &["fallback", "imageMissing", "secondSection"][..]),
            ("ui", &["pendingBuild", "quitWhileBuilding"][..]),
        ] {
            assert!(manifest.obligation.iter().any(|entry| matches!(
                entry,
                Obligation::Quint(model)
                    if model.main == name
                        && outcomes.iter().all(|outcome|
                            model.witnesses.iter().any(|witness| witness == outcome))
            )));
        }
    }

    #[test]
    fn the_manifest_rejects_the_retired_theme_model() {
        let source = r#"
[[obligation]]
verifier = "alloy"
spec = "specs/theme.als"
solver = "sat4j"
[[obligation.checks]]
assertion = "AttributionIsUnique"
instance = "Populated"
counterexample = "AttributionUnchecked"
scope = "for 4 but 4 Int, 6 Binding"
"#;
        assert!(matches!(
            toml::from_str::<Manifest>(source),
            Err(error) if error.message().contains("unknown variant `alloy`")
        ));
    }

    #[test]
    fn the_manifest_rejects_the_retired_publication_model() {
        let source = r#"
[[obligation]]
verifier = "tla"
spec = "specs/publish.tla"
config = "specs/publish.cfg"
probe_config = "specs/publish_probe.cfg"
probe_invariant = "OutputNeverPartial"
distinct_states = 8
"#;
        assert!(matches!(
            toml::from_str::<Manifest>(source),
            Err(error) if error.message().contains("unknown variant `tla`")
        ));
    }

    #[test]
    fn a_kani_obligation_names_its_harnesses_and_probes() {
        let manifest: Manifest = toml::from_str(
            r#"
[[obligation]]
verifier = "kani"
source = "crates/sivi-core/src/fit_rules.rs"
harnesses = [{ name = "fits", covers = 2, contract = "c", input_domain = "i", bound = "b" }]
probes = [{ harness = "rejects_x", assertion = "NEGATIVE_FIT_CONTROL" }]
"#,
        )
        .unwrap();
        let [
            Obligation::Kani {
                source,
                harnesses,
                probes,
            },
        ] = manifest.obligation.as_slice()
        else {
            panic!("one Kani obligation");
        };
        assert_eq!(source, "crates/sivi-core/src/fit_rules.rs");
        assert_eq!(harnesses[0].covers, 2);
        assert_eq!(probes[0].assertion, "NEGATIVE_FIT_CONTROL");
        toml::from_str::<Manifest>("[[obligation]]\nverifier = \"lean\"\n").unwrap_err();
        assert!(
            toml::from_str::<Manifest>("")
                .unwrap()
                .obligation
                .is_empty()
        );
    }
}
