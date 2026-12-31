---
status: superseded
date: 2026-10-13
---
# Describe a theme as declarative TOML that the compiler turns into Typst

[Extend one bundled theme on a grid](themes-extend-one-parent-over-a-grid.md) replaces the loading rules in this record.

## Context

The compiler must validate themes before layout.
Executable templates can change the measurement protocol.

## Decision

A `theme.toml` file describes the page, colors, styles, fonts, and masters.
Ordered slots bind headings, numbered sections, or blocks to styled regions.
The `decor` layer draws graphics, page numbers, and fields.
Keep the first use of each field in the reading order.
Mark decorative graphics, page numbers, and repeats as [PDF artifacts](https://typst.app/docs/reference/pdf/artifact/).

The loader checks keys, values, references, geometry, bindings, and font metrics.
The compiler emits Typst and [labels the frames](fit-read-from-labelled-frames.md).

## Alternatives

Typst templates offer more freedom but require execution to validate.
A cascade obscures which rule sets a value.
Hiding all fields loses the byline.

## Consequences

The loader can identify a fault by its path.
A repeated field has one entry in the structure.

## Confirmation

`theme_rules` checks section numbers and chains of followers.
`geometry_rules` checks regions.
[Boundary tests](../../crates/sivi-typst/tests/boundary.rs) check nested labels and reject duplicate markers.
[Deck tests](../../crates/sivi/tests/decks.rs) check PDF tags.
Reconsider if a layout needs behavior the schema can't express.
