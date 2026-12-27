# Engineering rules

Every rule here removes a class of bugs.
The table holds the rules that this repository enforces with the compiler, a lint, a gate, a test, or a hook.
The section after the table distinguishes machine-wide checks from rules that rely on review.
When a new class of bug appears, the fix adds a rule here, not only a patch.

## Enforced rules

| Rule | Bug class it removes | Enforced by |
| --- | --- | --- |
| Every decision lives in `sivi-core`, which reaches no dependency, no standard library, and no effect | A decision that depends on a file, a clock, or an environment, which no proof can cover | `cargo xtask structure` and the workspace lint policy |
| Lengths in the core are integer millipoints, converted once at the Typst boundary with a range check | Float comparisons that differ by host, and silent truncation | `Length` in `sivi-core` and the single `#[expect(clippy::as_conversions)]` in `sivi-typst` |
| Each `*_rules.rs` module needs a Kani harness and a [native example](adr/one-kani-control-for-the-rule-suite.md) | Missing proof or regression test | `cargo xtask structure` |
| The binary reaches the network in `net.rs` alone, for `sivi fonts install`, and compares every fetched file with the digest in the catalog | A build whose output depends on what a server answered today | The lint policy, which disallows every other `ureq` entry point, and `cargo xtask fonts verify` |
| The manifest gives each proof a scope | Stale declarations | `cargo xtask structure` and `cargo xtask proofs` |
| Every verifier refuses a false claim before its result counts | A tool error or an empty run read as a pass | `cargo xtask proofs` with the fixtures under `xtask/proofs/` |
| Replay each parser corpus | Parser regression | `just check` and `just proofs` |
| Each effect has one owner, and only its private `raw` module calls the reserved API | Effects scattered where no policy applies | Clippy `disallowed-methods`, `disallowed-macros`, and `disallowed-types` |
| Every caller matches an error and never turns it into absence | A failure mistaken for "nothing there" | `disallowed-methods` on `Result::ok`, `unwrap_or`, `Path::exists`, and similar |
| Every match is exhaustive | A new variant that takes a default path unnoticed | `clippy::wildcard_enum_match_arm` |
| No decision reads the wall clock | Output that differs by the day of the build | `disallowed-methods` on `SystemTime::now` and `Instant::now`, with the PDF date read from `SOURCE_DATE_EPOCH` |
| Standard output carries only the PDF bytes or the JSON document | A stray line that corrupts the document a caller reads | `disallowed-macros` on `print!` and `println!`, and `disallowed-methods` on `io::stdout` |
| Lint exceptions use `#[expect]` with a reason | Suppressions that outlive their cause | `allow_attributes`, `allow_attributes_without_reason`, and `unfulfilled_lint_expectations`, all denied |
| A commit that fixes a defect stages a test | The same bug returning in a rewrite | The `commit-msg` hook, which runs `cargo xtask commit-msg` |
| A durable decision is a dated record named by its decision | A decision that lives only in a conversation, and numbered records that collide between branches | The record gate inside `cargo xtask check` |
| Each test runs in its own process | Shared state between tests that passes only in one order | `cargo nextest` in every gate |
| The output of every fixture is a snapshot | A verdict, a number, or a wording that changes unnoticed | `crates/sivi/tests/snapshots.rs` and `crates/sivi/tests/geometry.rs`, reviewed with `just snapshots` |
| A generated file matches what its generator writes | A catalog, a table, or a trace that contradicts its source | `cargo xtask gen --check` inside `cargo xtask check`, and `cargo xtask proofs` for the Quint traces |
| A documentation link names an item that exists | A reader sent to an item someone renamed or removed | `cargo doc` with warnings denied inside `cargo xtask check` |

The [PDF structure tests](../crates/sivi/tests/decks.rs) check the reading order of slide content.
Page numbers and decorative graphics must stay out of the structure, even when a slide contains the same number or image.

## Machine-wide checks and review

Some development machines provide a structural catalog outside the repository.
The `core-bare-text` rule checks that public core functions return named types, so no caller has to parse text to recover a result.
The `magic-number` and `hard-coded-location` rules look for numbers, URLs, and paths that need named constants.
The parser check looks for a fuzz target for each parser, with the target named in `assure.toml`.
Reviewers check the same rules on machines without the catalog.

Three rules rely on review on every machine.
Every diagnostic has a fixture deck or theme that earns it.
Each verifier checks the class of properties that [the portfolio record](adr/one-verifier-per-class-of-property.md) assigns to it.
The test of a fix fails without the fix.

`cargo xtask gen --check` compares the README and the license files with `repository.toml` where the `dotfiles` command exists.
Elsewhere it reports that step as skipped.

## Effects

An effect is anything the program does outside its own memory: files, processes, the clock, and standard output.
The lints forbid the standard library's entry points for each effect.
The one module that owns an effect wraps those entry points in a private module named `raw`.
Each function of `raw` forwards in a single statement, and the first attribute of `raw` expects the reserved lints.
Everything outside `raw` stays fully linted.

| Effect | Owner |
| --- | --- |
| Reading deck, theme, font, and image files | `sivi::io` |
| Writing the PDF and an installed font | `sivi::publish` |
| Standard output | `sivi::output` |
| Fetching a font file | `sivi::net` |
| Taking the terminal | `sivi::ui::terminal` |
| Starting the host's viewer | `sivi::ui::opener` |
| Reading and writing files in the gates | `xtask::fs` |
| Child processes in the gates | `xtask::tool` |
| Fetching a file for a generator | `xtask::font_catalog` |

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
