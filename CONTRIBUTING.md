# Contributing

Install the versions in `mise.toml` and run commands through `mise x --`.
Run `mise x -- lefthook install` once in a clone, so Git runs the checks of `lefthook.yml`.
Cargo builds with two jobs here, which keeps a shared machine usable, and `CARGO_BUILD_JOBS=default` lifts that cap.
The [architecture](docs/architecture.md) and [engineering rules](docs/engineering.md) describe the crate boundaries and required source shapes.

## Fast gate

Run `mise x -- just push-check` before pushing.
The pre-push chain is Lefthook, `just push-check`, then `cargo xtask push-check`.
It runs formatting, lints and Clippy, structure checks, decision records, generated repository files, workflow validation, tests on the current host, and dependency checks.
The [parser tests](crates/sivi/tests/parser_corpus.rs) replay the committed inputs without starting a fuzzing engine.
The fast checks skip proofs, Miri, fuzzing, mutation campaigns, stress repeats, and tests on other hosts.

Pull-request CI runs the same fast gate on `ubuntu-26.04` through `cargo xtask ci check`.
That command already runs the workspace tests, so CI needs no second Linux test job.
The ruleset of `main` requires three jobs: `required`, `CodeQL required`, and `Dependency review`.
Dispatch the same workflow with `native_tests` enabled to investigate macOS and Windows without starting the proof inventory.

Keep harnesses, models, fuzz targets, corpora, and obligation declarations with the changes they describe.
The fast structure and assurance shape checks still require them.
Treat any heavy check you skip as unverified.

## Release gate

Dispatch [Release check](.github/workflows/release-check.yml) for the exact candidate ref before publishing it.
Leave `verifier` empty for the full check.
The Linux jobs run the fast gate, the newest advisories, a container check, and one job for each verifier.
The verifier jobs finish even when another verifier fails.
The workflow also runs native tests on `macos-26` and `windows-2025`.
`release-success` requires every candidate job to succeed.
The workflow publishes nothing, and a failed or inconclusive check blocks release acceptance.
Use `workflow_dispatch` to run the release checks independently of tags and pull requests.

The [proof inventory](docs/verification/proofs.md) lists Kani, Verus, model checks, Miri, fuzz corpus replays, mutation testing, and each negative control.
The project prepares and runs the tools and their Rust toolchains in pinned containers with resource limits.

## Native archives

To check one commit on all four targets, run `mise x -- gh workflow run package.yml --ref BRANCH` and verify the commit ID in the run.
The [Package workflow](.github/workflows/package.yml) builds for macOS on Arm64, Linux on Arm64 and x86-64, and Windows on x86-64.
Other workflows can call the same jobs with read access to repository contents and Actions.
The jobs create temporary artifacts without creating a tag or release.
The [release gate](#release-gate) still applies.

Each runner checks the ZIP entries and extracts the archive into an empty directory.
The executable builds the [fixture](fixtures/decks/pass-basic/deck.md) twice in separate directories with `SOURCE_DATE_EPOCH=0`.
The PDFs must match byte for byte.
The comparison job downloads all four artifacts from one attempt and requires matching PDF digests across targets.
To retry a run, rerun all jobs together.

To check a single target, use a trusted checkout on the corresponding host.
On Linux, install GCC, G++, Binutils, and `musl-tools`.
Add the native musl target with `mise x -- rustup target add TARGET`.
Export the compiler and linker variables for your target from the [build step](.github/workflows/package.yml).
Run `mise x -- cargo xtask dist`.
The task writes to `target/dist/TARGET`, where `TARGET` is the Rust target triple.
Move an existing directory aside before retrying, even if the previous build left only part of the output.

Each target directory contains a ZIP archive, a CycloneDX inventory, `SHA256SUMS` for both files, and `fixture.sha256` for the PDF.
To repeat the comparison, place the four target directories under an empty directory and run `mise x -- cargo xtask dist compare DIRECTORY`.
The command verifies the archive and inventory checksums.
Each inventory must identify the expected target and compiler version.
Use artifacts from a trusted run because matching checksums alone can't establish their origin.

## On-demand heavy checks

To inspect one verifier on GitHub, dispatch [Release check](.github/workflows/release-check.yml) with its name in `verifier`.
For example, run `gh workflow run release-check.yml --ref BRANCH -f verifier=quint`.
Read the result of the selected verifier job.
The workflow skips native tests, and `release-success` fails because the run covers only one verifier.
Choose `self-check` to exercise the container limits alone.
Use `just proofs --plan` to see how much time each verifier gets after image preparation.

For `verifier=mutants`, use the optional [workflow inputs](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#onworkflow_dispatchinputs) `package` and `base` to limit the work.
Choose `sivi-core`, `sivi-markdown`, or `sivi-theme` as the package.
Use a full commit ID as the base to check only changed Rust lines.
Leave all three inputs blank for a release candidate.

Preview the selection before dispatching a branch that contains changes to `sivi-core`.

```sh
base=$(git rev-parse origin/main)
mise x -- cargo xtask proofs --only mutants --package sivi-core --base "$base" --plan
gh workflow run release-check.yml --ref BRANCH -f verifier=mutants -f package=sivi-core -f base="$base"
```

Use `just proofs`, `just proofs --only STEP`, `just mutants`, and `just fuzz TARGET RUNS` when their results guide development.
These commands are outside the push and pull-request gates.
`just proofs-ci` omits mutation testing and can't replace the release gate.

The project commands prepare and run their pinned Linux containers through `xtask::containers`.
Install a Docker engine with `cgroup v2` controls, such as OrbStack on macOS.
The commands need no prebuilt image and no other tool.

```sh
mise x -- just proofs --plan
mise x -- just proofs --only kani
mise x -- just mutants
mise x -- just fuzz deck_scanner 20000
```

The runner reserves one campaign per Docker engine.
It limits builds and workers to two CPUs, four GiB of memory, no swap, and 256 processes and threads.
The campaign records each refusal and runs the remaining verifiers.
An incomplete worker stops the campaign.
Workers read immutable sources without network access.
Each job writes its results to a separate directory.
A resource stop is inconclusive and supplies no passing evidence.
On a personal development machine, run the verifiers through the project commands.
The [container runner](docs/adr/bounded-container-verification.md) limits memory use during verification.
Use `just proofs --only STEP --plan` to check a verifier name without starting a container.
Use `just proofs --status` to inspect reservations and `just proofs --cleanup ID` to recover an interrupted campaign by its full reservation ID.
Run `just proofs --self-check` to exercise the container boundary, including a child process that exceeds the memory limit.
Inspect the limits, exit states, and output in `target/proofs/containers/`.

The [decision record](docs/adr/run-heavy-verification-at-the-release-gate.md) explains the split and its costs.
