# Architecture

sivi compiles a Markdown deck to a PDF through the Typst compiler, driven in process.
Markdown carries content only.
Every visual decision lives in a theme whose slide masters declare typed slots.
When content does not fit, the compiler never shrinks or splits it; it reports a diagnostic with the source span, the measured numbers, and a computed change that would make it fit.

## Pipeline

A build that targets a file writes the PDF only after the layout checks pass.

```text
deck bytes ─ sivi_markdown::inspect ─> Inspected ─> Draft
deck + theme + exclusions ─ bind_for_preview ─> SlideLayouts + diagnostics
layouts ─ SlideLayouts::typst_source ─> Emitted
source + assets + fonts ─ sivi_typst::compile ─> Compiled
document + expected boxes ─ sivi_typst::measure ─> Measurement
layouts + Measured ─ SlideLayouts::diagnose ─> Vec<Diagnostic>
accepted pages + PDF settings ─ sivi_typst::export ─> PDF bytes ─ publish ─> deck.pdf
```

The [build](../crates/sivi/src/build.rs) reads the deck with [`sivi_markdown::inspect`](../crates/sivi-markdown/src/lib.rs).
It keeps slide numbers and link targets in a draft and marks which slides to skip during layout.
An invalid default master affects only slides that inherit it.
If the deck specifies a theme without a valid value, layout needs an explicit theme.
The strict `parse` entry point withholds the deck on any error.

The binder takes the draft's deck, the selected theme, and the positions of excluded slides.
Each [layout](../crates/sivi-core/src/bind.rs) borrows its content and master from the same deck and theme as a complete binding.
If a slide fails to parse or bind, the [emitter](../crates/sivi-core/src/emit.rs) writes only its page marker.
A link can still reach that page.
If the [image loader](../crates/sivi/src/assets.rs) can't read a deck image, the diagnostic points to the first bound slide that needs it.
The build drops every binding that needs the failed image and emits only a page marker for each affected slide.
A deck image and a theme decoration can share a relative path without sharing a file.
The compiler keeps the files that opened because an SVG on another slide can still refer to them.

The [compiler](../crates/sivi-typst/src/compile.rs) keeps offsets in the generated source separate from offsets in image files.
If the decoder rejects a file, the build matches its virtual path or the path in the generated `image` call to one of the emitted images.
It reports `E0606` once per image on the first bound slide that uses it.
The diagnostic points to the image block for a deck image and identifies a decoration as part of the theme.
The build reuses the files and fonts to measure the remaining slides.
Each retry must remove at least one binding.
An error outside the known images still stops compilation with `E0901`.

The [layout report](../crates/sivi-core/src/report.rs) looks up each binding by its original position.
Only a deck with every slide bound can produce a `BoundDeck`.

The [binding](adr/bindings-borrow-the-deck-and-theme.md) borrows the deck and theme for one build.
Each slide keeps its master, and each region keeps its slot and the blocks it holds in reading order.
Rust callers can emit the same source again with `bound.typst_source()`.
The layout check takes the expected boxes and the measurement together in `Measured`.
The [preview](adr/keep-a-page-for-each-slide-when-reporting-errors.md) keeps each slide's number and shows the pages Typst measured, even when other slides failed.
Only pages from a build without errors can reach the output step.
The [gallery](../crates/sivi/tests/gallery.rs) uses `judge`, which withholds the pages if any error precedes export.
The binding ends with the build.

The core receives data from the adapters and returns its decisions as values.
The adapters read files, run Typst, and write the PDF.
`Expected` lists the markers and the labelled boxes that the adapter must read back, so a missing one is an error and never a silent "fits".
`Measurement` names the box that holds each item, and the report compares the item with that box alone.

### Rust API for a bound deck

Methods on the binding replace the free functions `emit::typst_source` and `report::diagnose`.
Follow the references to inspect each selection in order.
Use `&slide.regions` to visit the slots of a borrowed slide.

