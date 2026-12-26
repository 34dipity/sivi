---
status: superseded
date: 2026-10-13
---
# Assign each verifier one class of property and prove nothing twice

## Context

Compiler rules, state transitions, and parser inputs need different checks.
The [revised portfolio](one-verifier-per-class-of-property.md) supersedes the [original allocation](https://github.com/34dipity/sivi/blob/5e2fd4ed0fcb0b730a4dac89745ee9ae07b80258/docs/adr/verification-portfolio.md).

## Decision

Assign bounded decisions to Kani, unbounded rules to Verus, and binding to Quint and a Prolog reference.
Model publication in `TLA+`.
Use Alloy for theme consistency and Z3 for rounding.
Run Miri for undefined behavior, `cargo-fuzz` for parser boundaries, and `cargo-mutants` for test strength.

## Alternatives

Kani alone bounds slice lengths.

## Consequences

Every new rule needs a declared obligation.
The [release gate](run-heavy-verification-at-the-release-gate.md) sets the timing.

## Confirmation

Each verifier must reject a false claim.
Revisit the allocation if models drift from executable rules.
