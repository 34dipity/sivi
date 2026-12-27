---
status: accepted
date: 2026-12-26
---
# Read fit from labelled frames

## Context

[Matching by origin](typst-measure-and-frame-walk-as-fit-oracles.md) missed centered lines starting outside their slots.
Typst 0.15.1 can limit a frame to the available height and hide overflow.

## Decision

Label regions, blocks, list bodies, quotations, backdrops, and `decor`.
Assign items to the innermost labelled frame.
Identify each requested region by slide and region index.
Require one measurement per region.
Check frame height and vertical alignment within [tolerance](fixed-point-lengths-in-millipoints.md).
Align taller content to the top.

Compare measured height with available height.
Check text advances, shape outlines, and visible images within their boxes.
Marks can enter margins within theme limits but must stay on the page.

## Alternatives

Ink bounds reject accents and side bearings.
`measure` misses wide lines.
Duplicates can hide omissions in a count.

## Consequences

Missing labels and frame disagreements stop compilation.

## Confirmation

Tests reject wide lines in every alignment and accept trailing spaces.
Reconsider if Typst drops labels.
