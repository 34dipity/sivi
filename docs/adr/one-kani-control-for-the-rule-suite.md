---
status: accepted
date: 2026-12-26
---
# Check fixed rule examples in unit tests and keep one negative Kani fixture

## Context

The [rule manifest](https://github.com/34dipity/sivi/blob/439ada3de719d893c8dae6df86074415507470a0/verification/obligations.toml) pairs 38 symbolic harnesses with 17 false claims on fixed inputs.
Each fixed input starts a separate Kani run.

## Decision

Check each expected result in a native `rejects_*` test.
Keep the symbolic harnesses and their covers.
Require the [Kani fixture](../../xtask/proofs/kani-negative/src/lib.rs) to fail on its named assertion.

Replace only the per-module controls in the [original bounds decision](https://github.com/34dipity/sivi/blob/e245fcf07e92f7766ee244f5bc9942429664bbf8/docs/adr/verus-for-unbounded-algorithmic-properties.md) and the [opacity check](marks-as-translucent-decorations.md).
Keep the [verification portfolio](one-verifier-per-class-of-property.md).

## Alternatives

Keeping a negative harness per module tests Kani's ability to report each specific counterexample.
Every fixed input would still need the verifier at release.

## Consequences

The fast checks exercise each example.
A fault in how Kani reports a particular rule could escape the shared fixture.

## Confirmation

Refuse a rule without a symbolic harness or native example.
Reject a tool failure or a report for another assertion.
Restore a targeted control if a module exposes a distinct failure mode.
