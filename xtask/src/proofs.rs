//! The proof gate: every verifier of the obligation manifest, each shown to refuse a false claim.

use crate::containers::{self, Campaign};
use crate::obligations::{self, Harness, Manifest, Obligation};
use crate::structure::{self, CORE, Harnesses};
use crate::tool::{self, FUZZ_VERSION, KANI_VERSION, MUTANTS_VERSION, Tool};
use crate::{fs, portable, verus};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A crate whose one harness asserts a false claim, which the Kani gate must refuse.
pub const KANI_FIXTURE: &str = "xtask/proofs/kani-negative";
pub const KANI_FIXTURE_HARNESS: &str = "the_gate_refuses_a_false_claim";
pub const KANI_FIXTURE_ASSERTION: &str = "NEGATIVE_FIXTURE_CONTROL";

/// A fuzz target whose committed corpus makes it panic, which the replay must refuse.
pub const FUZZ_FIXTURE: &str = "xtask/proofs/fuzz-fixture";
pub const FUZZ_FIXTURE_TARGET: &str = "crash";

/// A crate with undefined behavior, which the Miri gate must refuse.
pub const MIRI_FIXTURE: &str = "xtask/proofs/miri-fixture";

/// A crate whose test asserts nothing, which the mutation gate must refuse.
pub const MUTANTS_FIXTURE: &str = "xtask/proofs/mutants-fixture";

/// The separate cargo-fuzz workspace of the product.
pub const FUZZ: &str = "fuzz";

/// The parsers whose dependencies Miri exercises.
pub const MIRI_CRATES: [&str; 2] = ["sivi-markdown", "sivi-theme"];

/// The budgets of the mutation campaign over the decision core, which `assure.toml` declares once they are met.
pub const MISSED_CEILING: u64 = 0;
pub const TIMEOUT_CEILING: u64 = 0;

const MUTANT_JOBS: &str = "2";
const MUTANT_TEST_THREADS: &str = "1";
const MAX_REPORT_BYTES: u64 = 16 * 1024 * 1024;
const MIRI_TARGET: &str = "target/miri";
const CORPUS_REPLAY: &[&str] = &["-runs=0"];
/// The worker installs Rust for glibc, and the cargo-fuzz executable defaults to musl.
const REPLAY_TARGET: &str = "x86_64-unknown-linux-gnu";
/// The nextest profile Miri runs under, which bounds the time of each test.
const MIRI_PROFILE: &str = "miri";
const MUTANTS_OUTPUT: &str = "target/proofs/mutants";
/// The crates the mutation campaign runs over, each judged by its own tests alone.
const MUTANT_PACKAGES: [&str; 3] = ["sivi-core", "sivi-markdown", "sivi-theme"];
const COMMIT_DIGITS: usize = 40;
const FIXTURE_OUTPUT: &str = "target/proofs/fixtures";

pub use crate::worker::Verifier as Step;

/// Which verifiers run.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Options {
    /// An automatic run, which leaves mutation testing to an explicit full campaign.
    pub ci: bool,
    pub only: Option<Step>,
    pub plan: bool,
    pub package: Option<&'static str>,
    pub base: Option<String>,
}

impl Options {
    /// Only a focused mutation run can narrow its selection by package or commit.
    #[must_use]
    pub fn from_words(words: &[&str]) -> Option<Self> {
        let mut options = Self::default();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            match *word {
                "--ci" => options.ci = true,
                "--only" if options.only.is_none() => {
                    options.only = Some(Step::named(words.next()?)?);
                }
                "--package" if options.package.is_none() => {
                    let name = words.next()?;
                    options.package = Some(MUTANT_PACKAGES.into_iter().find(|item| item == name)?);
                }
                "--base" if options.base.is_none() => {
                    let base = words.next()?;
                    if base.len() != COMMIT_DIGITS || !base.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return None;
                    }
                    options.base = Some(base.to_ascii_lowercase());
                }
                "--plan" => options.plan = true,
                _ => return None,
            }
        }
        let filtered = options.package.is_some() || options.base.is_some();
        (!filtered || options.only == Some(Step::Mutants)).then_some(options)
    }

    #[must_use]
    pub fn selected(&self) -> Vec<Step> {
        self.only.map_or_else(
            || {
                Step::ALL
                    .into_iter()
                    .filter(|step| !(self.ci && *step == Step::Mutants))
                    .collect()
            },
            |step| vec![step],
        )
    }

    fn selection(&self, root: &Path) -> Result<Plan> {
        let selected = self.selected();
        let mut packages = if selected.contains(&Step::Mutants) {
            self.package
                .map_or_else(|| MUTANT_PACKAGES.to_vec(), |package| vec![package])
        } else {
            Vec::new()
        };
        let patch = self
            .base
            .as_deref()
            .map(|base| crate::mutation::patch(root, base, &mut packages))
            .transpose()?;
        Ok(Plan {
            base: self.base.clone(),
            patch,
            packages,
            inputs: containers::source_digest(root)?,
            steps: selected.iter().map(|step| step.name()).collect(),
            preparation_seconds: containers::PREPARATION_LIMIT.as_secs(),
            verifier_seconds: selected
                .into_iter()
                .map(|step| (step.name(), containers::budget(step).as_secs()))
                .collect(),
        })
    }
}

#[derive(Debug, serde::Serialize)]
struct Plan {
    inputs: String,
    steps: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    packages: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base: Option<String>,
    #[serde(skip)]
    patch: Option<String>,
    preparation_seconds: u64,
    verifier_seconds: std::collections::BTreeMap<&'static str, u64>,
}

impl Plan {
    fn worker_words(&self, step: Step) -> Vec<&'static str> {
        let mut words = vec!["proof-worker", step.name()];
        if step == Step::Mutants {
            if self.patch.is_some() {
                words.push("--in-diff");
            }
            words.extend(&self.packages);
        }
        words
    }
}

#[derive(Debug, Deserialize)]
struct KaniReport {
    metadata: KaniMetadata,
    property_details: Vec<KaniProperties>,
    verification_results: KaniResults,
}

#[derive(Debug, Deserialize)]
struct KaniMetadata {
    kani_version: String,
}

#[derive(Debug, Deserialize)]
struct KaniProperties {
    harness_id: String,
    property_details: KaniCounts,
}

#[derive(Debug, Deserialize)]
struct KaniCounts {
    failed: u64,
    undetermined: u64,
    solver_error: u64,
    satisfied: u64,
    unsatisfiable: u64,
}

#[derive(Debug, Deserialize)]
struct KaniResults {
    summary: KaniSummary,
    results: Vec<KaniHarnessResult>,
}

#[derive(Debug, Deserialize)]
struct KaniSummary {
    total_harnesses: u64,
    executed: u64,
    status: String,
    successful: u64,
    failed: u64,
}

#[derive(Debug, Deserialize)]
struct KaniHarnessResult {
    harness_id: String,
    status: String,
    checks: Vec<KaniCheck>,
}

#[derive(Debug, Deserialize)]
struct KaniCheck {
    status: String,
    description: String,
    category: String,
}

fn read_report(path: &Path) -> Result<KaniReport> {
    let bytes = fs::read(path)?;
    ensure!(
        u64::try_from(bytes.len()).is_ok_and(|length| length <= MAX_REPORT_BYTES),
        "the Kani report at {} exceeds {MAX_REPORT_BYTES} bytes",
        path.display()
    );
    serde_json::from_slice(&bytes)
        .with_context(|| format!("parse the Kani report at {}", path.display()))
}

fn check_positive(report: &KaniReport, harnesses: &[&Harness]) -> Result<()> {
    let summary = &report.verification_results.summary;
    let count = u64::try_from(harnesses.len()).context("count the harnesses")?;
    ensure!(
        count > 0
            && report.metadata.kani_version == KANI_VERSION
            && summary.status == "completed"
            && summary.total_harnesses == count
            && summary.executed == count
            && summary.successful == count
            && summary.failed == 0
            && report.property_details.len() == harnesses.len()
            && report.verification_results.results.len() == harnesses.len(),
        "the proof inventory requires every declared Kani harness to complete and pass"
    );
    for harness in harnesses {
        let name = &harness.name;
        let properties: Vec<_> = report
            .property_details
            .iter()
            .filter(|item| &item.harness_id == name)
            .collect();
        let results: Vec<_> = report
            .verification_results
            .results
            .iter()
            .filter(|item| &item.harness_id == name)
            .collect();
        let ([properties], [result]) = (properties.as_slice(), results.as_slice()) else {
            bail!("missing or duplicate proof: {name}");
        };
        let counts = &properties.property_details;
        ensure!(
            result.status == "Success"
                && result
                    .checks
                    .iter()
                    .any(|check| check.category == "assertion" && check.status == "Success")
                && counts.failed == 0
                && counts.undetermined == 0
                && counts.solver_error == 0
                && counts.unsatisfiable == 0
                && counts.satisfied == harness.covers
                && result.checks.iter().all(|check| {
                    matches!(
                        check.status.as_str(),
                        "Success" | "Satisfied" | "Unreachable"
                    )
                }),
            "the proof {name} has incomplete checks or reaches other covers than the {} it declares",
            harness.covers
        );
    }
    Ok(())
}

