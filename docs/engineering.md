# Engineering rules

When a defect exposes a missing rule, record the rule, the failure it prevents, and the check that enforces it.

## Enforced rules

### Decisions and effects

Keep decisions in `sivi-core`.
The workspace lints and `cargo xtask structure` keep dependencies, the standard library, and effects out of the core so a proof can cover each decision.
To avoid host-dependent rounding and silent truncation, `Length` stores integer millipoints.
The Typst adapter checks the range before the only conversion that needs `#[expect(clippy::as_conversions)]`.

Each effect belongs to one module.
Clippy's `disallowed-methods`, `disallowed-macros`, and `disallowed-types` reserve access to the relevant APIs for its private `raw` module.
Only `net.rs` can use `ureq`, and only `sivi fonts install` needs the network.
The installer compares downloads with the catalog to keep remote changes out of builds.
Run `cargo xtask fonts verify` to check the catalog.

Match errors explicitly.
To distinguish absence from failure, `disallowed-methods` covers methods such as `Result::ok`, `unwrap_or`, and `Path::exists`.
The `clippy::wildcard_enum_match_arm` lint forces callers to handle new variants.
Use `#[expect]` with a reason for each lint exception.
The workspace denies `allow_attributes`, `allow_attributes_without_reason`, and `unfulfilled_lint_expectations` so exceptions expire with their causes.

Builds use `SOURCE_DATE_EPOCH` for the PDF date.
The lint policy rules out `SystemTime::now` and `Instant::now` to keep the result reproducible.
The policy restricts `print!`, `println!`, and `io::stdout` so stray output can't corrupt PDF or JSON data.

### Tests and proofs

The `commit-msg` hook runs `cargo xtask commit-msg` to require a staged test for each fix.
The test catches a recurrence.
Every test gate uses `cargo nextest` to isolate tests in separate processes.
Replay the parser corpora with `just check` and `just proofs` to catch regressions.

Every `*_rules.rs` module needs a Kani harness and a [native example](adr/one-kani-control-for-the-rule-suite.md).
The manifest specifies the scope of each proof.
Both `cargo xtask structure` and `cargo xtask proofs` check the declarations.
Each verifier must reject a false claim in `xtask/proofs/` so an empty run or a tool error can't count as a pass.

The [snapshot tests](../crates/sivi/tests/snapshots.rs) check diagnostic wording and compare the active codes with the codes that deck fixtures, theme fixtures, and temporary examples produce.
Each exception names the failure a fixture can't reliably trigger.
An example for an exception fails the check.
The [geometry tests](../crates/sivi/tests/geometry.rs) detect changes to measurements.
Review changes to either set of snapshots with `just snapshots`.

The [PDF structure tests](../crates/sivi/tests/decks.rs) check the reading order of slide content.
Page numbers and decorative graphics must stay out of the structure, even when a slide contains the same number or image.

### Records and generated files

Record durable decisions in dated files named for the decision to avoid numbering conflicts between branches.
The record check runs in `cargo xtask check`.
The same command runs `cargo doc` with warnings denied to catch broken references and `cargo xtask gen --check` to catch stale generated files.
Use `cargo xtask proofs` to check the Quint traces.

## Machine-wide checks and review

Some development machines provide a structural catalog outside the repository.
The `core-bare-text` rule checks that public core functions return named types, so no caller has to parse text to recover a result.
The `magic-number` and `hard-coded-location` rules look for numbers, URLs, and paths that need named constants.
The parser check looks for a fuzz target for each parser, with the target named in `assure.toml`.
Reviewers check the same rules on machines without the catalog.

Three rules rely on review on every machine.
Check whether the example for each diagnostic demonstrates the intended condition and whether each exception has a sound reason.
Each verifier checks the class of properties that [the portfolio record](adr/one-verifier-per-class-of-property.md) assigns to it.
The test of a fix fails without the fix.

`cargo xtask gen --check` compares the README and the license files with `repository.toml` where the `dotfiles` command exists.
Elsewhere it reports that step as skipped.

## Effects

Effects include file access, child processes, clock reads, and writes to standard output.
The lints forbid the standard library's entry points for each effect.
The one module that owns an effect wraps those entry points in a private module named `raw`.
Each function of `raw` forwards in a single statement, and the first attribute of `raw` expects the reserved lints.
Everything outside `raw` stays fully linted.

Use `sivi::io` to read decks, themes, fonts, and images.
Use `sivi::net` to fetch fonts and `sivi::publish` to write font files and PDFs.
Send standard output through `sivi::output`.
In the interface, `sivi::ui::terminal` controls the terminal and `sivi::ui::opener` starts the system viewer.

The checks use `xtask::fs` for files and `xtask::tool` for child processes.
Generators use `xtask::font_catalog` to fetch files.

## Verification

`just check` runs the lints, the structure gate, the record gate, the tests, and the dependency checks.
`just push-check` runs the same fast gate before a push, and pull-request CI runs it on one pinned Linux runner.

The release workflow runs the checks in `just release-check` across independent jobs.
The jobs add the newest advisories, a check of the container boundary, and the full inventory with Miri, fuzz corpus replays, and mutation testing.
Miri checks parser dependencies through the tests of `sivi-markdown` and `sivi-theme`.
The native suite still runs every core test.
The [worker module](../xtask/src/worker.rs) defines the resource limits and distinguishes a refusal from an incomplete run.
The workflow also runs the native tests on macOS and Windows.

`just proofs`, `just mutants`, and `just fuzz` stay available on demand, and `just proofs-ci` runs a reduced inventory without mutation testing.
These commands prepare and run pinned, bounded containers, as [Contributing](../CONTRIBUTING.md) describes.
