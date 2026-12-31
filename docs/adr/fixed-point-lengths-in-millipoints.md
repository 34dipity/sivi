---
status: accepted
date: 2026-10-13
---
# Represent every length in the core as a whole number of millipoints

## Context

Typst measures in floating point.
The core needs reproducible fit decisions and proofs over integers.

## Decision

Store each `Length` as a signed 64-bit count of thousandths of a point.
Use checked or saturating arithmetic.
Compare the exact difference with the tolerance.
Cap only the reported excess at `i64::MAX`.
Round finite measurements within a billion points once in `sivi-typst::convert`.
Set `EPSILON` to ten millipoints to absorb rounding errors.
Print three decimal places in Typst.
Omit trailing fractional zeros and redundant decimal points in diagnostics.

## Alternatives

Floating point keeps rounding inside the rules.
Exact rationals need allocation-free arithmetic.

## Consequences

The core loses differences below a millipoint.
An excess beyond `i64::MAX` still overflows at the largest tolerance.
Reconsider the scale if a layout depends on finer distinctions.

## Confirmation

[Fit tests](../../crates/sivi-core/src/fit_rules.rs) check both signs beyond the range of `Length`.
The proof checks that `Fits` means the excess is at most the tolerance.
[Length tests](../../crates/sivi-core/src/length.rs) check both formats.
The [verification decision](one-verifier-per-class-of-property.md) assigns rounding to [conversion tests](../../crates/sivi-typst/src/convert.rs).
They exercise the range limits, ties, and adjacent values that change the fit decision.
They give no error bound between sampled inputs.
