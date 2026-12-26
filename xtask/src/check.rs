//! The authoritative check: formatting, lints, the structural gates, the records, the tests, and the dependency checks.

use crate::report::{Report, Skipped};
use crate::tool::{Tool, capture, checkout, succeed};
use crate::{adr, code_themes, color_tables, diagnostics, fonts, fs, proofs, structure};
use anyhow::{Result, ensure};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::Path;

/// Which files a check covers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    /// The whole checkout, as the push gate and the hosted runners see it.
    Everything,
    /// The staged files alone, as the pre-commit hook sees them.
    Staged,
}

const WORKFLOWS: &str = ".github/workflows";
const RUST_EDITION: &str = "2024";
const PROOF_FIXTURES: &str = "xtask/proofs";

const ADVISORY_DATABASE: &str = "https://github.com/rustsec/advisory-db";
/// The commit of the database that the fast gate reads, which Renovate moves.
const ADVISORY_COMMIT: &str = "bc59f0e1a3b483937cc168f612e1fee83e0216ec";
const ADVISORY_CHECKOUT: &str = "target/advisory-db";

fn staged_paths(root: &Path) -> Result<Vec<String>> {
    let listing = capture(
        Tool::Git
            .command(root)
            .args(["diff", "--cached", "--name-only", "--diff-filter=ACMR"]),
        "git diff --cached --name-only",
    )?;
    Ok(listing.lines().map(str::to_owned).collect())
}

fn with_suffix<'a>(paths: &'a [String], suffix: &str) -> Vec<&'a str> {
    paths
        .iter()
        .map(String::as_str)
        .filter(|path| path.ends_with(suffix))
        .collect()
}

fn rustfmt(root: &Path, files: Option<&[&str]>) -> Result<()> {
    match files {
        Some([]) => Ok(()),
        Some(files) => succeed(
            Tool::Rustfmt
                .command(root)
                .args(["--edition", RUST_EDITION, "--check"])
                .args(files),
            "rustfmt --check",
        ),
        None => succeed(
            Tool::Cargo
                .command(root)
                .args(["fmt", "--all", "--", "--check"]),
            "cargo fmt --check",
        ),
    }
}

fn taplo(root: &Path, files: Option<&[&str]>) -> Result<()> {
    match files {
        Some([]) => Ok(()),
        Some(files) => succeed(
            Tool::Taplo
                .command(root)
                .args(["fmt", "--check"])
                .args(files),
            "taplo fmt --check",
        ),
        None => {
            succeed(
                Tool::Taplo.command(root).args(["fmt", "--check"]),
                "taplo fmt --check",
            )?;
            succeed(Tool::Taplo.command(root).arg("lint"), "taplo lint")
        }
    }
}

fn typos(root: &Path, files: Option<&[&str]>) -> Result<()> {
    match files {
        Some([]) => Ok(()),
        Some(files) => succeed(
            Tool::Typos.command(root).arg("--force-exclude").args(files),
            "typos",
        ),
        None => succeed(&mut Tool::Typos.command(root), "typos"),
    }
}

fn clippy(root: &Path) -> Result<()> {
    succeed(
        Tool::Cargo.command(root).args([
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ]),
        "cargo clippy",
    )
}

fn doc(root: &Path) -> Result<()> {
    succeed(
        Tool::Cargo
            .command(root)
            .env("RUSTDOCFLAGS", "-D warnings")
            .args([
                "doc",
                "--locked",
                "--workspace",
                "--no-deps",
                "--document-private-items",
            ]),
        "cargo doc",
    )
}

fn tests(root: &Path) -> Result<()> {
    succeed(
        Tool::Cargo.command(root).args([
            "nextest",
            "run",
            "--locked",
            "--workspace",
            "--all-targets",
            "--no-tests=fail",
        ]),
        "cargo nextest",
    )
}

/// Every manifest with its own lockfile: the workspace, the fuzz workspace, and each proof fixture.
fn manifests(root: &Path) -> Result<Vec<std::path::PathBuf>> {
    let mut found = vec![root.join("Cargo.toml")];
    let fuzz = root.join(proofs::FUZZ).join("Cargo.toml");
    if fs::is_file(&fuzz)? {
        found.push(fuzz);
    }
    for fixture in fs::entries(&root.join(PROOF_FIXTURES))? {
        let manifest = fixture.join("Cargo.toml");
        if fs::is_file(&manifest)? {
            found.push(manifest);
        }
    }
    Ok(found)
}