```text
bound
├─ deck()      → &Deck
├─ theme()     → &Theme
└─ slides()    → &[BoundSlide]
   ├─ source() → &Slide
   ├─ master() → &Master
   └─ regions  → Vec<BoundRegion>
      ├─ slot()   → &Slot
      └─ blocks() → &[&Block]
```

Measurement labels identify positions within one build.
Pair `Expected` and `Measurement` from the same emission in `Measured` before calling `bound.diagnose(measured)`.

## Crates

| Crate | Depends on | Role |
| --- | --- | --- |
| `sivi-core` | nothing | Values in, values out. `#![no_std]`, no dependencies, the panic lints denied. |
| `sivi-markdown` | `sivi-core`, `comrak` | Deck scanning, CommonMark parsing, source spans, refusal of forbidden constructs. |
| `sivi-theme` | `sivi-core`, `toml`, `serde`, `ttf-parser` | Theme validation, face selection by family, weight, and style, and the catalog of installable families. |
| `sivi-typst` | `sivi-core`, `typst` | The Typst `World`, bundled fonts, compilation, measurement read-back, frame walk, PDF export, and the raster pages a gallery or a preview shows. |
| `sivi` | all of the above, `clap`, `annotate-snippets`, `serde_json`, `sha2`, `ureq` | The command line, file reads, diagnostics rendering, atomic publication, and the font library with its one network owner. |
| `xtask` | `sivi-core`, `sivi-markdown`, `sivi-theme` | The gates and the generators, among them the font catalog. |

Each effect has one owner in `sivi`: `io.rs` reads files, `publish.rs` writes them, `output.rs` reaches the streams, `net.rs` reaches the network for `sivi fonts install` alone, and under `ui/` the terminal owner takes the terminal and the opener starts the host's viewer, for `sivi ui` alone.
The interface decides nothing: every key, build result, file change, and tick goes through `ui_rules::step` in the core, and the shell carries out the one effect each step asks.
A build never touches the network; a family the library lacks is a diagnostic that names the installing command.

`cargo xtask structure` refuses a dependency of the core, a `std` path in the core, a weakened deny list, a rule module outside the core, a protocol step outside `binder.rs`, and a dependency against the direction above.

## Gates

| Command | Runs |
| --- | --- |
| `cargo xtask check` | rustfmt, taplo, typos, clippy and rustdoc with warnings denied, `structure`, the bundled fonts and code themes, the decision records, every comparison of `cargo xtask gen --check`, actionlint and zizmor, nextest, cargo-deny, cargo-audit with the advisories of a pinned commit |
| `cargo xtask check --staged` | The quick subset over the staged files |
| `cargo xtask proofs` | The [verifiers and negative controls](verification/proofs.md) for the [obligation manifest](../verification/obligations.toml) |
| `cargo xtask push-check` | `check` on the current host, with no heavy verification |
| `cargo xtask advisories` | cargo-audit with the newest advisories, once a week and at the release gate |
| `just release-check` | `check`, `advisories`, `proofs --self-check`, and every verifier, including mutation testing |

The fast gate runs the [publication tests](../crates/sivi/src/publish.rs) on an in-memory file system.
Pull-request CI repeats only the fast gate on `ubuntu-26.04`.
The `required` job judges the results in the workflow itself, without a checkout or a build.
The [release workflow](../.github/workflows/release-check.yml) splits the candidate checks into independent jobs.
Each Rust verification job builds the [target stage](adr/independent-verifier-stages.md) for its verifier and shares the worker recipe.
Quint uses a separate image.
Each verifier has a [time budget](adr/one-budget-per-verifier.md) that starts when the image is ready.
The workflow adds native macOS and Windows tests and requires every job to pass before `release-success` can qualify a candidate.
It publishes nothing.
[Contributing](../CONTRIBUTING.md) describes the triggers and bounded local commands, and [the decision record](adr/run-heavy-verification-at-the-release-gate.md) records the boundary.

`lefthook.yml` runs `just check-staged` before a commit, two checks over its message, and `just push-check` before a push.
