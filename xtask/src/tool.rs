//! The one owner of child processes in the repository tasks, which names each pinned tool.

use anyhow::{Context, Result, ensure};
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);
static INTERRUPT_HANDLER: OnceLock<Result<(), String>> = OnceLock::new();
static INTERRUPT_EVENT: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());
const PROCESS_POLL: Duration = Duration::from_millis(250);

/// The nightly toolchain that Miri and cargo-fuzz share.
pub const NIGHTLY: &str = env!("SIVI_RUST_NIGHTLY");

/// The pinned versions the proof gate requires before it trusts a result.
pub const KANI_VERSION: &str = env!("SIVI_RUST_KANI_VERSION");
pub const MUTANTS_VERSION: &str = env!("SIVI_RUST_MUTANTS_VERSION");
pub const FUZZ_VERSION: &str = env!("SIVI_RUST_FUZZ_VERSION");
pub const TIMEOUT_PROGRAM: &str = "/usr/bin/timeout";

/// The variables besides `GIT_DIR` and `GIT_WORK_TREE` through which git ties a hook's children to its repository.
const HOOK_REPOSITORY: [&str; 5] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
];

mod raw {
    #![expect(
        clippy::disallowed_methods,
        reason = "the repository tasks' one process owner constructs each command in a single statement"
    )]
    #![expect(
        clippy::disallowed_types,
        reason = "the process owner reads a clock only for safety stops, never proof verdicts"
    )]

    use std::process::Command;

    pub(super) fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
        Command::new(program)
    }

    #[derive(Debug)]
    pub(super) struct Timer(std::time::Instant);

    impl Timer {
        pub(super) fn start() -> Self {
            Self(std::time::Instant::now())
        }
        pub(super) fn elapsed(&self) -> std::time::Duration {
            self.0.elapsed()
        }
    }
}

/// A safety clock owned by the process adapter, independent of a proof's verdict.
#[derive(Debug)]
pub struct Timer(raw::Timer);

impl Timer {
    #[must_use]
    pub fn start() -> Self {
        Self(raw::Timer::start())
    }
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }
}

/// A tool the tasks run, each resolved through the pinned `mise` environment on `PATH`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tool {
    Cargo,
    /// Cargo on the pinned nightly, for Miri and cargo-fuzz.
    CargoNightly,
    Rustfmt,
    Taplo,
    Typos,
    Actionlint,
    Zizmor,
    CycloneDx,
    ReadElf,
    Git,
    Dotfiles,
    Rustup,
    /// Docker, which hosts the verifiers that ship as Java programs.
    Docker,
    Timeout,
    WorkerShell,
}

impl Tool {
    pub(crate) const fn program(self) -> &'static str {
        match self {
            Self::Cargo | Self::CargoNightly => "cargo",
            Self::Rustfmt => "rustfmt",
            Self::Taplo => "taplo",
            Self::Typos => "typos",
            Self::Actionlint => "actionlint",
            Self::Zizmor => "zizmor",
            Self::CycloneDx => "cyclonedx",
            Self::ReadElf => "readelf",
            Self::Git => "git",
            Self::Dotfiles => "dotfiles",
            Self::Rustup => "rustup",
            Self::Docker => "docker",
            Self::Timeout => TIMEOUT_PROGRAM,
            Self::WorkerShell => "/bin/sh",
        }
    }

    /// A command for the tool, run from `root`.
    #[must_use]
    pub fn command(self, root: &Path) -> Command {
        let mut command = raw::command(self.program());
        command.current_dir(root);
        if self == Self::CargoNightly {
            command.arg(format!("+{NIGHTLY}"));
        }
        command
    }
}

const FIXTURE_HOME: &str = "home";
const FIXTURE_EPOCH: &str = "0";

/// Runs the extracted compiler with a fixed epoch and its own data directory.
///
/// # Errors
///
/// Rejects relative paths to avoid resolving the executable through the search path.
pub fn packaged(executable: &Path, directory: &Path) -> Result<Command> {
    ensure!(
        executable.is_absolute() && directory.is_absolute(),
        "expected absolute compiler and fixture paths"
    );
    let mut command = raw::command(executable);
    command
        .current_dir(directory)
        .env("SIVI_HOME", directory.join(FIXTURE_HOME))
        .env("SOURCE_DATE_EPOCH", FIXTURE_EPOCH);
    Ok(command)
}

