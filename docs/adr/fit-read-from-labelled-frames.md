---
status: accepted
date: 2026-12-26
---
# Read fit from labelled frames

## Context

[Origin checks](typst-measure-and-frame-walk-as-fit-oracles.md) missed centered text starting outside its slot.
Typst 0.15.1 can limit frame heights.

## Decision

Label regions, blocks, list bodies, code lines, table cells, quotations, backdrops, and `decor`.
Assign items to the innermost labelled frame.
Measure each region once per slide.
Compare required and available heights.
Check frame height and vertical alignment within [tolerance](fixed-point-lengths-in-millipoints.md).
Align taller content to the top.
Suggest breaks at block bottoms.
Use measured edges to count items, rows, and lines.

Use automatic table columns and fixed gutters.
Let an outer [grid](https://typst.app/docs/reference/layout/grid/) absorb spare width.
Check baselines, advances, shape outlines, and visible images within their boxes.
Subtract insets for code widths.
Check raster resolution before clipping.
Marks can enter margins within theme limits but must stay on the page.

## Alternatives

[Ink bounds](ink-crosses-both-sample-and-slot.md) alone reject accents and side bearings.
`measure` misses wide lines.
Measuring prefixes repeats layout.
Table spacers add empty PDF cells.
Duplicates can hide omissions.

## Consequences

Missing labels and frame disagreements stop compilation.
Row rules end at the last data column.

## Confirmation

Tests check overflow, split counts, table tags, and trailing spaces.
Reconsider if Typst drops labels.
