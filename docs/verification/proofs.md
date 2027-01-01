# Proofs

`cargo xtask proofs` discharges every obligation of `verification/obligations.toml` and refuses each verifier's fixture under `xtask/proofs/`.
The [verification decision](../adr/one-verifier-per-class-of-property.md) assigns each class of property to a verifier.
The complete inventory runs at the [release gate](../../.github/workflows/release-check.yml), including mutation testing, and on demand through the [bounded local route](../../CONTRIBUTING.md#on-demand-heavy-checks).
Push hooks and pull-request CI run only the fast gate.
The [focused workflow](../../CONTRIBUTING.md#on-demand-heavy-checks) runs one verifier without qualifying a release.
Unrun heavy checks remain unverified until a candidate run supplies their evidence.

The [structure check](../../xtask/src/structure.rs) compares the manifest with the Kani harnesses in each rule module.
The staged check and the Kani worker use the same comparison.
Both checks reject an empty set of rule modules.
Each rule module needs one Kani declaration.
The [native tests](../adr/one-kani-control-for-the-rule-suite.md) check fixed inputs.
Each rule module must define an enabled `rejects_*` unit test.
The check excludes ignored tests and tests inside `#[cfg(kani)]` modules.
Each harness needs a contract, an input domain, and a bound.
Reviewers check whether each description matches the proof.

The [tool manifest](../../verification/tools.toml) pins the releases, base images, and archive checksums.
The [builder and worker](../adr/verification-tools-from-one-manifest.md) use the same pins.
Renovate proposes updates for review.
For base images, update the `FROM` instructions and the manifest together.
The native tests require identical image names, tags, and digests.
When a release changes, check its archive checksum and any required Rust toolchain.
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

[Split decisions](../../crates/sivi-core/src/split_rules.rs) accept a slice or an [exact-size iterator](https://doc.rust-lang.org/core/iter/trait.ExactSizeIterator.html) of nondecreasing bottom edges.
Kani checks one step at every index and checks complete sequences through six units.
The [loop bound](https://model-checking.github.io/kani/tutorial-loop-unwinding.html) limits the sequence claim.
A native test uses 131,073 units and checks how much input remains after each stop.
Long examples leave other lengths unproved.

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
In each comparison section, a long list fits the grammar if its depth stays within the limit.
Quint must find a run that admits a long list and one that refuses a list beyond the depth limit.
A synthetic master adds a subtitle and a flow slot that can still accept a block when its follower refuses it.
For each master, the replay requires all slot bindings, section labels, reachable refusal reasons, and possible values of `binder::unfilled`.
For [E0303](../diagnostics.md#e0303), the model distinguishes a missing section heading from a kind that the current section or the flow rejects.
The replay checks the section number on a missing heading and checks that the state stays unchanged after a refusal.
All three masters have a title slot, so a separate Rust test covers a master without one.
The probe must agree with the binder until its final block.
The binder must refuse the final block at capacity and reproduce the model's decision when the test removes the block limits.
The [interface replay](../../crates/sivi/tests/ui_replay.rs) checks traces from the [interface model](../../specs/ui.qnt) through `ui_rules::step`.
The interface must keep quitting one key away, run one build at a time, and keep every selection within its count.

## What each rule module proves

### Layout

`fit_rules` checks excess and monotonicity over all signed lengths and nonnegative tolerances.
It also checks both ends of boxes within `BOUND` and the exact difference between page counts.
`split_rules` checks one split decision at every index and the longest fitting prefix through six units.
`geometry_rules` checks three regions in either layer.
Each region must have area and fit the page.
Overlap is symmetric and a backdrop can lie under any region.
Two front regions must never overlap.

The [column grid](../../crates/sivi-core/src/layout_rules.rs) needs at least one millipoint per column after margins and gutters.
For twelve columns, Kani checks both margins and an arbitrary pair of adjacent columns.
The pair keeps one gutter, and a region covering both columns preserves their outer edges.
The left column has the same width as the right column or one more millipoint.
The proof covers page widths from 0 to 65,535 millipoints and margins and gutters from 0 to 255 millipoints.
Native tests check other column counts and the limits of signed lengths.

### Input

`escape_rules` round-trips each character without exposing raw control characters or quotes.
`softbreak_rules` removes a soft break exactly between two East Asian characters.
`deck_rules` classifies separators, code fences, key-value pairs, blanks and content on lines of up to six bytes.
It checks matching fence closures and cell counts under GitHub Flavored Markdown.
`front_matter_rules` checks language tags, identifiers through seven bytes, and the permitted context for each key.
For every ten-byte input, Kani compares the date parser with a separate check of the digits, separators, and last day of each month.
The check for February 29 uses the last two digits of the year, or the first two in a century year.
`subset_rules` checks membership in the Markdown subset for every node kind and rejects raw markup.

### Themes

`theme_rules` checks consecutive section numbers without repeats and follows slot references to termination or a named fault for three slots.
It checks that each backdrop holds one image in a flow slot and that the line pitch accommodates the font.
`slot_rules` admits blocks exactly when the kind and measures fit.
For three slots, the follower of the last slot takes priority over the first flow slot.
`master_rules` checks edit distance for names through four bytes.
The distance stays symmetric and reaches zero only for equal names.
It lies between the length difference and the length of the longer name.

### Color

`mark_rules` checks that alpha rounds to the nearest byte and never decreases from clear to solid.
`color_rules` checks a rising light table, channel round trips, and luminance from zero to one.
Contrast ranges from 1 to 21 and equals 1 for equal luminances.
Channel blends stay between their inputs and match each endpoint at the corresponding opacity limit.
`palette_rules` checks harmony within a turn from the seed, at most three families, and symmetric hue distances of at most half a turn.
Three hues within the span of the first form one family.

### Publication and interaction

`publish_rules` checks sync before rename, termination from each stage, and cleanup on failure.
`home_rules` checks that the first usable variable determines the directory and the suffix for each host.
The cases include unset, empty, and populated variables.
`ui_rules` requires terminal input and output before opening.
It checks that quitting persists, builds never overlap, and selections remain valid after every event in every state.

### Native checks

Native tests check contrast symmetry and the Oklab representation of gray.
The root searches exceed the solver budget.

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

Each target must finish without a panic.

`deck_scanner` checks that `sivi_markdown::scanner::parse` returns the same result on each run and each slide covers its exact line span.
`front_matter` requires a diagnostic when `sivi_core::front_matter::parse` rejects input.
`markdown_ir` checks that `sivi_markdown::parse` returns consistent results, numbers slides in order, and withholds the model exactly on error.

`theme_units` checks that `sivi_theme::units::parse` reads a printed unit back to the same value.
`theme_toml` checks that `sivi_theme::parse` returns consistent results and either supplies masters with slots or reports a diagnostic.

`image_header` checks that `sivi_core::image::dimensions` reads the same dimensions twice and requires more than a signature to report pixels.
`schemes_toml` checks deterministic results from `sivi_theme::schemes::parse`, lookup by slug, `#rrggbb` colors, and a reason for each rejection.

The [Typst boundary](typst-boundary.md) describes the layout assumptions and their tests.
