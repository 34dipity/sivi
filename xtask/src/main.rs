//! The `cargo xtask` entry point, which dispatches plain words to the tasks.

use std::path::Path;
use std::process::ExitCode;

const USAGE_EXIT_CODE: u8 = 2;

const USAGE: &str = "usage: cargo xtask check [--staged] | push-check | advisories | dist [compare DIRECTORY] | structure | fonts verify | fonts catalog | code-themes fetch | code-themes verify | commit-msg FILE | proofs [--ci] [--only VERIFIER] [--plan] | proofs --only mutants [--package PACKAGE] [--base COMMIT] [--plan] | proofs --status | proofs --cleanup RESERVATION_ID | proofs --self-check | fuzz TARGET RUNS | gen [--check | --traces] | ci check|test";

fn report(task: &str, result: anyhow::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{task}: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(root: &Path, words: &[&str]) -> ExitCode {
    match words {
        ["check"] => report(
            "check",
            xtask::check::run(root, xtask::check::Scope::Everything),
        ),
        ["check", "--staged"] => report(
            "check",
            xtask::check::run(root, xtask::check::Scope::Staged),
        ),
        ["push-check"] => report("push-check", xtask::check::push_check(root)),
        ["advisories"] => report("advisories", xtask::check::newest_advisories(root)),
        ["dist"] => report("dist", xtask::dist::run(root)),
        ["dist", "compare", directory] => report(
            "dist compare",
            xtask::dist::compare_archives(Path::new(directory))
                .map(|digest| eprintln!("All native builds produced PDF digest {digest}")),
        ),
        ["structure"] => report("structure", xtask::structure::check(root)),
        ["fonts", "verify"] => report("fonts", xtask::fonts::verify(root)),
        ["fonts", "catalog"] => report("fonts", xtask::font_catalog::generate(root)),
        ["code-themes", "fetch"] => report("code-themes", xtask::code_themes::generate(root)),
        ["code-themes", "verify"] => report("code-themes", xtask::code_themes::verify(root)),
        ["commit-msg", message] => report(
            "commit-msg",
            xtask::commit_msg::check(root, Path::new(message)),
        ),
        ["proofs", "--status"] => report("proof-status", xtask::containers::status(root)),
        ["proofs", "--cleanup", identity] => {
            report("proof-cleanup", xtask::containers::cleanup(root, identity))
        }
        ["proofs", "--self-check"] => report("proof-boundary", xtask::containers::self_check(root)),
        ["proof-boundary", probe] => match xtask::containers::boundary(root, probe) {
            Ok(code) => ExitCode::from(code),
            Err(error) => report("proof-boundary", Err(error)),
        },
        ["proofs", options @ ..] => xtask::proofs::Options::from_words(options)
            .map_or_else(usage, |options| {
                report("proofs", xtask::proofs::run(root, &options))
            }),
        ["fuzz", target, runs] => report("fuzz", xtask::proofs::fuzz(root, target, runs)),
        ["proof-worker", step, packages @ ..] => {
            match xtask::proofs::worker(root, step, packages) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("proof-worker: {error:#}");
                    ExitCode::from(xtask::worker::failure_code(step, &error))
                }
            }
        }
        ["fuzz-worker", target, runs] => report(
            "fuzz-worker",
            xtask::proofs::fuzz_worker(root, target, runs),
        ),
        ["gen"] => report("gen", xtask::check::generate(root)),
        ["gen", "--check"] => report("gen", xtask::check::generated(root)),
        ["gen", "--traces"] => report("gen", xtask::quint::generate(root)),
        ["ci", rest @ ..] if !rest.is_empty() => report("ci", xtask::ci::run(root, rest)),
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(USAGE_EXIT_CODE)
}

fn main() -> ExitCode {
    let root = match xtask::root() {
        Ok(root) => root,
        Err(error) => {
            eprintln!("xtask: {error:#}");
            return ExitCode::FAILURE;
        }
    };
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    dispatch(&root, &words)
}

#[cfg(test)]
mod tests {
    use super::{USAGE_EXIT_CODE, dispatch};
    use std::process::ExitCode;

    #[test]
    fn the_distribution_task_preserves_existing_outputs_and_rejects_arguments() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let occupied = root.join("target");
        xtask::fs::write(&occupied, b"keep").unwrap();
        assert_eq!(dispatch(root, &["dist"]), ExitCode::FAILURE);
        for words in [["dist", "publish"], ["dist", "--target"]] {
            assert_eq!(dispatch(root, &words), ExitCode::from(USAGE_EXIT_CODE));
        }
        assert_eq!(xtask::fs::read(&occupied).unwrap(), b"keep");
    }

    #[test]
    fn the_archive_comparison_requires_one_download_directory() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let path = root.to_str().unwrap();
        let usage = ExitCode::from(USAGE_EXIT_CODE);
        assert_eq!(dispatch(root, &["dist", "compare"]), usage);
        assert_eq!(dispatch(root, &["dist", "compare", path, path]), usage);
        assert_eq!(
            dispatch(root, &["dist", "compare", path]),
            ExitCode::FAILURE
        );
    }

    #[test]
    fn unknown_words_are_a_usage_error() {
        let root = tempfile::tempdir().unwrap();
        for words in [
            vec![],
            vec!["unknown"],
            vec!["check", "--everything"],
            vec!["proofs", "--only", "lean"],
            vec!["ci"],
        ] {
            assert_eq!(
                dispatch(root.path(), &words),
                ExitCode::from(USAGE_EXIT_CODE),
                "{words:?}"
            );
        }
    }

    #[test]
    fn the_newest_advisories_are_a_task_of_their_own() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            dispatch(root.path(), &["advisories"]),
            ExitCode::FAILURE,
            "a directory without a checkout has no lockfile to audit"
        );
    }

    #[test]
    fn a_failing_task_reports_failure() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(dispatch(root.path(), &["structure"]), ExitCode::FAILURE);
        assert_eq!(
            dispatch(root.path(), &["commit-msg", "missing-file"]),
            ExitCode::FAILURE
        );
        assert_eq!(
            dispatch(root.path(), &["gen", "--traces"]),
            ExitCode::FAILURE,
            "a checkout without a model has no trace to write"
        );
    }
}
