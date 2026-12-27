---
status: accepted
date: 2026-12-26
---
# Read fit from labelled frames

## Context

[Matching by origin](typst-measure-and-frame-walk-as-fit-oracles.md) missed centered lines starting outside their slots.
Typst 0.15.1 can hide overflow by limiting frame height.

## Decision

Label regions, blocks, list bodies, code lines, table cells, quotations, backdrops, and `decor`.
Assign items to the innermost labelled frame.
Require one measurement per requested pair of slide and region.
Compare measured height with available height.
Check frame height and vertical alignment within [tolerance](fixed-point-lengths-in-millipoints.md).
Align taller content to the top.

Use automatic table columns and fixed gutters.
Let an outer [grid](https://typst.app/docs/reference/layout/grid/) absorb spare width.
Check baselines, advances, shape outlines, and visible images within their boxes.
Compare code line widths with the space between insets.
Check raster resolution at each printed width before clipping.
Marks can enter margins within theme limits but must stay on the page.

## Alternatives

Ink bounds reject accents and side bearings.
`measure` misses wide lines.
Table spacers add empty PDF cells.
Duplicates can hide omissions.

## Consequences

Missing labels and frame disagreements stop compilation.
Row rules end at the last data column.

## Confirmation

Tests reject wide lines in every alignment, count tagged cells, and accept trailing spaces.
Reconsider if Typst drops labels.