fn check_negative(report: &KaniReport, harness: &str, assertion: &str) -> Result<()> {
    let summary = &report.verification_results.summary;
    let [result] = report.verification_results.results.as_slice() else {
        bail!("a negative control executes exactly one harness");
    };
    let [properties] = report.property_details.as_slice() else {
        bail!("a negative control reports one complete property summary");
    };
    let counts = &properties.property_details;
    ensure!(
        report.metadata.kani_version == KANI_VERSION
            && summary.status == "completed"
            && summary.total_harnesses == 1
            && summary.executed == 1
            && summary.failed == 1
            && summary.successful == 0
            && result.harness_id == harness
            && result.status == "Failure"
            && properties.harness_id == harness
            && counts.failed == 1
            && counts.undetermined == 0
            && counts.solver_error == 0
            && result.checks.iter().any(|check| {
                check.status == "Failure"
                    && check.category == "assertion"
                    && check
                        .description
                        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                        .any(|word| word == assertion)
            }),
        "the negative control {harness} needs the expected assertion counterexample `{assertion}`, not a tool error"
    );
    Ok(())
}

fn kani_command(root: &Path, manifest: Option<&Path>, target: &Path, report: &Path) -> Command {
    let mut command = Tool::Cargo.command(root);
    command.arg("kani");
    match manifest {
        Some(manifest) => {
            command.arg("--manifest-path").arg(manifest);
        }
        None => {
            command.args(["--package", "sivi-core"]);
        }
    }
    command
        .args([
            "--exact",
            "--output-format=terse",
            "-Z",
            "unstable-options",
            "--jobs=1",
        ])
        .arg("--target-dir")
        .arg(target)
        .arg("--export-json")
        .arg(report);
    command
}

/// Every rule module of the core with the harnesses it defines, keyed by its portable path.
///
/// # Errors
///
/// Returns an error when a module cannot be read or parsed.
pub fn discover(root: &Path) -> Result<Vec<(String, Harnesses)>> {
    let mut found = Vec::new();
    for path in fs::files_with_suffix(&root.join(CORE).join("src"), "_rules.rs")? {
        let relative = path
            .strip_prefix(root)
            .with_context(|| format!("{} lies in the checkout", path.display()))?;
        found.push((
            portable(relative),
            structure::harnesses(&fs::read_to_string(&path)?)?,
        ));
    }
    Ok(found)
}

fn sorted(names: &[String]) -> Vec<String> {
    let mut names = names.to_vec();
    names.sort();
    names
}

/// Every way the manifest disagrees with the harnesses the rule modules define.
#[must_use]
pub fn declaration_findings(
    discovered: &[(String, Harnesses)],
    manifest: &Manifest,
) -> Vec<String> {
    let mut findings = Vec::new();
    if discovered.is_empty() {
        findings.push("Kani needs at least one rule module".to_owned());
    }
    for (source, found) in discovered {
        if found.proofs.is_empty() {
            findings.push(format!(
                "{source}: a rule module proves its decision with a `#[kani::proof]` harness in the same file"
            ));
        }
        if !found.has_example {
            findings.push(format!(
                "{source}: a rule module shows a fixed input in an enabled `rejects_*` test"
            ));
        }
        let Some(Obligation::Kani { harnesses, .. }) = manifest
            .obligation
            .iter()
            .find(|obligation| matches!(obligation, Obligation::Kani { source: declared, .. } if declared == source))
        else {
            findings.push(format!(
                "{source} declares no Kani obligation in {}; add one naming its symbolic harnesses",
                obligations::MANIFEST
            ));
            continue;
        };
        let declared: Vec<String> = harnesses
            .iter()
            .map(|harness| harness.name.clone())
            .collect();
        if sorted(&declared) != sorted(&found.proofs) {
            findings.push(format!(
                "{source} defines the proofs {} but the manifest declares {}",
                found.proofs.join(", "),
                declared.join(", ")
            ));
        }
        if !found.probes.is_empty() {
            findings.push(format!(
                "{source}: move fixed `rejects_*` inputs to native tests"
            ));
        }
    }
    findings.extend(contract_findings(discovered, manifest));
    findings.extend(specification_findings(discovered, manifest));
    findings
}

fn contract_findings(discovered: &[(String, Harnesses)], manifest: &Manifest) -> Vec<String> {
    let mut findings = Vec::new();
    let mut declared = std::collections::BTreeSet::new();
    for obligation in &manifest.obligation {
        let Obligation::Kani {
            source, harnesses, ..
        } = obligation
        else {
            continue;
        };
        if !declared.insert(source) {
            findings.push(format!("{source} repeats a Kani declaration"));
        }
        if !discovered.iter().any(|(found, _)| found == source) {
            findings.push(format!(
                "the manifest declares {source}, which is not a rule module of the core"
            ));
        }
        for harness in harnesses {
            for (field, text) in [
                ("contract", &harness.contract),
                ("input_domain", &harness.input_domain),
                ("bound", &harness.bound),
            ] {
                if text.trim().is_empty() {
                    findings.push(format!(
                        "{source}: {} needs a nonempty {field}",
                        harness.name
                    ));
                }
            }
        }
    }
    findings
}

/// Every way the manifest disagrees with the Verus specifications the rule modules carry.
fn specification_findings(discovered: &[(String, Harnesses)], manifest: &Manifest) -> Vec<String> {
    let mut findings = Vec::new();
    let specified: Vec<String> = discovered
        .iter()
        .flat_map(|(source, found)| {
            found
                .specifications
                .iter()
                .map(|name| qualify(source, name))
        })
        .collect();
    let mut declared = Vec::new();
    for obligation in &manifest.obligation {
        let Obligation::Verus { source, functions } = obligation else {
            continue;
        };
        if source != verus::SOURCE {
            findings.push(format!(
                "the manifest declares a Verus obligation over {source}, but the driver verifies {}",
                verus::SOURCE
            ));
        }
        for function in functions {
            if function.contract.trim().is_empty() {
                findings.push(format!(
                    "{source}: {} needs a nonempty contract",
                    function.name
                ));
            }
            declared.push(function.name.clone());
        }
    }
    if sorted(&declared) != sorted(&specified) {
        findings.push(format!(
            "the core carries Verus specifications on {} but the manifest declares {}",
            specified.join(", "),
            declared.join(", ")
        ));
    }
    findings
}

fn run_kani_fixture(root: &Path, scratch: &Path) -> Result<()> {
    let manifest = root.join(KANI_FIXTURE).join("Cargo.toml");
    let report = scratch.join("fixture.json");
    let mut command = kani_command(root, Some(&manifest), &scratch.join("target"), &report);
    command.args(["--harness", KANI_FIXTURE_HARNESS]);
    let passed = tool::status(&mut command, "cargo kani")?;
    ensure!(!passed, "the Kani fixture accepted a false assertion");
    check_negative(
        &read_report(&report)?,
        KANI_FIXTURE_HARNESS,
        KANI_FIXTURE_ASSERTION,
    )
}

/// The harness name Kani matches with `--exact`: the source file's module followed by the name inside it.
#[must_use]
pub fn qualify(source: &str, name: &str) -> String {
    let stem = Path::new(source)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    format!("{stem}::{name}")
}