/// Licenses, bans, and sources of every lockfile; `cargo audit` reads the advisories.
fn deny(root: &Path) -> Result<()> {
    for manifest in manifests(root)? {
        succeed(
            Tool::Cargo
                .command(root)
                .args(["deny", "--locked", "--manifest-path"])
                .arg(&manifest)
                .args([
                    "check",
                    "--hide-inclusion-graph",
                    "licenses",
                    "bans",
                    "sources",
                ]),
            "cargo deny",
        )?;
    }
    Ok(())
}

fn audit(root: &Path, database: &[&OsStr]) -> Result<()> {
    for manifest in manifests(root)? {
        let lock = manifest.with_file_name("Cargo.lock");
        ensure!(fs::is_file(&lock)?, "{} is missing", lock.display());
        succeed(
            Tool::Cargo
                .command(root)
                .args(["audit", "--deny", "warnings"])
                .args(database)
                .arg("--file")
                .arg(&lock),
            "cargo audit",
        )?;
    }
    Ok(())
}

/// Audits every lockfile at the pinned commit, so one commit of sivi keeps one verdict.
fn pinned_advisories(root: &Path) -> Result<()> {
    let database = root.join(ADVISORY_CHECKOUT);
    checkout(ADVISORY_DATABASE, ADVISORY_COMMIT, &database)?;
    audit(
        root,
        &[
            "--no-fetch".as_ref(),
            "--no-yanked".as_ref(),
            "--db".as_ref(),
            database.as_ref(),
        ],
    )
}

/// Audits every lockfile with the newest advisories and the registry's yanked versions.
///
/// # Errors
///
/// Returns an error when an advisory or a yanked version matches a locked crate.
pub fn newest_advisories(root: &Path) -> Result<()> {
    audit(root, &[])
}

fn workflows(root: &Path) -> Result<()> {
    if !fs::is_directory(&root.join(WORKFLOWS))? {
        return Ok(());
    }
    succeed(&mut Tool::Actionlint.command(root), "actionlint")?;
    succeed(
        Tool::Zizmor
            .command(root)
            .args(["--no-online-audits", WORKFLOWS]),
        "zizmor",
    )
}

/// Turns the absence of a tool that the checkout does not pin into a skipped step.
fn optional(outcome: Result<()>) -> Result<()> {
    match outcome {
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|cause| cause.kind() == ErrorKind::NotFound) =>
        {
            Err(Skipped(format!("because this host lacks the tool: {error:#}")).into())
        }
        outcome => outcome,
    }
}

/// Runs `dotfiles repository <word>`, which skips on a host without that tool.
fn repository(root: &Path, word: &str) -> Result<()> {
    optional(succeed(
        Tool::Dotfiles.command(root).args(["repository", word]),
        &format!("dotfiles repository {word}"),
    ))
}