/// Runs a command with inherited streams and requires success.
///
/// # Errors
///
/// Returns an error naming `what` when the command cannot start or exits with failure.
pub fn succeed(command: &mut Command, what: &str) -> Result<()> {
    let status = command.status().with_context(|| format!("start {what}"))?;
    ensure!(status.success(), "{what} failed with {status}");
    Ok(())
}

/// Runs a command with inherited streams and returns whether it succeeded.
///
/// # Errors
///
/// Returns an error naming `what` when the command cannot start.
pub fn status(command: &mut Command, what: &str) -> Result<bool> {
    let status = command.status().with_context(|| format!("start {what}"))?;
    Ok(status.success())
}

pub(crate) fn exit_code(command: &mut Command, what: &str) -> Result<i32> {
    let status = command.status().with_context(|| format!("start {what}"))?;
    status
        .code()
        .with_context(|| format!("{what} stopped without an exit code: {status}"))
}

/// Runs a command with captured streams.
///
/// # Errors
///
/// Returns an error naming `what` when the command cannot start.
pub fn output(command: &mut Command, what: &str) -> Result<Output> {
    command
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("start {what}"))
}

/// Installs cancellation handling before reserving a verification engine.
///
/// # Errors
///
/// Refuses to start when cancellation handling is unavailable.
pub fn handle_interrupts() -> Result<()> {
    INTERRUPT_HANDLER
        .get_or_init(|| {
            ctrlc::try_set_handler(|| {
                INTERRUPTED.store(true, Ordering::SeqCst);
                INTERRUPT_EVENT.1.notify_all();
            })
            .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|error| anyhow::anyhow!("install verification cancellation: {error}"))
        .copied()
}

/// Whether cancellation has been requested for this process.
#[must_use]
pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// Waits for cancellation or the next external-process observation.
///
/// # Errors
///
/// Reports cancellation or an unavailable notification primitive.
pub fn wait_for_interrupt(interval: Duration) -> Result<()> {
    let (notified, _) = INTERRUPT_EVENT
        .1
        .wait_timeout_while(
            INTERRUPT_EVENT
                .0
                .lock()
                .map_err(|error| anyhow::anyhow!("cancellation lock: {error}"))?,
            interval,
            |()| !interrupted(),
        )
        .map_err(|error| anyhow::anyhow!("cancellation wait: {error}"))?;
    drop(notified);
    ensure!(
        !interrupted(),
        "verification was cancelled; evidence remains incomplete"
    );
    Ok(())
}

/// Runs a builder client while the campaign permits work, preserving its log.
///
/// # Errors
///
/// Stops the client on cancellation or a safety deadline, then reports incomplete work.
pub fn controlled(
    command: &mut Command,
    what: &str,
    log: &Path,
    active: impl Fn() -> Result<()>,
) -> Result<()> {
    let output = crate::fs::create(log)?;
    let errors = output
        .try_clone()
        .context("duplicate the builder log handle")?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(errors)
        .spawn()
        .with_context(|| format!("start {what}"))?;
    loop {
        if let Some(status) = child
            .try_wait()
            .with_context(|| format!("inspect {what}"))?
        {
            ensure!(
                status.success(),
                "{what} failed with {status}; see {}",
                log.display()
            );
            return Ok(());
        }
        if let Err(error) = active() {
            child.kill().with_context(|| format!("stop {what}"))?;
            child.wait().with_context(|| format!("reap {what}"))?;
            return Err(error.context(format!("{what} is incomplete; see {}", log.display())));
        }
        if let Err(error) = wait_for_interrupt(PROCESS_POLL) {
            child.kill().with_context(|| format!("stop {what}"))?;
            child.wait().with_context(|| format!("reap {what}"))?;
            return Err(error);
        }
    }
}

/// The standard output of a command that must succeed.
///
/// # Errors
///
/// Returns an error naming `what` when the command cannot start, fails, or prints invalid UTF-8.
pub fn capture(command: &mut Command, what: &str) -> Result<String> {
    let output = output(command, what)?;
    ensure!(
        output.status.success(),
        "{what} failed with {}:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).with_context(|| format!("{what} printed invalid UTF-8"))
}

/// Git on the repository in `directory` alone, whatever repository a hook exports.
#[must_use]
pub fn repository(directory: &Path) -> Command {
    let mut command = Tool::Git.command(directory);
    for exported in HOOK_REPOSITORY {
        command.env_remove(exported);
    }
    command.env("GIT_DIR", ".git").env("GIT_WORK_TREE", ".");
    command
}

/// Holds the tree of `commit` in `directory`, and reads `source` only while the commit is absent.
///
/// # Errors
///
/// Returns an error naming the commit and the source when git refuses either step.
pub fn checkout(source: &str, commit: &str, directory: &Path) -> Result<()> {
    let git = |words: &[&str]| succeed(repository(directory).args(words), "git");
    crate::fs::create_dir_all(directory)?;
    git(&["init", "--quiet"])?;
    let object = format!("{commit}^{{commit}}");
    let probe = output(
        repository(directory).args(["cat-file", "-e", &object]),
        "git",
    )?;
    if !probe.status.success() {
        git(&["fetch", "--quiet", "--depth", "1", source, commit])
            .with_context(|| format!("fetch {commit} from {source}"))?;
    }
    git(&["read-tree", "--reset", "-u", commit])
        .with_context(|| format!("check out {commit} from {source}"))
}

/// Requires that `command --version` names `version`.
///
/// # Errors
///
/// Returns an error when the tool is missing or reports another version.
pub fn require_version(command: &mut Command, what: &str, version: &str) -> Result<()> {
    let text = capture(command.arg("--version"), what)?;
    ensure!(
        text.contains(version),
        "the pinned {what} {version} is unavailable; found: {}",
        text.trim()
    );
    Ok(())
}

/// Appends arguments to a command and returns it for chaining.
pub fn with_args<I, S>(command: &mut Command, arguments: I) -> &mut Command
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    command.args(arguments);
    command
}

#[cfg(test)]
mod tests {
    use super::{capture, checkout, repository};
    use crate::fs::{read_to_string, write};

    #[test]
    fn a_packaged_compiler_has_its_own_directory_and_a_fixed_date() {
        use std::{ffi::OsStr, path::Path};

        let folder = tempfile::tempdir().unwrap();
        let directory = folder.path().join("test directory");
        let path = folder.path().join("from archive").join("sivi");
        let command = super::packaged(&path, &directory).unwrap();
        assert_eq!(command.get_program(), path.as_os_str());
        assert_eq!(command.get_current_dir(), Some(directory.as_path()));
        assert!(command.get_args().next().is_none());
        let vars = command
            .get_envs()
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(
            vars.get(OsStr::new("SOURCE_DATE_EPOCH")),
            Some(&Some(OsStr::new("0")))
        );
        let data = directory.join("home");
        assert_eq!(
            vars.get(OsStr::new("SIVI_HOME")),
            Some(&Some(data.as_os_str()))
        );
        super::packaged(Path::new("sivi"), &directory).unwrap_err();
        super::packaged(&path, Path::new(".")).unwrap_err();
    }

    #[test]
    fn a_pinned_commit_needs_its_source_once() {
        let work = tempfile::tempdir().unwrap();
        let source = work.path().join("source");
        let held = work.path().join("held");
        let file = held.join("crates/held.md");
        write(&source.join("crates/held.md"), b"pinned").unwrap();
        let git = |words: &[&str]| {
            let mut command = repository(&source);
            for role in ["AUTHOR", "COMMITTER"] {
                command.env(format!("GIT_{role}_NAME"), "fixture");
                command.env(format!("GIT_{role}_EMAIL"), "fixture@localhost");
            }
            let printed = capture(command.args(words), "git").unwrap();
            printed.trim().to_owned()
        };
        git(&["init", "--quiet"]);
        git(&["add", "."]);
        let tree = git(&["write-tree"]);
        let commit = git(&["commit-tree", &tree, "-m", "pinned"]);

        checkout(source.to_str().unwrap(), &commit, &held).unwrap();
        assert_eq!(read_to_string(&file).unwrap(), "pinned");
        write(&file, b"changed").unwrap();
        checkout("absent", &commit, &held).unwrap();
        assert_eq!(read_to_string(&file).unwrap(), "pinned");
        let unknown = "0".repeat(commit.len());
        let refusal = checkout("absent", &unknown, &held).unwrap_err();
        assert!(refusal.to_string().contains(&unknown), "{refusal}");
    }
}