fn verify_kani(root: &Path) -> Result<()> {
    tool::require_version(
        Tool::Cargo.command(root).arg("kani"),
        "cargo-kani",
        KANI_VERSION,
    )?;
    let discovered = discover(root)?;
    let manifest = obligations::load(root)?;
    let findings = declaration_findings(&discovered, &manifest);
    ensure!(
        findings.is_empty(),
        "the proof inventory is stale:\n{}",
        findings.join("\n")
    );
    let scratch = root.join("target/proofs/kani");
    fs::create_dir_all(&scratch)?;
    let qualified: Vec<Harness> = manifest
        .obligation
        .iter()
        .flat_map(|obligation| match obligation {
            Obligation::Kani {
                source, harnesses, ..
            } => harnesses
                .iter()
                .map(|harness| Harness {
                    name: qualify(source, &harness.name),
                    ..harness.clone()
                })
                .collect::<Vec<_>>(),
            Obligation::Verus { .. } | Obligation::Quint(_) => Vec::new(),
        })
        .collect();
    let harnesses: Vec<&Harness> = qualified.iter().collect();
    let report = scratch.join("proofs.json");
    let mut command = kani_command(root, None, &scratch.join("target"), &report);
    for harness in &harnesses {
        command.args(["--harness", &harness.name]);
    }
    tool::succeed(&mut command, "cargo kani")?;
    check_positive(&read_report(&report)?, &harnesses)?;
    run_kani_fixture(root, &scratch).context("the Kani fixture must be refused")
}

/// Miri runs the tests through nextest, whose `miri` profile ends any test that outlives its budget and names it.
fn miri_command(root: &Path, manifest: Option<&Path>, target: &Path) -> Command {
    let mut command = Tool::CargoNightly.command(root);
    command.args(["miri", "nextest", "run", "--locked"]);
    if let Some(manifest) = manifest {
        command.arg("--manifest-path").arg(manifest);
    } else {
        command.args(["--profile", MIRI_PROFILE]);
        for package in MIRI_CRATES {
            command.args(["--package", package]);
        }
    }
    command.arg("--target-dir").arg(target);
    command
}

fn verify_miri(root: &Path) -> Result<()> {
    tool::capture(
        Tool::CargoNightly
            .command(root)
            .arg("miri")
            .arg("--version"),
        "cargo miri",
    )?;
    let mut command = miri_command(root, None, &root.join(MIRI_TARGET));
    tool::succeed(&mut command, "cargo miri test")?;
    let fixture = root.join(MIRI_FIXTURE);
    let mut fixture_command = miri_command(
        root,
        Some(&fixture.join("Cargo.toml")),
        &root.join(FIXTURE_OUTPUT).join("miri"),
    );
    let refused = tool::output(&mut fixture_command, "cargo miri test on the fixture")?;
    let diagnostic = format!(
        "{}{}",
        String::from_utf8_lossy(&refused.stdout),
        String::from_utf8_lossy(&refused.stderr)
    );
    ensure!(
        !refused.status.success()
            && diagnostic.contains("Undefined Behavior")
            && diagnostic.contains("past_the_end"),
        "the Miri fixture needs its out-of-bounds diagnostic, not a tool error:\n{diagnostic}"
    );
    Ok(())
}

fn fuzz_run(root: &Path, directory: &str, target: &str, arguments: &[&str]) -> Command {
    let mut command = Tool::CargoNightly.command(root);
    command.args(["fuzz", "run", "--fuzz-dir", directory]);
    if arguments == CORPUS_REPLAY {
        command.args(["--target", REPLAY_TARGET]);
    }
    command
        .arg(target)
        .arg(Path::new(directory).join("corpus").join(target))
        .arg("--")
        .args(arguments);
    command
}

#[derive(Deserialize)]
struct FuzzWorkspace {
    #[serde(default)]
    bin: Vec<FuzzBinary>,
}

#[derive(Deserialize, Eq, Ord, PartialEq, PartialOrd)]
struct FuzzBinary {
    name: String,
    path: String,
}

fn fuzz_target_names(root: &Path, directory: &str) -> Result<Vec<String>> {
    let manifest = root.join(directory).join("Cargo.toml");
    ensure!(
        fs::is_file(&manifest)?,
        "missing fuzz workspace manifest {}",
        portable(&manifest)
    );
    let workspace = root.join(directory);
    let mut targets = Vec::new();
    for path in fs::files_with_suffix(&workspace.join("fuzz_targets"), ".rs")? {
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .context("a fuzz target has a UTF-8 name")?;
        targets.push(FuzzBinary {
            name: stem.to_owned(),
            path: portable(path.strip_prefix(&workspace)?),
        });
    }
    ensure!(!targets.is_empty(), "the fuzz workspace defines no target");
    let mut declared: FuzzWorkspace = toml::from_str(&fs::read_to_string(&manifest)?)
        .with_context(|| format!("parse {}", portable(&manifest)))?;
    targets.sort_unstable();
    declared.bin.sort_unstable();
    ensure!(
        targets == declared.bin,
        "{} must match the fuzz target sources by name and path",
        portable(&manifest)
    );
    Ok(targets.into_iter().map(|target| target.name).collect())
}

fn fuzz_targets(root: &Path, directory: &str) -> Result<Vec<String>> {
    let targets = fuzz_target_names(root, directory)?;
    for target in &targets {
        let corpus = root.join(directory).join("corpus").join(target);
        ensure!(
            !fs::files_with_suffix(&corpus, "")?.is_empty(),
            "the fuzz target {target} has no corpus file under {}",
            portable(&corpus)
        );
    }
    Ok(targets)
}

fn verify_fuzz(root: &Path) -> Result<()> {
    tool::require_version(
        Tool::Cargo.command(root).arg("fuzz"),
        "cargo-fuzz",
        FUZZ_VERSION,
    )?;
    for target in fuzz_targets(root, FUZZ)? {
        tool::succeed(
            &mut fuzz_run(root, FUZZ, &target, CORPUS_REPLAY),
            "cargo fuzz run",
        )?;
    }
    let refused = tool::output(
        &mut fuzz_run(root, FUZZ_FIXTURE, FUZZ_FIXTURE_TARGET, CORPUS_REPLAY),
        "cargo fuzz run on the fixture",
    )?;
    let diagnostic = format!(
        "{}{}",
        String::from_utf8_lossy(&refused.stdout),
        String::from_utf8_lossy(&refused.stderr)
    );
    ensure!(
        !refused.status.success()
            && diagnostic.contains("the fixture input reached the target")
            && diagnostic.contains("panicked at"),
        "the fuzz fixture needs its corpus-triggered panic, not a tool error:\n{diagnostic}"
    );
    Ok(())
}

/// The counts a mutation campaign reports, and the mutants behind the counts that matter.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Outcomes {
    pub total_mutants: u64,
    pub missed: u64,
    pub caught: u64,
    pub timeout: u64,
    pub unviable: u64,
    /// Every run of the campaign, including the baseline, under the key cargo-mutants writes.
    #[serde(rename = "outcomes")]
    pub runs: Vec<Run>,
}

/// One run of the campaign and how it ended.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Run {
    pub scenario: Scenario,
    pub summary: String,
}

/// What a campaign ran: the unmutated baseline or one mutant.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub enum Scenario {
    Baseline,
    Mutant(Mutant),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Mutant {
    pub name: String,
}

const TIMEOUT_SUMMARY: &str = "Timeout";
const MISSED_SUMMARY: &str = "MissedMutant";
const MISSED_EXIT: i32 = 2;

impl Outcomes {
    fn finished(bytes: &[u8], exit: i32) -> Result<Self> {
        #[derive(Deserialize)]
        struct Report {
            cargo_mutants_version: String,
            end_time: String,
            success: u64,
            #[serde(flatten)]
            counts: Outcomes,
        }

        let report: Report =
            serde_json::from_slice(bytes).context("parse the mutation outcomes")?;
        ensure!(
            report.cargo_mutants_version == MUTANTS_VERSION
                && !report.end_time.trim().is_empty()
                && report.success == 0,
            "expected a finished test run from cargo-mutants {MUTANTS_VERSION}"
        );
        let counts = report.counts;
        ensure!(
            counts.timeout == 0,
            "mutants timed out: {:?}",
            counts.named(TIMEOUT_SUMMARY)
        );
        let expected = if counts.missed > 0 { MISSED_EXIT } else { 0 };
        ensure!(
            exit == expected,
            "cargo-mutants exited with {exit} but its results require {expected}"
        );
        Ok(counts)
    }

