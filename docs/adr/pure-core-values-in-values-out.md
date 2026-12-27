---
status: accepted
date: 2026-10-13
---
# Keep every decision in a dependency-free core that takes values and returns values

## Context

Splitting slides, binding blocks, checking fit, and suggesting edits depend on facts that a verifier can supply.
Reads from the clock, environment, or filesystem introduce hidden inputs.

## Decision

Keep each decision in `crates/sivi-core`.
The crate uses `#![no_std]` and declares no dependencies in any table.
Its root denies panic, indexing, and exit lints.
Keep port traits out of the core.
Adapters gather facts before each decision.
Public functions return named values.
Use integer millipoints for lengths.
Only `sivi-typst` converts floating-point measurements.

## Alternatives

A port trait would let tests substitute a mock.
The pipeline needs no reads during a decision, and the mock would need its own checks.
Adding `serde` would save conversions but introduce unverified code.

## Consequences

Parsers, loaders, and renderers convert between external data and core values.
[Kani](one-verifier-per-class-of-property.md) checks production functions directly.
The core receives rounded measurements.

## Confirmation

Run `cargo xtask structure` to check dependencies and lints.
The structural catalog rejects effects, panics, shared state, and bare text.
Revisit the boundary if a decision needs input during execution.
