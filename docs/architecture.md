# Architecture

sivi compiles a Markdown deck to a PDF through the Typst compiler, driven in process.
Markdown carries content only.
Every visual decision lives in a theme whose slide masters declare typed slots.
When content does not fit, the compiler never shrinks or splits it; it reports a diagnostic with the source span, the measured numbers, and a computed change that would make it fit.

## Pipeline

```text
deck text ─ scan + parse ─> Deck ─ deck and front matter rules ─> Slides
          ─ binder, slot and master rules ─> BoundDeck
          ─ emit::typst_source(&Theme, &BoundDeck) ─> (TypstSource, Expected)
          ─ sivi_typst::compile_and_measure ─> Measurement
          ─ report::diagnose(&Theme, &BoundDeck, &Measurement) ─> Report
          ─ (no errors) sivi_typst::pdf ─> PdfBytes ─ publish ─> deck.pdf
```

Every arrow without a crate name is a pure function of `sivi-core`.
The adapters read files, run Typst, and write the PDF; they turn every fact into a value before the core sees it.
`Expected` lists the markers and the labelled boxes that the adapter must read back, so a missing one is an error and never a silent "fits".
`Measurement` names the box that holds each item, and the report compares the item with that box alone.

## Crates

| Crate | Depends on | Role |
| --- | --- | --- |
| `sivi-core` | nothing | Values in, values out. `#![no_std]`, no dependencies, the panic lints denied. |
| `sivi-markdown` | `sivi-core`, `comrak` | Deck scanning, CommonMark parsing, source spans, refusal of forbidden constructs. |
| `sivi-theme` | `sivi-core`, `toml`, `serde`, `ttf-parser` | Theme files into validated masters, with font metrics, and the catalog of installable families. |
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
