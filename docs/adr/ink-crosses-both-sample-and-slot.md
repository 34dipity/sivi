---
status: accepted
date: 2026-12-28
---
# Report ink that crosses both the sample and the slot

## Context

[Baselines](fit-read-from-labelled-frames.md) miss tall accents and low descenders.
In studio, `ḑ` in a title reaches 301.069 pt in the PDF.
The slot ends at 300 pt.

## Decision

Measure `ÉÅÇgj国` at the size and weight of each text run.
Use the [font outlines](https://docs.rs/ttf-parser/0.25.1/ttf_parser/struct.Face.html#method.glyph_bounding_box) that Typst uses for text bounds.
Check each vertical edge.
When ink passes the sample, report how far it crosses the slot on the same side.
Ignore excess up to the [tolerance](fixed-point-lengths-in-millipoints.md).
Keep horizontal checks on advances.

## Alternatives

Ink bounds alone reject ordinary accents and side bearings.
A fixed allowance misses differences between faces.

## Consequences

Unusual letters can require more space.
The sample covers only Latin and Han characters.
A larger slot can still hold a tall letter.

## Confirmation

Test the title and a centered control.
Check the sample at both edges and test `decor`.
Reconsider if Typst changes how it measures ink.
