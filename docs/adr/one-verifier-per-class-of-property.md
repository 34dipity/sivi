---
status: accepted
date: 2026-12-26
---
# Assign one verifier to each class of property

## Context

The [publication model](verification-portfolio.md) misses changes to file operations.
[Labels](fit-read-from-labelled-frames.md) replaced coordinates for frame attribution.

## Decision

Use Kani for bounded Rust rules, Quint for binding and terminal transitions, and Miri for undefined behavior in parser dependencies.
Use `cargo-fuzz` for parser inputs and `cargo-mutants` for test strength.

Before retiring models, test publication interruptions, rounding limits, and nested and duplicate labels.
Replace Prolog after replaying binding traces across masters and required slots.
Replace [Verus](verus-for-unbounded-algorithmic-properties.md) with Kani checks for `fit` and one iterator step across all signed lengths and nonnegative tolerances.
Check sequences through six units with Kani and test longer sequences on the host.

Select verifiers by name.
The [path rule](bounded-container-verification.md) selects every verifier for any Rust change.

## Alternatives

Separate models preserve independent specifications but leave correspondence to Rust unchecked.

## Consequences

Examples can miss rounding errors between limits.
The sequence proof ends at six units.
Reviewers must check termination.

## Confirmation

Require each verifier to reject a false claim and run all verifiers at release.
Reconsider models if replacement tests miss defects.
