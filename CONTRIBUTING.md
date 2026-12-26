# Contributing

Install the versions in `mise.toml` and run commands through `mise x --`.
Run `mise x -- lefthook install` once in a clone, so Git runs the checks of `lefthook.yml`.
Cargo builds with two jobs here, which keeps a shared machine usable, and `CARGO_BUILD_JOBS=default` lifts that cap.
The [architecture](docs/architecture.md) and [engineering rules](docs/engineering.md) describe the crate boundaries and required source shapes.

## Fast gate

Run `mise x -- just push-check` before pushing.
The pre-push chain is Lefthook, `just push-check`, then `cargo xtask push-check`.
It runs formatting, lints and Clippy, structure checks, decision records, generated repository files, workflow validation, tests on the current host, and dependency checks.
It runs no proofs, Miri, fuzzing, mutation campaigns, stress repeats, or tests on other hosts.

Pull-request CI runs the same fast gate on `ubuntu-26.04` through `cargo xtask ci check`.
That command already runs the workspace tests, so CI needs no second Linux test job.
The ruleset of `main` requires three jobs: `required`, `CodeQL required`, and `Dependency review`.
Dispatch the same workflow with `native_tests` enabled to investigate macOS and Windows without starting the proof inventory.

Keep harnesses, models, fuzz targets, corpora, and obligation declarations with the changes they describe.
The fast structure and assurance shape checks still require them.
A heavy check that has not run is unverified.

## Release gate

Dispatch [Release check](.github/workflows/release-check.yml) for the exact candidate ref before publishing it.
Leave `verifier` empty for the full check.
The Linux acceptance job runs `just release-check`: the fast gate, the newest advisories, and the complete `just proofs` inventory, including mutation testing.
The workflow also runs native tests on `macos-26` and `windows-2025`.
`release-success` requires every candidate job to succeed.
The workflow publishes nothing, and a failed or inconclusive check blocks release acceptance.
There is no existing release-tag or release-PR workflow to extend, so the trigger is `workflow_dispatch`.

The [proof inventory](docs/verification/proofs.md) lists Kani, Verus, model checks, Miri, fuzz corpus replays, mutation testing, and each negative control.
The project prepares and runs those tools in pinned, bounded containers, including the additional Rust toolchains and SWI-Prolog.

## On-demand heavy checks

To inspect one verifier on GitHub, dispatch [Release check](.github/workflows/release-check.yml) with its name in `verifier`.
For example, run `gh workflow run release-check.yml --ref BRANCH -f verifier=quint`.
Read the result of the selected verifier job.
The workflow skips native tests, and `release-success` fails because the run covers only one verifier.
The focused job stops after 20 minutes.

Use `just proofs`, `just proofs --only STEP`, `just mutants`, and `just fuzz TARGET RUNS` when their results guide development.
These commands are outside the push and pull-request gates.
`just proofs-ci` remains a reduced on-demand inventory without mutation testing; it is not the release gate.

The project commands prepare and run their pinned Linux containers through `xtask::containers`.
Install a Docker engine with cgroup v2 controls, such as OrbStack on macOS.
The commands need no prebuilt image and no other tool.

```sh
mise x -- just proofs --plan
mise x -- just proofs --only kani
mise x -- just mutants
mise x -- just fuzz deck_scanner 20000
```

The runner limits image preparation and verification to one campaign, two CPUs, four GiB of memory, no swap, and 256 processes and threads.
The source stays read-only, the verification network is disabled, and each job owns its writable output.
A resource stop is inconclusive and supplies no passing evidence.
On a personal development machine, don't run Kani, Verus, Miri, cargo-fuzz, cargo-mutants, Z3, or another protected verifier natively.
The [container runner](docs/adr/bounded-container-verification.md) limits memory use during verification.
Use `just proofs --only STEP --plan` to check a verifier name without starting a container.
Use `just proofs --status` to inspect reservations and `just proofs --cleanup ID` to recover an interrupted campaign by its full reservation ID.
The separate `just proofs --self-check` exercises the container boundary, including an intentional memory-limit stop, and supplies no proof receipt.

The [decision record](docs/adr/run-heavy-verification-at-the-release-gate.md) explains the split and its costs.
