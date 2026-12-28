---
status: proposed
date: 2026-12-28
---
# Keep the baseline distance across font families

## Context

In the studio display style, two lines of Japanese have baselines 57.736 pt apart.
Adding Latin letters changes the distance to 70 pt.

## Decision

Place the baseline 0.88 em from the top and 0.12 em from the bottom of the [line box](https://typst.app/docs/reference/model/par/#parameters-leading).
Use the rest of the pitch as leading.
Add the list or paragraph gap once to the leading.

For each style, take the highest and lowest points in [the sample](ink-crosses-both-sample-and-slot.md) across all its families, including fallbacks.
Require the pitch to cover both the one-em box and the sample before rounding.

## Alternatives

A single face can miss the combination of an accent and a descender from different families.
Keep automatic line breaking.
In 320 comparisons, optimized breaks changed eight paragraphs and widened the difference between line lengths in two.

## Consequences

A change to the fallback list can require a larger pitch.
To keep the old block distance, subtract the leading from the gap.

## Confirmation

Compare baselines, gaps, empty lines, and mixed faces in all four themes.
Revisit when Typst changes font selection or spacing.