    fn account_for(&self, selected: &[Mutant]) -> Result<()> {
        let mut pending = std::collections::BTreeSet::new();
        for mutant in selected {
            ensure!(
                !mutant.name.is_empty() && pending.insert(&mutant.name),
                "missing or duplicate mutant name: {}",
                mutant.name
            );
        }
        ensure!(
            !pending.is_empty() && self.total_mutants == u64::try_from(pending.len())?,
            "the mutation count differs from the selection or the selection is empty"
        );
        let Some((baseline, runs)) = self.runs.split_first() else {
            bail!("missing mutation baseline");
        };
        ensure!(
            baseline.scenario == Scenario::Baseline && baseline.summary == "Success",
            "the mutation baseline did not pass"
        );
        for run in runs {
            let Scenario::Mutant(mutant) = &run.scenario else {
                bail!("duplicate mutation baseline");
            };
            ensure!(
                pending.remove(&mutant.name),
                "unexpected or repeated mutant: {}",
                mutant.name
            );
            ensure!(
                matches!(
                    run.summary.as_str(),
                    "CaughtMutant" | MISSED_SUMMARY | TIMEOUT_SUMMARY | "Unviable"
                ),
                "unknown mutation outcome: {}",
                run.summary
            );
        }
        ensure!(pending.is_empty(), "missing mutation outcomes: {pending:?}");
        for (summary, count) in [
            ("CaughtMutant", self.caught),
            (MISSED_SUMMARY, self.missed),
            (TIMEOUT_SUMMARY, self.timeout),
            ("Unviable", self.unviable),
        ] {
            let observed = runs.iter().filter(|run| run.summary == summary).count();
            ensure!(u64::try_from(observed)? == count, "wrong {summary} count");
        }
        Ok(())
    }

    /// The names of the mutants whose outcome is `summary`.
    #[must_use]
    pub fn named(&self, summary: &str) -> Vec<String> {
        self.runs
            .iter()
            .filter(|run| run.summary == summary)
            .filter_map(|run| match &run.scenario {
                Scenario::Mutant(mutant) => Some(mutant.name.clone()),
                Scenario::Baseline => None,
            })
            .collect()
    }
}

/// Each worker builds in a separate copy of the workspace and needs its own test executable.
fn select(command: &mut Command, root: &Path, package: Option<(&str, bool)>) {
    command.env_remove("CARGO_TARGET_DIR");
    if let Some((name, changed)) = package {
        command.args(["--package", name, "--test-package", name]);
        if changed {
            command.arg("--in-diff").arg(format!(
                "{}/{}",
                crate::quint::OUTPUT,
                crate::mutation::PATCH
            ));
        }
    } else {
        command
            .arg("--manifest-path")
            .arg(root.join(MUTANTS_FIXTURE).join("Cargo.toml"));
    }
}

fn campaign(root: &Path, package: Option<(&str, bool)>, output: &Path) -> Result<Outcomes> {
    fs::remove_dir_all(output)?;
    fs::create_dir_all(output)?;
    let mut command = Tool::Cargo.command(root);
    command.env("RUST_TEST_THREADS", MUTANT_TEST_THREADS);
    command.args(["mutants", "--no-shuffle", "--jobs", MUTANT_JOBS]);
    select(&mut command, root, package);
    command.arg("--output").arg(output);
    let exit = tool::exit_code(&mut command, "cargo mutants")?;
    let reports = output.join("mutants.out");
    let listed: Vec<Mutant> = serde_json::from_slice(&fs::read(&reports.join("mutants.json"))?)
        .context("parse the selected mutants")?;
    let outcomes = Outcomes::finished(&fs::read(&reports.join("outcomes.json"))?, exit)?;
    outcomes.account_for(&listed)?;
    Ok(outcomes)
}

impl Outcomes {
    /// A campaign that found nothing to mutate, which writes no outcomes.
    pub const NONE: Self = Self {
        total_mutants: 0,
        missed: 0,
        caught: 0,
        timeout: 0,
        unviable: 0,
        runs: Vec::new(),
    };
}

/// Whether a count stays within its ceiling.
#[must_use]
pub const fn within(count: u64, ceiling: u64) -> bool {
    count <= ceiling
}

fn campaign_summary(package: &str, outcomes: &Outcomes) -> String {
    format!(
        "{package}: {} selected, {} caught, {} missed, {} timed out, {} unviable",
        outcomes.total_mutants,
        outcomes.caught,
        outcomes.missed,
        outcomes.timeout,
        outcomes.unviable
    )
}

/// What a campaign over `package` leaves to fix, with its counts when anything does.
fn package_findings(package: &str, outcomes: &Outcomes) -> Vec<String> {
    let mut findings = Vec::new();
    if outcomes.total_mutants <= outcomes.unviable {
        findings.push(format!("{package}: no viable mutants reached the tests"));
    }
    if !within(outcomes.missed, MISSED_CEILING) {
        findings.extend(
            outcomes.named(MISSED_SUMMARY).iter().map(|mutant| {
                format!("{package}: `{mutant}` survived; add the test that detects it")
            }),
        );
    }
    if !within(outcomes.timeout, TIMEOUT_CEILING) {
        findings.extend(outcomes.named(TIMEOUT_SUMMARY).iter().map(|mutant| {
            format!(
                "{package}: `{mutant}` ran past the timeout; make the loop it changes end by construction"
            )
        }));
    }
    if !findings.is_empty() {
        findings.push(campaign_summary(package, outcomes));
    }
    findings
}

fn verify_mutants(root: &Path, packages: &[&str], changed: bool) -> Result<()> {
    tool::require_version(
        Tool::Cargo.command(root).arg("mutants"),
        "cargo-mutants",
        MUTANTS_VERSION,
    )?;
    let mut findings = Vec::new();
    for &package in packages {
        let outcomes = campaign(
            root,
            Some((package, changed)),
            &root.join(MUTANTS_OUTPUT).join(package),
        )?;
        let package_results = package_findings(package, &outcomes);
        if package_results.is_empty() {
            eprintln!("{}", campaign_summary(package, &outcomes));
        }
        findings.extend(package_results);
    }
    let fixture = campaign(root, None, &root.join(FIXTURE_OUTPUT).join("mutants"))?;
    ensure!(
        fixture.missed >= 1,
        crate::worker::refusal("the negative fixture left no missed mutant".into())
    );
    ensure!(
        findings.is_empty(),
        crate::worker::refusal(format!(
            "mutation failures in {MUTANTS_OUTPUT}:\n{}",
            findings.join("\n")
        ))
    );
    Ok(())
}

fn verify_native(root: &Path, step: Step, packages: &[&str], changed: bool) -> Result<()> {
    containers::require_worker()?;
    match step {
        Step::Kani => verify_kani(root)?,
        Step::Quint => bail!("Quint runs through the campaign controller"),
        Step::Miri => verify_miri(root)?,
        Step::Fuzz => verify_fuzz(root)?,
        Step::Mutants => verify_mutants(root, packages, changed)?,
    }
    Ok(())
}

