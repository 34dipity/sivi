---
status: accepted
date: 2026-10-13
---
# Describe a theme as declarative TOML that the compiler turns into Typst

## Context

The compiler needs to validate a theme before it compiles a deck.
A template that runs code can change the measurement protocol.

## Decision

A `theme.toml` file describes the page, colors, styles, fonts, and masters.
Each master declares slots in order.
A slot binds a heading, a numbered section, or a flow of blocks to a region with a style.
The `decor` layer draws shapes, images, page numbers, and header fields.

The loader checks keys, values, references, geometry, bindings, and font metrics.
The compiler emits Typst and [labels the frames](fit-read-from-labelled-frames.md) that hold the content.

## Alternatives

Typst templates offer more freedom but require execution to validate.
A cascade obscures which rule sets a value.

## Consequences

The loader can name a fault by its path.
A feature outside the schema requires a schema change.

## Confirmation

`theme_rules` checks section numbers and chains of followers.
`geometry_rules` checks regions.
[Boundary tests](../../crates/sivi-typst/tests/boundary.rs) check nested labels and reject duplicate markers.
Reconsider if a layout needs behavior the schema can't express.
