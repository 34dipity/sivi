---
status: accepted
date: 2026-12-31
---
# Identify the source of each diagnostic span

## Context

A deck setting and a theme value can contribute to one error.
The [JSON format](stable-diagnostic-codes-and-json-format.md) already gives each location a filename.
A code alone identifies neither file.

## Decision

Have each [span](../../crates/sivi-core/src/span.rs) identify the deck, the selected theme or a built-in parent theme.
Keep filesystem paths in the [renderer](../../crates/sivi/src/render.rs).
Order diagnostics by the source of the primary span, then its line and byte column.
Show the deck first, then the selected theme and its parents.
Keep the original order at equal positions and put messages without a location last.

## Alternatives

One source per diagnostic saves space but loses the second location.
Paths would duplicate filesystem data in the core.

## Consequences

A span grows by one source identifier.
Only spans in one source can merge.
Readers keep the same JSON fields and see errors in a different order.

## Confirmation

Check both excerpts and filenames in one diagnostic.
Reverse four slides with different errors and check their order.
Reconsider the source identifier if a parent can come from another directory.