fn check_all(steps: &[Step], mut verify: impl FnMut(Step) -> Result<()>) -> Result<()> {
    use crate::worker::Verdict;
    let mut failures = Vec::new();
    for &step in steps {
        let name = step.name();
        match Verdict::from(verify(step)) {
            Verdict::Held => {}
            Verdict::Refused(error) => failures.push(format!("{name} refused: {error:#}")),
            Verdict::Incomplete(error) => {
                failures.push(format!("{name} incomplete: {error:#}"));
                break;
            }
        }
    }
    ensure!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

/// Runs selected verifiers serially, stopping when evidence is incomplete.
///
/// # Errors
///
/// Returns an error naming each failed verifier.
pub fn run(root: &Path, options: &Options) -> Result<()> {
    let plan = options.selection(root)?;
    eprintln!("{}", serde_json::to_string_pretty(&plan)?);
    if options.plan {
        return Ok(());
    }
    let campaign = Campaign::open(root)?;
    let result = check_all(&options.selected(), |step| {
        eprintln!("proofs: {}", step.name());
        campaign.prepare(step);
        let verified = match step {
            Step::Quint => crate::quint::verify(root, &campaign),
            Step::Kani | Step::Miri | Step::Fuzz | Step::Mutants => {
                containers::rust_worker(&campaign, &plan.worker_words(step), plan.patch.as_deref())
            }
        };
        ensure!(
            containers::source_digest(root)? == plan.inputs,
            "verification inputs changed during the campaign"
        );
        verified
    });
    containers::finish(result, campaign.close())
}

/// The internal entry point accepts only a worker whose kernel limits were checked.
///
/// # Errors
///
/// Reports a refused proof or an unbounded execution environment.
pub fn worker(root: &Path, step: &str, packages: &[&str]) -> Result<()> {
    let step = Step::named(step).context("unknown proof worker")?;
    let (packages, changed) = if let ["--in-diff", rest @ ..] = packages {
        ensure!(step == Step::Mutants, "only mutation checks accept a patch");
        (rest, true)
    } else {
        (packages, false)
    };
    ensure!(
        packages.is_empty() == (step != Step::Mutants),
        "only the mutation worker requires packages"
    );
    let mut names = std::collections::BTreeSet::new();
    for package in packages {
        ensure!(
            MUTANT_PACKAGES.contains(package) && names.insert(package),
            "unknown or repeated mutation package: {package}"
        );
    }
    verify_native(root, step, packages, changed)
}

/// Fuzzes one product target beyond its corpus for `runs` runs with a fixed seed.
///
/// # Errors
///
/// Returns an error when the target is unknown, the count is not a number, or the run finds a crash.
pub fn fuzz(root: &Path, target: &str, runs: &str) -> Result<()> {
    let campaign = Campaign::open(root)?;
    campaign.prepare(Step::Fuzz);
    let result = containers::rust_worker(&campaign, &["fuzz-worker", target, runs], None);
    containers::finish(result, campaign.close())
}

/// The bounded fuzz worker, with the same fixed run count and seed on each machine.
///
/// # Errors
///
/// Reports invalid arguments, missing limits, or a discovered crash.
pub fn fuzz_worker(root: &Path, target: &str, runs: &str) -> Result<()> {
    containers::require_worker()?;
    let runs: u64 = runs.parse().context("the run count is a whole number")?;
    ensure!(
        fuzz_target_names(root, FUZZ)?
            .iter()
            .any(|known| known == target),
        "{target} is not a target of the fuzz workspace"
    );
    tool::succeed(
        &mut fuzz_run(root, FUZZ, target, &[&format!("-runs={runs}"), "-seed=1"]),
        "cargo fuzz run",
    )
}

/// Where a scratch path for proof outputs lives, for tests and callers that keep diagnostics.
#[must_use]
pub fn scratch(root: &Path) -> PathBuf {
    root.join(FIXTURE_OUTPUT)
}

#[cfg(test)]
mod tests {
    use super::{
        Harness, Harnesses, KaniReport, MISSED_SUMMARY, Manifest, Options, Outcomes, Step,
        TIMEOUT_SUMMARY, check_negative, check_positive, declaration_findings,
    };

    fn complete_campaign() -> Outcomes {
        serde_json::from_str(
            r#"{"total_mutants":4,"missed":1,"caught":1,"timeout":1,"unviable":1,"outcomes":[
                {"scenario":"Baseline","summary":"Success"},
                {"scenario":{"Mutant":{"name":"b"}},"summary":"CaughtMutant"},
                {"scenario":{"Mutant":{"name":"a"}},"summary":"MissedMutant"},
                {"scenario":{"Mutant":{"name":"c"}},"summary":"Timeout"},
                {"scenario":{"Mutant":{"name":"d"}},"summary":"Unviable"}
            ]}"#,
        )
        .unwrap()
    }

    #[test]
    fn corpus_replays_compile_for_the_worker_and_stop_after_the_committed_inputs() {
        let root = crate::root().unwrap();
        let nightly = format!("+{}", crate::tool::NIGHTLY);
        for (directory, target) in [
            (super::FUZZ, "deck_scanner"),
            (super::FUZZ_FIXTURE, super::FUZZ_FIXTURE_TARGET),
        ] {
            let command = super::fuzz_run(&root, directory, target, &["-runs=0"]);
            let corpus = std::path::Path::new(directory).join("corpus").join(target);
            assert_eq!(
                command.get_args().collect::<Vec<_>>(),
                [
                    nightly.as_str(),
                    "fuzz",
                    "run",
                    "--fuzz-dir",
                    directory,
                    "--target",
                    "x86_64-unknown-linux-gnu",
                    target,
                    corpus.to_str().unwrap(),
                    "--",
                    "-runs=0",
                ]
            );
        }
    }

    #[test]
    fn the_fuzz_check_requires_product_targets_and_corpus_files() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join(super::FUZZ);
        let inputs = || super::fuzz_targets(root.path(), super::FUZZ);
        assert!(matches!(inputs(), Err(error) if error.to_string().contains("Cargo.toml")));
        let manifest = br#"[[bin]]
