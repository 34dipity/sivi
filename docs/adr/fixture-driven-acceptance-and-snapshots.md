---
status: amended
date: 2026-10-14
---
# Compare fixture verdicts and measurements with snapshots

## Context

Synthetic measurements test rules.
A build gives the actual measurements for the diagnostic.

## Decision

Use the pinned Typst and bundled fonts for every deck under `fixtures/decks`.
A `pass-` deck builds, a `warn-` deck builds with warnings, and a `fail-` deck earns its named error.
Check each theme under `fixtures/themes`.
Keep human and JSON snapshots for both.
Record each passing deck's pages, item kinds, and boxes in millipoints.
Check the first character of each Japanese line.
Require an example for each diagnostic code.
Name exceptions individually and explain why a fixture can't reliably trigger them.

## Assurance boundary

Accept a changed verdict, number, or wording only after review with `just snapshots`.
The [parser corpora](../../fuzz/corpus) include fixture data.
[Quint replaced Prolog](one-verifier-per-class-of-property.md) for binding checks.

## Alternatives

Manual review alone can miss a code with no example.
Comparing PDF bytes hides the cause of a change.
Rasterizer updates can change pixels without changing a decision.

## Consequences

Revisit each exception when a compiler change makes the failure reproducible.

## Confirmation

The [snapshot tests](../../crates/sivi/tests/snapshots.rs) reject changed output, missing examples, and exceptions that a fixture now exercises.
