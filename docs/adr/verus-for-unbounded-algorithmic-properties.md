---
status: superseded
date: 2026-10-13
---
# Verify core rules with the standalone Verus driver

## Context

Kani checks splits of up to six parts.
The core accepts longer inputs without dependencies.
The [verification decision](one-verifier-per-class-of-property.md) supersedes the [standalone checks](https://github.com/34dipity/sivi/blob/575660d8938700142472a4969c0faace2b4710d5/docs/adr/verus-for-unbounded-algorithmic-properties.md).

## Decision

Run the standalone driver with `--no-cheating` on `crates/sivi-core/src/lib.rs`.
The `verus_keep_ghost` flag exposes the specifications to Verus without adding `vstd` to the core.
The [contracts](https://github.com/34dipity/sivi/blob/575660d8938700142472a4969c0faace2b4710d5/verification/obligations.toml) cover `fit` for differences that fit in `i64` and `split_point` for admitted lists of any length.

The [image build](https://github.com/34dipity/sivi/blob/575660d8938700142472a4969c0faace2b4710d5/xtask/proofs/rust/Dockerfile) checks the archive digest and installs Verus.
The [offline worker](https://github.com/34dipity/sivi/blob/575660d8938700142472a4969c0faace2b4710d5/xtask/src/verus.rs) checks the Rust toolchain and runs the installed driver.

## Alternatives

A larger Kani bound would still exclude longer inputs.
The [original download on first use](https://github.com/34dipity/sivi/blob/e245fcf07e92f7766ee244f5bc9942429664bbf8/docs/adr/verus-for-unbounded-algorithmic-properties.md) requires network access during verification.

## Consequences

The [specification](https://github.com/34dipity/sivi/blob/575660d8938700142472a4969c0faace2b4710d5/crates/sivi-core/src/length.rs) reads the public field of `Length`.
Changing Verus requires rebuilding the image.
[Native tests](one-kani-control-for-the-rule-suite.md) check fixed examples alongside the bounded Kani checks.

## Confirmation

Check the Verus version and commit in both reports.
Require successful verification of the core and rejection of the [false specification](https://github.com/34dipity/sivi/blob/575660d8938700142472a4969c0faace2b4710d5/xtask/proofs/verus-negative/src/lib.rs).
Reconsider the driver if the step checks miss a defect in a longer sequence.
