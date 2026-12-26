---
status: superseded
date: 2026-10-13
---
# Decide whether content fits from Typst's measure function and a walk over its frames

[Read fit from labelled frames](fit-read-from-labelled-frames.md) replaces this record.

## Context

sivi needs the height that content requires and the boxes that it occupies.
In `typst 0.15.1`, `measure` reports the height at the width of a region but clamps the width.
Content placed with `place` never adds a page.

## Decision

The emitter measures each region and the prefixes of its parts, and writes the results into a labelled `metadata` marker.
The adapter reads each marker back and walks each frame for the box of every item.
The core decides vertical overflow from the measured height and horizontal overflow from the boxes.
A disagreement of the two sources is an error of the adapter.

## Alternatives

Frames alone would rebuild the height from the boxes of characters, which needs line spacing that `measure` already applies.
`measure` alone would miss horizontal overflow.

## Consequences

One compilation supplies both the measurements and the PDF, so the checked pages are the exported pages.
The emitter and the reader share the protocol module of the core.

## Confirmation

Each assumption about Typst has a test in `crates/sivi-typst/tests/boundary.rs`, listed in [the boundary notes](../verification/typst-boundary.md).
