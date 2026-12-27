# Proofs

`cargo xtask proofs` discharges every obligation of `verification/obligations.toml` and refuses each verifier's fixture under `xtask/proofs/`.
The [verification decision](../adr/one-verifier-per-class-of-property.md) assigns each class of property to a verifier.
The complete inventory runs at the [release gate](../../.github/workflows/release-check.yml), including mutation testing, and on demand through the [bounded local route](../../CONTRIBUTING.md#on-demand-heavy-checks).
Push hooks and pull-request CI run only the fast gate.
The [focused workflow](../../CONTRIBUTING.md#on-demand-heavy-checks) runs one verifier without qualifying a release.
Unrun heavy checks remain unverified until a candidate run supplies their evidence.

The [structure check](../../xtask/src/structure.rs) compares the manifest with the Kani harnesses and Verus specifications in each rule module.
The staged check and the Kani worker use the same comparison.
Both checks reject an empty set of rule modules.
Each rule module needs one Kani declaration.
The [native tests](../adr/one-kani-control-for-the-rule-suite.md) check fixed inputs.
Each rule module must define an enabled `rejects_*` unit test.
The check excludes ignored tests and tests inside `#[cfg(kani)]` modules.
Each harness needs a contract, an input domain, and a bound.
Every Verus specification needs a contract.
Reviewers check whether each description matches the proof.

The [tool manifest](../../verification/tools.toml) pins the releases, base images, and archive checksums.
The [builder and worker](../adr/verification-tools-from-one-manifest.md) use the same pins.
Renovate proposes updates for review.
For base images, update the `FROM` instructions and the manifest together.
The native tests require identical image names, tags, and digests.
When a release changes, check its archive checksum and any required Rust toolchain.
For Verus, also check the full commit ID.
Run the affected verifiers before merging.

The [Rust recipe](../../xtask/proofs/rust/Dockerfile) has a [build stage for each verifier](../adr/independent-verifier-stages.md).
The worker stage builds `xtask` and fetches the locked crates for all six workspaces.
Each verifier stage copies the worker and its registry after installing its tools.
The container checks use the `boundary` stage without installing a verifier.
The image tag changes with the selected stage, the build inputs, or the tool pins.
Editing a project guide leaves the tag intact.
The runner still compares the full source digest after each verifier finishes.

For a Quint dependency update, inspect the full lockfile change.
Run `sha256sum xtask/proofs/quint/package-lock.json` and update `LOCK_SHA256` in the tool manifest.
The native tests and image build compare the lockfile bytes with the recorded checksum.
Run the hosted Quint check before merging the update.

Kani checks each rule module's symbolic harnesses and declared covers.
The [negative fixture](../../xtask/proofs/kani-negative/src/lib.rs) must fail on `NEGATIVE_FIXTURE_CONTROL`.
Verus checks the functions listed under `verus` for inputs of any size with `--no-cheating`.
The specification in `xtask/proofs/verus-negative` states the opposite of its function.

Quint checks binder and interface invariants, state counts, witnesses, and traces.
The negative controls are `binder_probe` and `ui_probe`.
Miri checks dependencies of the Markdown and theme parsers.
The fixture in `xtask/proofs/miri-fixture` reads past a slice.

The cargo-fuzz worker replays the committed corpus of each target in `fuzz/`.
The corpus in `xtask/proofs/fuzz-fixture` makes the fixture panic.
The cargo-mutants worker must catch every viable mutant in `sivi-core`, `sivi-markdown`, and `sivi-theme`.
The test in `xtask/proofs/mutants-fixture` has no assertions.

The mutation worker runs one campaign per package with the package's own tests.
The generator check and the light-table proof cover the generated color tables, so the worker excludes them.

The runner records container identities, resource limits, and exit states under `target/proofs/containers/`.
A worker checks the [`oom_kill` counter](https://docs.kernel.org/admin-guide/cgroup-v2.html#memory-interface-files) after its command finishes.
If the kernel killed a child process to reclaim memory, the verifier supplies no verdict.
Read the [workflow runs](https://github.com/34dipity/sivi/actions/workflows/release-check.yml) for candidate results.

Miri runs the two parsers under the [nextest profile](../../.config/nextest.toml) with one test thread and a two-minute limit per test.
The native suite covers the core and all parser cases.
Miri skips large deck tests and expensive tests for themes, color schemes, bundled fonts, and the font catalog.
The separate fixture must report undefined behavior in `past_the_end`.

The mutation worker reads [the selected mutants and the outcomes](https://github.com/sourcefrog/cargo-mutants/blob/v27.1.0/book/src/mutants-out.md) for each package and the fixture.
It requires a passing baseline and one outcome for every selected mutant.
The counts and [exit code](https://mutants.rs/exit-codes.html) must agree.
A timeout, an unfinished report, or missing results stop the run.
The package tests must catch at least one mutant and miss none.
The summary counts mutants that failed to compile as unviable.
The negative fixture must miss at least one mutant.
The workflow keeps `mutants.json` and `outcomes.json` with the container logs.

Use `--only mutants` with `--package PACKAGE` to select one package or `--base COMMIT` to select [changed lines](https://mutants.rs/in-diff.html).
Combine both filters to check changed lines in one package.
The host compares the full commit ID with tracked Rust files in the working tree.
The host rejects unknown commits, untracked Rust files in the selected packages, and comparisons without Rust changes.
The plan lists the base commit and the packages with changes.
The offline worker reads the patch from the job directory and applies it only to the selected packages.
The negative fixture always runs without filters.
Every selected package must yield at least one viable mutant.

The `TLC` model checker must confirm `safe` in every reachable state of both Quint models and match the recorded state counts.
The offline image must witness every outcome and reproduce the committed traces.
The checker must refute `binder_probe` without capacities and `ui_probe` without its build guard.
The [binder replay](../../crates/sivi/tests/binder_replay.rs) checks traces from the [binding model](../../specs/binder.qnt) through `binder::step`.
The replay reads the `figure` and `comparison` masters from the plain theme.
A synthetic master adds a subtitle and a flow slot that can still accept a block when its follower refuses it.
For each master, the replay requires all slot bindings, section labels, refusal codes, and possible values of `binder::unfilled`.
The probe must agree with the binder until its final block.
The binder must refuse the final block at capacity and reproduce the model's decision when the test removes the block limits.
The [interface replay](../../crates/sivi/tests/ui_replay.rs) checks traces from the [interface model](../../specs/ui.qnt) through `ui_rules::step`.
The interface must keep quitting one key away, run one build at a time, and keep every selection within its count.

## What each rule module proves

| Module | Bounded Kani proofs | Unbounded Verus proofs |
| --- | --- | --- |
| `fit_rules` | `fit` overflows exactly when the excess passes the tolerance, over every length within `BOUND`; a smaller measurement fits wherever a larger one fits; `overrun` adds up exactly the distances beyond the ends of a room, over every box within `BOUND`; `pages` names the exact difference | `fit` reports `Fits` exactly when the excess is within the tolerance |
| `split_rules` | the longest fitting prefix for up to six parts | the longest fitting prefix for any number of parts |
| `geometry_rules` | three regions in either layer: a layout is valid exactly when no region is degenerate or outside and no two front regions overlap, so a backdrop may lie under anything; overlap is symmetric | — |
| `escape_rules` | every character's spelling reads back to the character and holds no raw control character or quote | — |
| `softbreak_rules` | a soft break vanishes exactly between two East Asian characters, for every pair | — |
| `deck_rules` | a line is a separator, a code fence, a key and value, a blank, or content exactly as the deck format says; a fence closes only with its marker at its length or more; a table row declares its cells as GFM counts them, for lines of up to six bytes | — |
| `front_matter_rules` | identifiers, dates, and language tags follow their grammars, complete for dates and tags and up to seven bytes for identifiers; every key is allowed exactly where it belongs | — |
| `subset_rules` | what passes is exactly the Markdown subset, and raw markup never does, for every node kind | — |
| `theme_rules` | section numbers are one to their count each once; a `follows` chain ends inside its master or the fault is named, for three slots; a backdrop is exactly a flow slot of one image, over every binding, set of kinds, and capacity; a line box fits exactly when the pitch covers the face | — |
| `slot_rules` | a slot admits a block exactly when the kind and every measure fit; the follower of the last slot comes first and the first flow slot otherwise, for three slots | — |
| `master_rules` | the edit distance is zero only between equal names, symmetric, and bounded, for names of up to four bytes | — |
| `publish_rules` | Kani checks the order of sync and rename, termination from each stage, and cleanup on failure. | None |
| `home_rules` | the data directory stands on the first usable variable in precedence, with the tail its base owns, and an empty variable never names a directory, for every combination of unset, empty, and set variables on either kind of host | — |
| `mark_rules` | an opacity has an alpha exactly within clear to solid, the byte nearest to the exact scaling, never decreasing as the opacity grows, with clear and solid at the ends, for every pair of opacities | — |
| `color_rules` | the light table rises and every channel reads back; every color has a luminance within one; the ratio of any two luminances lies from one to twenty-one and is one for equal luminances; a channel over another lies between the two and is either one at the ends; the symmetry of a contrast and the Oklab form of every gray are held by tests, since the root searches lie beyond the solver's budget | — |
| `palette_rules` | the hues of every harmony lie within the turn, start at the seed, read as the harmony says, and form at most three families; three hues form at least one family and at most three, one when they lie within the span | — |
| `ui_rules` | both streams must be terminals before the interface opens; the quit key leaves every state quitting; a build starts only when none runs or the one that ran has ended; every selection stays within its count after every event, over every state and event | — |

The [publication tests](../../crates/sivi/src/publish.rs) interrupt the file operations after creation, writing, sync, and rename.
The target holds the old bytes until the rename and the complete replacement afterward.
Tests for ordinary failures also check cleanup.

The [conversion tests](../../crates/sivi-typst/src/convert.rs) check both endpoints, their nearest floating-point neighbors, and both infinities.
They check ties of half a millipoint and the fit decision on either side of the tolerance.
The tests sample the conversion before the integer rules apply.

The [frame tests](../../crates/sivi-typst/tests/boundary.rs) assign each item to its innermost label and reject duplicate markers.
The [geometry rules](../../crates/sivi-core/src/geometry_rules.rs) still check for overlapping front regions.
The [theme rules](../../crates/sivi-core/src/theme_rules.rs) require consecutive section numbers and chains of followers that end in the same master.
Unit tests exercise both rules, and the Kani manifest retains both harnesses.

The [native theme tests](../../crates/sivi/tests/theme_decisions.rs) check all 65,601,536 combinations of two channel values and an opacity in thousandths.
They compare the result with the exact value and require ties to round up.
For lists of up to three slots, they check all 156 combinations of no target, indices 0 through 2, and `usize::MAX`.
The tests record each visited slot to identify a cycle and compare the first fault with the result of `follows_fault`.
The Kani harnesses still check the channel bounds and whether a chain ends.

## What the fuzz targets replay

The [Cargo manifest](../../fuzz/Cargo.toml) must list each target source by name and path.
The [native tests](../../crates/sivi/tests/parser_corpus.rs) and the worker require at least one target and a corpus file for each target.
Both call the same [parser checks](../../fuzz/fuzz_targets/).
When adding a target, include its name in a native test group and [register its check](../../fuzz/replay.rs).
The worker replays the product inputs before checking the fixture panic.

| Target | Entry point | Properties |
| --- | --- | --- |
| `deck_scanner` | `sivi_markdown::scanner::parse` | no panic; every slide's text covers exactly the lines it spans; the scan is deterministic |
| `front_matter` | `sivi_core::front_matter::parse` | no panic; a refusal names a diagnostic |
| `markdown_ir` | `sivi_markdown::parse` | no panic; the model is withheld exactly on an error; slides are numbered in order; the parse is deterministic |
| `theme_units` | `sivi_theme::units::parse` | no panic; a unit that reads prints back to text that reads to the same unit |
| `theme_toml` | `sivi_theme::parse` | no panic; a theme that loads has masters with slots; a refusal names a diagnostic; the load is deterministic |
| `image_header` | `sivi_core::image::dimensions` | no panic; a header reads the same twice; a header that names pixels holds more than a signature |
| `schemes_toml` | `sivi_theme::schemes::parse` | no panic; every accepted entry is found by its slug and spells its colors as `#rrggbb`; a refusal names a reason; the read is deterministic |

The Typst layout engine is an external boundary; `docs/verification/typst-boundary.md` lists the assumptions and the tests that keep them.