name = "sample"
path = "fuzz_targets/sample.rs"
"#;
        crate::fs::write(&directory.join("Cargo.toml"), manifest).unwrap();
        assert!(matches!(inputs(), Err(error) if error.to_string().contains("no target")));
        crate::fs::write(&directory.join("fuzz_targets/sample.rs"), b"").unwrap();
        let corpus = directory.join("corpus/sample");
        crate::fs::create_dir_all(&corpus.join("empty")).unwrap();
        assert!(matches!(inputs(), Err(error) if error.to_string().contains("sample")));
        crate::fs::write(&corpus.join("input"), b"example").unwrap();
        assert_eq!(inputs().unwrap(), ["sample"]);
        let actual = crate::root().unwrap();
        super::fuzz_targets(&actual, super::FUZZ).unwrap();
    }

    #[test]
    fn every_fuzz_binary_needs_its_source_and_name() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join(super::FUZZ);
        crate::fs::write(&directory.join("fuzz_targets/sample.rs"), b"").unwrap();
        let binary = "[[bin]]\nname = \"sample\"\npath = \"fuzz_targets/sample.rs\"\n";
        for manifest in [
            String::new(),
            binary.replace("sample.rs", "missing.rs"),
            binary.replacen("sample", "other", 1),
            binary.repeat(2),
        ] {
            crate::fs::write(&directory.join("Cargo.toml"), manifest.as_bytes()).unwrap();
            let names = super::fuzz_target_names(root.path(), super::FUZZ);
            assert!(matches!(names, Err(error) if error.to_string().contains("target sources")));
        }
    }

    #[test]
    fn only_a_finished_mutation_report_explains_the_exit_code() {
        use serde_json::json;
        let mut report = json!({
            "cargo_mutants_version": super::MUTANTS_VERSION,
            "end_time": "2026-12-26T12:00:00Z",
            "total_mutants": 1, "missed": 0, "caught": 1, "timeout": 0,
            "unviable": 0, "success": 0,
            "outcomes": [
                {"scenario": "Baseline", "summary": "Success"},
                {"scenario": {"Mutant": {"name": "a"}}, "summary": "CaughtMutant"}
            ]
        });
        let accepts = |data: &serde_json::Value, code| {
            Outcomes::finished(&serde_json::to_vec(data).unwrap(), code).is_ok()
        };
        for code in -1..=255 {
            assert_eq!(accepts(&report, code), code == 0);
        }
        for (field, value) in [
            ("end_time", json!(null)),
            ("end_time", json!("")),
            ("success", json!(1)),
            ("cargo_mutants_version", json!("unknown")),
            ("outcomes", json!(null)),
        ] {
            let mut bad = report.clone();
            bad[field] = value;
            assert!(!accepts(&bad, 0));
        }
        report["caught"] = json!(0);
        report["missed"] = json!(1);
        report["outcomes"][1]["summary"] = json!(MISSED_SUMMARY);
        for code in -1..=255 {
            assert_eq!(accepts(&report, code), code == 2);
        }
        report["timeout"] = json!(1);
        for code in -1..=255 {
            assert!(!accepts(&report, code));
        }
    }

    #[test]
    fn a_completed_campaign_accounts_for_the_whole_selection() {
        let selected = ["a", "b", "c", "d"].map(|name| super::Mutant { name: name.into() });
        let complete = complete_campaign();
        complete.account_for(&selected).unwrap();
        assert!(complete.account_for(&[]).is_err());
        assert!(complete.account_for(&selected[..3]).is_err());
        let mut duplicate = selected.clone();
        duplicate[0] = duplicate[1].clone();
        assert!(complete.account_for(&duplicate).is_err());
        for index in 0..complete.runs.len() {
            let mut partial = complete.clone();
            partial.runs.remove(index);
            assert!(partial.account_for(&selected).is_err());
            let mut repeated = complete.clone();
            repeated.runs.push(repeated.runs[index].clone());
            assert!(repeated.account_for(&selected).is_err());
            let mut failed = complete.clone();
            failed.runs[index].summary = "Failure".into();
            assert!(failed.account_for(&selected).is_err());
        }
        let mut other = complete.clone();
        other.runs[2].scenario = other.runs[1].scenario.clone();
        assert!(other.account_for(&selected).is_err());
        let mut wrong = complete.clone();
        wrong.runs[1].summary = MISSED_SUMMARY.into();
        assert!(wrong.account_for(&selected).is_err());
        wrong = complete;
        wrong.total_mutants = u64::MAX;
        assert!(wrong.account_for(&selected).is_err());
    }

    #[test]
    fn a_package_must_exercise_viable_mutants() {
        let mut results = complete_campaign();
        let findings = |outcomes: &Outcomes| super::package_findings("sivi-core", outcomes);
        let report = findings(&results);
        assert!(report.iter().any(|line| line.contains("1 unviable")));
        assert!(report.iter().any(|line| line.contains("`a` survived")));
        assert!(report.iter().any(|line| line.contains("`c`")));
        results
            .runs
            .retain(|run| !matches!(run.summary.as_str(), MISSED_SUMMARY | TIMEOUT_SUMMARY));
        results.missed = 0;
        results.timeout = 0;
        results.total_mutants = 2;
        assert_eq!(findings(&results), Vec::<String>::new());
        results.runs.retain(|run| run.summary != "CaughtMutant");
        results.caught = 0;
        results.total_mutants = 1;
        assert!(
            findings(&results)
                .iter()
                .any(|line| line.contains("no viable"))
        );
    }

    #[test]
    fn the_outcomes_name_the_mutants_behind_each_count() {
        let outcomes: Outcomes = serde_json::from_str(
            r#"{"total_mutants":3,"missed":1,"caught":1,"timeout":1,"unviable":0,"outcomes":[
                {"scenario":"Baseline","summary":"Success"},
                {"scenario":{"Mutant":{"name":"a.rs:1:1: replace < with <= in fit","file":"a.rs"}},"summary":"MissedMutant"},
                {"scenario":{"Mutant":{"name":"a.rs:2:1: replace && with || in walk","file":"a.rs"}},"summary":"Timeout"},
                {"scenario":{"Mutant":{"name":"a.rs:3:1: replace == with != in fit","file":"a.rs"}},"summary":"CaughtMutant"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            outcomes.named(MISSED_SUMMARY),
            vec!["a.rs:1:1: replace < with <= in fit".to_owned()]
        );
        assert_eq!(
            outcomes.named(TIMEOUT_SUMMARY),
            vec!["a.rs:2:1: replace && with || in walk".to_owned()]
        );
        assert_eq!(Outcomes::NONE.named(MISSED_SUMMARY), Vec::<String>::new());
    }

    fn harness(name: &str) -> Harness {
        Harness {
            name: name.to_owned(),
            covers: 1,
            contract: "fixture".to_owned(),
            input_domain: "fixture".to_owned(),
            bound: "fixture".to_owned(),
        }
    }

    fn positive() -> KaniReport {
        serde_json::from_str(r#"{"metadata":{"kani_version":"0.68.0"},"property_details":[{"harness_id":"contract","property_details":{"failed":0,"undetermined":0,"solver_error":0,"satisfied":1,"unsatisfiable":0}}],"verification_results":{"summary":{"total_harnesses":1,"executed":1,"status":"completed","successful":1,"failed":0},"results":[{"harness_id":"contract","status":"Success","checks":[{"status":"Success","description":"contract assertion","category":"assertion"}]}]}}"#).unwrap()
    }

    fn negative() -> KaniReport {
        serde_json::from_str(r#"{"metadata":{"kani_version":"0.68.0"},"property_details":[{"harness_id":"rejects_x","property_details":{"failed":1,"undetermined":0,"solver_error":0,"satisfied":0,"unsatisfiable":0}}],"verification_results":{"summary":{"total_harnesses":1,"executed":1,"status":"completed","successful":0,"failed":1},"results":[{"harness_id":"rejects_x","status":"Failure","checks":[{"status":"Failure","description":"NEGATIVE_X_CONTROL","category":"assertion"}]}]}}"#).unwrap()
    }

    #[test]
    fn every_obligation_names_an_active_worker() {
        let manifest = include_str!("../../verification/obligations.toml")
            .parse::<toml::Table>()
            .unwrap();
        let entries = manifest.get("obligation").unwrap().as_array().unwrap();
        assert_ne!(entries.len(), 0);
        for entry in entries {
            let verifier = entry.get("verifier").unwrap().as_str().unwrap();
            assert!(Step::named(verifier).is_some());
        }
    }

    #[test]
    fn dedicated_images_and_artifacts_name_active_verifiers() {
        let recipes = crate::root().unwrap().join("xtask/proofs");
        assert!(crate::fs::is_file(&recipes.join("quint/Dockerfile")).unwrap());
        for directory in crate::fs::entries(&recipes).unwrap() {
            if !crate::fs::is_directory(&directory).unwrap() || directory.ends_with("rust") {
                continue;
            }
            if crate::fs::is_file(&directory.join("Dockerfile")).unwrap() {
                let name = directory.file_name().unwrap().to_str().unwrap();
                assert!(Step::named(name).is_some());
            }
        }
        let workflow = include_str!("../../.github/workflows/release-check.yml");
        assert!(workflow.contains("target/proofs/containers/"));
        assert!(workflow.contains("target/proofs/container-build/*.log"));
        for report in ["mutants.json", "outcomes.json"] {
            let path = format!("target/proofs/jobs/**/mutants.out/{report}");
            assert!(workflow.lines().any(|line| line.trim() == path));
        }
        assert!(!workflow.contains("target/proofs/receipts/"));
        for line in workflow.lines() {
            let Some(path) = line.trim().strip_prefix("target/proofs/jobs/") else {
                continue;
            };
            if let Some((name, _)) = path.split_once("-*/") {
                assert!(Step::named(name).is_some());
            }
        }
    }

    #[test]
    fn only_a_mutation_job_can_apply_either_filter() {
        let workflow = include_str!("../../.github/workflows/release-check.yml");
        let (jobs, gate) = workflow.split_once("\n  release-success:").unwrap();
        let (linux, native) = jobs.split_once("\n  test:").unwrap();
        let (fast, workers) = linux.split_once("\n  proofs:").unwrap();
        let (proofs, boundary) = workers.split_once("\n  self-check:").unwrap();
        let unfiltered = "inputs.package == '' && inputs.base == ''";
        let candidate = format!("if: inputs.verifier == '' && {unfiltered}");
        assert!(fast.contains(&candidate));
        assert!(fast.contains("inputs.package }}-${{ inputs.base }}"));
        assert!(native.contains(&candidate));
        assert!(boundary.contains(&format!(") && {unfiltered}")));
        for required in [
            &format!("inputs.verifier == 'mutants' || ({unfiltered})"),
            "fetch-depth: ${{ inputs.base != '' && '0' || '1' }}",
            r#"filters+=(--package "$PACKAGE")"#,
            r#"filters+=(--base "$BASE")"#,
            r#"cargo xtask proofs --only "$VERIFIER" "${filters[@]}""#,
        ] {
            assert!(proofs.contains(required), "{required}");
        }
        for input in ["package", "base"] {
            assert!(fast.contains(&format!("\n      {input}:\n")));
            let env = format!("{}: ${{{{ inputs.{input} }}}}", input.to_ascii_uppercase());
            assert!(proofs.contains(&env));
            assert!(gate.contains(&env));
        }
        assert!(gate.contains(r#"test -z "$VERIFIER" && test -z "$PACKAGE" && test -z "$BASE""#));
    }

    #[test]
    fn a_focused_dispatch_selects_one_verifier_and_never_qualifies_a_release() {
        let workflow = include_str!("../../.github/workflows/release-check.yml");
        let (jobs, gate) = workflow.split_once("\n  release-success:").unwrap();
        let (linux, native) = jobs.split_once("\n  test:").unwrap();
        assert!(gate.contains("needs: [gate, proofs, self-check, test]"));
        let (fast, workers) = linux.split_once("\n  proofs:").unwrap();
        let (proofs, boundary) = workers.split_once("\n  self-check:").unwrap();
        assert!(fast.contains("if: inputs.verifier == ''"));
        assert!(fast.contains("cargo xtask check"));
        assert!(fast.contains("cargo xtask advisories"));
        let all = serde_json::to_string(&Step::ALL.map(Step::name)).unwrap();
        for required in [
            "if: inputs.verifier != 'self-check'",
            "fail-fast: false",
            &format!("|| '{all}'"),
            "format('[{0}]', toJSON(inputs.verifier))",
            "VERIFIER: ${{ matrix.verifier }}",
            r#"cargo xtask proofs --only "$VERIFIER""#,
            "name: proof-${{ matrix.verifier }}",
        ] {
            assert!(proofs.contains(required), "{required}");
        }
        assert!(boundary.contains("inputs.verifier == '' || inputs.verifier == 'self-check'"));
        assert!(boundary.contains("cargo xtask proofs --self-check"));
        assert!(include_str!("../../justfile").contains("cargo xtask proofs --self-check"));
        assert!(native.contains("if: inputs.verifier == ''"));
        assert!(gate.contains("all(. == \"success\")"));
        assert!(gate.contains("VERIFIER: ${{ inputs.verifier }}"));
        assert!(gate.contains(r#"test -z "$VERIFIER""#));
        for selection in ["", " ", "--plan", "quint --ci", "quint,miri"] {
            assert_eq!(Options::from_words(&["--only", selection]), None);
        }
    }

    #[test]
    fn proofs_require_an_explicit_verifier_for_a_focused_run() {
        assert_eq!(Options::from_words(&["--affected", "HEAD"]), None);
        assert_eq!(Options::default().selected(), Step::ALL);
        for step in Step::ALL {
            let plan = Options::from_words(&["--only", step.name(), "--plan"]).unwrap();
            assert!(plan.plan);
            assert_eq!(plan.selected(), [step]);
        }
    }

    #[test]
    fn refusals_accumulate_but_incomplete_results_stop_the_campaign() {
        let mut ran = Vec::new();
        let steps = [Step::Quint, Step::Kani, Step::Fuzz, Step::Miri];
        let error = super::check_all(&steps, |step| {
            ran.push(step);
            if matches!(step, Step::Quint | Step::Fuzz) {
                Err(crate::worker::refusal("property".into()))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(ran, steps);
        let all = format!("{error:#}");
        assert!(all.contains("quint") && all.contains("fuzz"));
        ran.clear();
        let incomplete = super::check_all(&steps, |step| {
            ran.push(step);
            if step == Step::Quint {
                Err(crate::worker::refusal("property".into()))
            } else if step == Step::Kani {
                Err(anyhow::anyhow!("engine offline"))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(ran, [Step::Quint, Step::Kani]);
        let stopped = format!("{incomplete:#}");
        assert!(stopped.contains("quint") && stopped.contains("engine offline"));
        super::check_all(&steps, |_| Ok(())).unwrap();
    }

    #[test]
    fn the_plan_gives_each_verifier_a_budget_after_preparation() {
        const OBSERVED_MUTATION_SECONDS: u64 = 31 * 60 + 43;
        let root = crate::root().unwrap();
        let plan =
            |options: Options| serde_json::to_value(options.selection(&root).unwrap()).unwrap();
        let full = plan(Options::default());
        assert!(full["preparation_seconds"].as_u64().is_some_and(|s| s > 0));
        let limits = full["verifier_seconds"].as_object().unwrap();
        assert_eq!(limits.len(), Step::ALL.len());
        for step in Step::ALL {
            assert!(limits[step.name()].as_u64().is_some_and(|s| s > 0));
        }
        let focused = plan(Options::from_words(&["--only", "mutants"]).unwrap());
        assert_eq!(focused["verifier_seconds"].as_object().unwrap().len(), 1);
        assert_eq!(focused["verifier_seconds"]["mutants"], limits["mutants"]);
        assert!(limits["mutants"].as_u64().unwrap() > OBSERVED_MUTATION_SECONDS);
    }

    #[test]
    fn miri_checks_the_parsers_and_runs_the_fixture_on_its_own() {
        use std::path::Path;

        let root = crate::root().unwrap();
        let nightly = format!("+{}", crate::tool::NIGHTLY);
        let arguments = |manifest| {
            super::miri_command(&root, manifest, Path::new("scratch"))
                .get_args()
                .map(|word| word.to_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            arguments(None),
            [
                nightly.as_str(),
                "miri",
                "nextest",
                "run",
                "--locked",
                "--profile",
                "miri",
                "--package",
                "sivi-markdown",
                "--package",
                "sivi-theme",
                "--target-dir",
                "scratch"
            ]
        );
        assert_eq!(
            arguments(Some(Path::new("probe"))),
            [
                nightly.as_str(),
                "miri",
                "nextest",
                "run",
                "--locked",
                "--manifest-path",
                "probe",
                "--target-dir",
                "scratch"
            ]
        );
    }

    #[test]
    fn each_mutation_worker_builds_in_its_own_workspace() {
        let root = crate::root().unwrap();
        let package = "sivi-core";
        for selection in [None, Some((package, false)), Some((package, true))] {
            let mut command = crate::tool::Tool::Cargo.command(&root);
            command.env("CARGO_TARGET_DIR", "/out/build");
            super::select(&mut command, &root, selection);
            let target = command
                .get_envs()
                .find(|(name, _)| *name == "CARGO_TARGET_DIR")
                .map(|(_, value)| value);
            assert_eq!(target, Some(None));
        }
    }

    #[test]
    fn the_mutation_fixture_always_runs_without_filters() {
        let root = crate::root().unwrap();
        let args = |selection| {
            let mut command = crate::tool::Tool::Cargo.command(&root);
            super::select(&mut command, &root, selection);
            command
                .get_args()
                .map(|word| word.to_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let name = "sivi-theme";
        assert_eq!(
            args(Some((name, true))),
            [
                "--package",
                name,
                "--test-package",
                name,
                "--in-diff",
                "/out/mutation.diff"
            ]
        );
        assert_eq!(
            args(Some((name, false))),
            ["--package", name, "--test-package", name]
        );
        let fixture = root.join("xtask/proofs/mutants-fixture/Cargo.toml");
        assert_eq!(args(None), ["--manifest-path", fixture.to_str().unwrap()]);
    }

    #[test]
    fn the_plan_checks_the_base_before_starting_a_worker() {
        use crate::{fs, tool};

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let file = root.join("crates/sivi-core/src/lib.rs");
        fs::write(&file, b"fn before() {}\n").unwrap();
        let git = |args: &[&str]| {
            let mut command = tool::repository(root);
            for role in ["AUTHOR", "COMMITTER"] {
                command.env(format!("GIT_{role}_NAME"), "fixture");
                command.env(format!("GIT_{role}_EMAIL"), "fixture@localhost");
            }
            tool::capture(command.args(args), "git")
                .unwrap()
                .trim()
                .to_owned()
        };
        git(&["init", "--quiet"]);
        git(&["add", "."]);
        let tree = git(&["write-tree"]);
        let base = git(&["commit-tree", &tree, "-m", "test"]);
        let args = ["--only", "mutants", "--base", &base];
        let mut options = Options::from_words(&args).unwrap();
        let error = options.selection(root).err().map(|e| e.to_string());
        assert_eq!(error.as_deref(), Some("no selected Rust changes"));
        fs::write(&file, b"fn changed() {}\n").unwrap();
        let plan = options.selection(root).unwrap();
        let json = serde_json::to_value(&plan).unwrap();
        assert_eq!(json["base"], base);
        assert_eq!(json["packages"], serde_json::json!(["sivi-core"]));
        assert_eq!(
            plan.worker_words(Step::Mutants),
            ["proof-worker", "mutants", "--in-diff", "sivi-core"]
        );
        options.package = Some("sivi-theme");
        options.selection(root).unwrap_err();
        options.package = None;
        options.base = Some(tree);
        options.selection(root).unwrap_err();
        options.base = Some("0".repeat(base.len()));
        options.selection(root).unwrap_err();
        options.base = Some(base);
        fs::write(&file.with_file_name("extra.rs"), b"").unwrap();
        options.selection(root).unwrap_err();
    }

    #[test]
    fn the_package_selection_reaches_only_the_mutation_worker() {
        let root = crate::root().unwrap();
        let words = ["--only", "mutants", "--package", "sivi-theme", "--plan"];
        let plan = Options::from_words(&words)
            .unwrap()
            .selection(&root)
            .unwrap();
        let json = serde_json::to_value(&plan).unwrap();
        assert_eq!(json["packages"], serde_json::json!(["sivi-theme"]));
        assert_eq!(
            plan.worker_words(Step::Mutants),
            ["proof-worker", "mutants", "sivi-theme"]
        );
        let full = Options::default().selection(&root).unwrap();
        assert_eq!(
            full.worker_words(Step::Mutants),
            [
                "proof-worker",
                "mutants",
                "sivi-core",
                "sivi-markdown",
                "sivi-theme"
            ]
        );
        for step in Step::ALL {
            if step != Step::Mutants {
                assert_eq!(full.worker_words(step), ["proof-worker", step.name()]);
            }
        }
    }

    #[test]
    fn only_a_focused_mutation_run_accepts_filters() {
        let commit = "0123456789abcdef0123456789abcdef01234567";
        for package in ["sivi-core", "sivi-markdown", "sivi-theme"] {
            for args in [
                vec!["--package", package],
                vec!["--base", commit],
                vec!["--package", package, "--base", commit],
            ] {
                assert_eq!(Options::from_words(&args), None);
                let mut invalid = vec!["--only", "quint"];
                invalid.extend(&args);
                assert_eq!(Options::from_words(&invalid), None);
                let mut valid = vec!["--only", "mutants"];
                valid.extend(&args);
                assert!(
                    Options::from_words(&valid)
                        .is_some_and(|options| options.selected() == [Step::Mutants])
                );
                valid.extend(args);
                assert_eq!(Options::from_words(&valid), None);
            }
        }
        for (flag, value) in [
            ("--package", "sivi"),
            ("--package", ""),
            ("--base", "HEAD"),
            ("--base", "--all"),
            ("--base", "001abcf"),
            ("--base", "g123456789abcdef0123456789abcdef01234567"),
        ] {
            let args = ["--only", "mutants", flag, value];
            assert_eq!(Options::from_words(&args), None);
        }
    }

    #[test]
    fn options_read_ci_and_only() {
        assert_eq!(
            Options::from_words(&[]),
            Some(Options {
                ci: false,
                only: None,
                ..Options::default()
            })
        );
        assert_eq!(
            Options::from_words(&["--ci", "--only", "miri"]),
            Some(Options {
                ci: true,
                only: Some(Step::Miri),
                ..Options::default()
            })
        );
        assert_eq!(Options::from_words(&["--only"]), None);
        assert_eq!(Options::from_words(&["--only", "lean"]), None);
        assert_eq!(Options::from_words(&["--only", "tla"]), None);
        assert_eq!(Options::from_words(&["--only", "smt"]), None);
        assert_eq!(Options::from_words(&["--only", "alloy"]), None);
        assert_eq!(Options::from_words(&["--only", "prolog"]), None);
        let two = ["--only", "miri", "--only", "kani"];
        assert_eq!(Options::from_words(&two), None);
        assert_eq!(Options::from_words(&["--verbose"]), None);
        assert_eq!(
            Options {
                ci: true,
                only: None,
                ..Options::default()
            }
            .selected(),
            [Step::Kani, Step::Quint, Step::Miri, Step::Fuzz]
        );
        assert_eq!(
            Options {
                ci: true,
                only: Some(Step::Mutants),
                ..Options::default()
            }
            .selected(),
            [Step::Mutants]
        );
    }

    #[test]
    fn a_positive_report_needs_the_exact_harnesses_and_covers() {
        let contract = harness("contract");
        check_positive(&positive(), &[&contract]).unwrap();
        check_positive(&positive(), &[]).unwrap_err();
        let mut uncovered = positive();
        uncovered.property_details[0].property_details.satisfied = 0;
        check_positive(&uncovered, &[&contract]).unwrap_err();
        let mut stale = positive();
        stale.verification_results.results[0].harness_id = "stale".to_owned();
        check_positive(&stale, &[&contract]).unwrap_err();
        let mut skipped = positive();
        skipped.verification_results.summary.executed = 0;
        check_positive(&skipped, &[&contract]).unwrap_err();
        let mut cover_only = positive();
        cover_only.verification_results.results[0].checks[0].category = "cover".to_owned();
        check_positive(&cover_only, &[&contract]).unwrap_err();
    }

    #[test]
    fn a_negative_report_needs_the_named_assertion_and_no_tool_error() {
        check_negative(&negative(), "rejects_x", "NEGATIVE_X_CONTROL").unwrap();
        let prefix = check_negative(&negative(), "rejects_x", "NEGATIVE_X");
        assert!(matches!(prefix, Err(error) if error.to_string().contains("expected assertion")));
        check_negative(&negative(), "rejects_x", "NEGATIVE_OTHER").unwrap_err();
        check_negative(&negative(), "rejects_y", "NEGATIVE_X_CONTROL").unwrap_err();
        let mut solver = negative();
        solver.property_details[0].property_details.solver_error = 1;
        check_negative(&solver, "rejects_x", "NEGATIVE_X_CONTROL").unwrap_err();
        check_negative(&positive(), "contract", "anything").unwrap_err();
    }

    fn discovered() -> Vec<(String, Harnesses)> {
        vec![(
            "crates/sivi-core/src/fit_rules.rs".to_owned(),
            Harnesses {
                proofs: vec!["fits".to_owned()],
                has_example: true,
                specifications: vec!["fit".to_owned()],
                ..Harnesses::default()
            },
        )]
    }

    #[test]
    fn the_workspace_declares_each_symbolic_harness() {
        let root = crate::root().unwrap();
        let discovered = super::discover(&root).unwrap();
        let manifest = crate::obligations::load(&root).unwrap();
        assert_ne!(discovered, Vec::new());
        for (path, found) in &discovered {
            assert!(found.has_example, "{path}");
            assert_eq!(found.probes, Vec::<String>::new(), "{path}");
        }
        assert_eq!(
            declaration_findings(&discovered, &manifest),
            Vec::<String>::new()
        );
    }

    #[test]
    fn each_proof_needs_one_declaration_with_a_nonempty_scope() {
        let manifest: Manifest = toml::from_str(
            r#"
[[obligation]]
verifier = "kani"
source = "crates/sivi-core/src/fit_rules.rs"
harnesses = [{ name = "fits", covers = 1, contract = "yes", input_domain = "any", bound = "all" }]

[[obligation]]
verifier = "kani"
source = "crates/sivi-core/src/fit_rules.rs"
harnesses = [{ name = "fits", covers = 1, contract = "  ", input_domain = "", bound = " " }]

[[obligation]]
verifier = "verus"
source = "crates/sivi-core/src/lib.rs"
functions = [{ name = "fit_rules::fit", contract = "" }]
"#,
        )
        .unwrap();
        let findings = declaration_findings(&discovered(), &manifest);
        let report = findings.join("\n");
        assert!(report.contains("fit_rules.rs repeats a Kani declaration"));
        for field in ["contract", "input_domain", "bound"] {
            assert!(report.contains(&format!("fits needs a nonempty {field}")));
        }
        assert!(report.contains("fit_rules::fit needs a nonempty contract"));
    }

    #[test]
    fn the_inventory_must_match_the_rule_modules() {
        let discovered = discovered();
        let manifest: Manifest = toml::from_str(
            r#"
[[obligation]]
verifier = "kani"
source = "crates/sivi-core/src/fit_rules.rs"
harnesses = [{ name = "fits", covers = 1, contract = "c", input_domain = "i", bound = "b" }]

[[obligation]]
verifier = "verus"
source = "crates/sivi-core/src/lib.rs"
functions = [{ name = "fit_rules::fit", contract = "c" }]
"#,
        )
        .unwrap();
        assert_eq!(
            declaration_findings(&discovered, &manifest),
            Vec::<String>::new()
        );
        let mut fixed = discovered.clone();
        let (_, entry) = fixed.first_mut().unwrap();
        entry.probes.push("rejects_zero".to_owned());
        let misplaced = declaration_findings(&fixed, &manifest);
        assert!(misplaced.iter().any(|line| line.contains("native tests")));
        let mut missing = discovered.clone();
        let (_, without_example) = missing.first_mut().unwrap();
        without_example.has_example = false;
        let failures = declaration_findings(&missing, &manifest);
        assert!(failures.iter().any(|line| line.contains("enabled")));
        let undeclared = declaration_findings(&discovered, &Manifest::default());
        assert!(
            undeclared
                .iter()
                .any(|finding| finding.contains("declares no Kani obligation"))
        );
        let stale = declaration_findings(&[], &manifest);
        assert!(
            stale
                .iter()
                .any(|finding| finding.contains("not a rule module"))
        );
    }

    #[test]
    fn the_inventory_holds_the_verus_specifications_to_the_manifest() {
        let unspecified: Manifest = toml::from_str(
            r#"
[[obligation]]
verifier = "kani"
source = "crates/sivi-core/src/fit_rules.rs"
harnesses = [{ name = "fits", covers = 1, contract = "c", input_domain = "i", bound = "b" }]

[[obligation]]
verifier = "verus"
source = "crates/sivi-core/src/fit_rules.rs"
functions = [{ name = "fit_rules::other", contract = "c" }]
"#,
        )
        .unwrap();
        let mismatched = declaration_findings(&discovered(), &unspecified);
        assert!(
            mismatched
                .iter()
                .any(|finding| finding.contains("but the driver verifies")),
            "{mismatched:?}"
        );
        assert!(
            mismatched
                .iter()
                .any(|finding| finding.contains("carries Verus specifications on fit_rules::fit")),
            "{mismatched:?}"
        );
    }
}