/// A named check, run from the root of the checkout.
type Step = (&'static str, fn(&Path) -> Result<()>);

/// Files that `cargo xtask gen` writes without a container, and the comparison that refuses their drift.
struct Generated {
    name: &'static str,
    write: fn(&Path) -> Result<()>,
    check: fn(&Path) -> Result<()>,
}

static GENERATED: [Generated; 3] = [
    Generated {
        name: "color-tables",
        write: color_tables::generate,
        check: color_tables::check,
    },
    Generated {
        name: "diagnostics",
        write: diagnostics::generate,
        check: diagnostics::check,
    },
    Generated {
        name: "repository",
        write: |root| repository(root, "generate"),
        check: |root| repository(root, "check"),
    },
];

const SOURCES: [Step; 13] = [
    ("rustfmt", |root| rustfmt(root, None)),
    ("taplo", |root| taplo(root, None)),
    ("typos", |root| typos(root, None)),
    ("structure", structure::check),
    ("fonts", fonts::verify),
    ("code-themes", code_themes::verify),
    ("adr", adr::check),
    ("workflows", workflows),
    ("clippy", clippy),
    ("doc", doc),
    ("tests", tests),
    ("deny", deny),
    ("audit", pinned_advisories),
];

fn comparisons() -> impl Iterator<Item = Step> {
    GENERATED.iter().map(|file| (file.name, file.check))
}

fn fast_gate() -> impl Iterator<Item = Step> {
    comparisons().chain(SOURCES)
}

fn run_steps(root: &Path, what: &str, steps: impl Iterator<Item = Step>) -> Result<()> {
    let mut report = Report::default();
    for (name, step) in steps {
        report.stage(name, || step(root));
    }
    report.finish(what)
}

fn staged(root: &Path) -> Result<()> {
    let paths = staged_paths(root)?;
    let mut report = Report::default();
    report.stage("rustfmt", || {
        rustfmt(root, Some(&with_suffix(&paths, ".rs")))
    });
    report.stage("taplo", || taplo(root, Some(&with_suffix(&paths, ".toml"))));
    report.stage("typos", || {
        let all: Vec<&str> = paths.iter().map(String::as_str).collect();
        typos(root, Some(&all))
    });
    report.stage("structure", || structure::check(root));
    if paths.iter().any(|path| path.starts_with(adr::DIRECTORY)) {
        report.stage("adr", || adr::check(root));
    }
    if paths.iter().any(|path| path.starts_with(WORKFLOWS)) {
        report.stage("workflows", || workflows(root));
    }
    report.finish("check --staged")
}

/// Runs the checks of one scope and reports every failure together.
///
/// # Errors
///
/// Returns an error naming each failed check.
pub fn run(root: &Path, scope: Scope) -> Result<()> {
    match scope {
        Scope::Everything => run_steps(root, "check", fast_gate()),
        Scope::Staged => staged(root),
    }
}

/// The fast gate on the current host, which a push requires.
///
/// # Errors
///
/// Returns an error when a check fails.
pub fn push_check(root: &Path) -> Result<()> {
    run(root, Scope::Everything)
}

/// Writes the generated files from their sources, except the Quint traces, which need a container.
///
/// # Errors
///
/// Returns an error naming each generator that failed.
pub fn generate(root: &Path) -> Result<()> {
    let writers = GENERATED.iter().map(|file| (file.name, file.write));
    run_steps(root, "gen", writers)
}

/// Refuses drift between the generated files and their sources.
///
/// # Errors
///
/// Returns an error naming the drift.
pub fn generated(root: &Path) -> Result<()> {
    run_steps(root, "gen --check", comparisons())
}

#[cfg(test)]
mod tests {
    use super::{fast_gate, generate, optional, with_suffix};
    use crate::report::Report;
    use crate::{color_tables, diagnostics, fs};
    use anyhow::{Context, anyhow};
    use std::io::{Error, ErrorKind};

    #[test]
    fn an_absent_optional_tool_skips_its_step_and_a_failing_one_refuses() {
        let mut report = Report::default();
        report.stage("absent", || {
            optional(Err(Error::from(ErrorKind::NotFound)).context("start the tool"))
        });
        report.stage("present", || optional(Ok(())));
        assert_eq!(report.summary("check"), "check: clean; skipped: absent");
        report.stage("failing", || optional(Err(anyhow!("the tool failed"))));
        assert_eq!(report.failures(), ["failing"]);
    }

    #[test]
    fn the_fast_gate_refuses_each_stale_generated_file() {
        assert!(!fast_gate().any(|(name, _)| name == "smt"));
        let checkout = crate::root().unwrap();
        let copy = tempfile::tempdir().unwrap();
        for path in [
            diagnostics::SOURCE,
            diagnostics::CATALOG,
            color_tables::TABLES,
        ] {
            let text = fs::read(&checkout.join(path)).unwrap();
            fs::write(&copy.path().join(path), &text).unwrap();
        }
        for (name, path) in [
            ("diagnostics", diagnostics::CATALOG),
            ("color-tables", color_tables::TABLES),
        ] {
            let steps: Vec<_> = fast_gate().filter(|(step, _)| *step == name).collect();
            assert_eq!(steps.len(), 1, "the fast gate runs {name} once");
            let (_, check) = steps[0];
            check(copy.path()).unwrap();
            let file = copy.path().join(path);
            let text = fs::read_to_string(&file).unwrap();
            fs::write(&file, format!("{text}\n").as_bytes()).unwrap();
            let refusal = check(copy.path()).unwrap_err().to_string();
            assert!(refusal.contains(path), "{refusal}");
        }
    }

    #[test]
    fn gen_writes_every_file_that_needs_no_container() {
        let checkout = crate::root().unwrap();
        let copy = tempfile::tempdir().unwrap();
        let source = fs::read(&checkout.join(diagnostics::SOURCE)).unwrap();
        fs::write(&copy.path().join(diagnostics::SOURCE), &source).unwrap();
        if let Err(error) = generate(copy.path()) {
            assert_eq!(error.to_string(), "gen failed: repository");
        }
        for path in [diagnostics::CATALOG, color_tables::TABLES] {
            let written = fs::read_to_string(&copy.path().join(path)).unwrap();
            let committed = fs::read_to_string(&checkout.join(path)).unwrap();
            assert_eq!(written, committed, "{path}");
        }
    }

    #[test]
    fn the_fast_gate_refuses_a_broken_documentation_link() {
        let steps: Vec<_> = fast_gate().filter(|(step, _)| *step == "doc").collect();
        assert_eq!(steps.len(), 1, "the fast gate runs doc once");
        let (_, doc) = steps[0];
        let fixture = tempfile::tempdir().unwrap();
        let package = "name = \"fixture\"\nversion = \"0.0.0\"\n";
        for (path, text) in [
            (
                "Cargo.toml",
                format!("[package]\n{package}edition = \"2024\"\n"),
            ),
            (
                "Cargo.lock",
                format!("version = 4\n\n[[package]]\n{package}"),
            ),
        ] {
            fs::write(&fixture.path().join(path), text.as_bytes()).unwrap();
        }
        let source = fixture.path().join("src/lib.rs");
        fs::write(&source, b"//! Holds [`Present`].\npub struct Present;\n").unwrap();
        doc(fixture.path()).unwrap();
        fs::write(&source, b"//! Holds [`Absent`].\n").unwrap();
        doc(fixture.path()).unwrap_err();
    }

    #[test]
    fn the_worker_fetches_and_checks_every_audited_workspace() {
        let root = crate::root().unwrap();
        let recipe = include_str!("../proofs/rust/Dockerfile");
        let (worker, _) = recipe.split_once("FROM worker AS boundary").unwrap();
        let (build, copied) = worker
            .split_once("cp -a /usr/local/cargo/registry /opt/sivi/registry")
            .unwrap();
        let workspaces = "for manifest in Cargo.toml fuzz/Cargo.toml xtask/proofs/*/Cargo.toml";
        for manifest in super::manifests(&root).unwrap() {
            let path = crate::portable(manifest.strip_prefix(&root).unwrap());
            let parts = path.split('/').collect::<Vec<_>>();
            assert!(
                matches!(
                    parts.as_slice(),
                    ["Cargo.toml"] | ["fuzz", "Cargo.toml"] | ["xtask", "proofs", _, "Cargo.toml"]
                ),
                "the worker glob misses {path}"
            );
        }
        assert!(build.contains(workspaces));
        assert!(build.contains(r#"cargo fetch --locked --manifest-path "$manifest" || exit 1"#));
        assert!(copied.contains(&format!("RUN --network=none {workspaces}")));
        assert!(copied.contains(
            r#"CARGO_HOME=/opt/sivi cargo metadata --frozen --format-version 1 --manifest-path "$manifest" >/dev/null || exit 1"#
        ));
    }

    #[test]
    fn staged_files_are_selected_by_suffix() {
        let paths = ["a.rs".to_owned(), "b.toml".to_owned(), "c.md".to_owned()];
        assert_eq!(with_suffix(&paths, ".rs"), ["a.rs"]);
        assert_eq!(with_suffix(&paths, ".toml"), ["b.toml"]);
        assert_eq!(with_suffix(&paths, ".yml"), Vec::<&str>::new());
    }
}
