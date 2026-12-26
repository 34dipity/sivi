---
status: amended
date: 2026-10-13
---
# Verify core rules with the standalone Verus driver

## Context

Kani checks splits of up to six parts.
The core accepts longer inputs and must stay free of dependencies.

## Decision

Run the standalone driver with `--no-cheating` on `crates/sivi-core/src/lib.rs`.
The `verus_keep_ghost` flag exposes the specifications to Verus without adding `vstd` to the core.
The [contracts](../../verification/obligations.toml) cover `fit` for differences that fit in `i64` and `split_point` for admitted lists of any length.

The [image build](../../xtask/proofs/rust/Dockerfile) checks the archive digest and installs Verus.
The [offline worker](../../xtask/src/verus.rs) checks the Rust toolchain and runs the installed driver.

## Alternatives

A larger Kani bound would still exclude longer inputs.
The [original download on first use](https://github.com/34dipity/sivi/blob/e245fcf07e92f7766ee244f5bc9942429664bbf8/docs/adr/verus-for-unbounded-algorithmic-properties.md) requires network access during verification.

## Consequences

The [specification](../../crates/sivi-core/src/length.rs) reads the public field of `Length`.
Changing Verus requires rebuilding the image.
[Native tests](one-kani-control-for-the-rule-suite.md) check fixed examples alongside the bounded Kani checks.

## Confirmation

Check the Verus version and commit in both reports.
Require successful verification of the core and rejection of the [false specification](../../xtask/proofs/verus-negative/src/lib.rs).
Revisit the [division of work](one-verifier-per-class-of-property.md) when Kani covers the iteration step and the full range of lengths.
