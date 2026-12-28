---
status: proposed
date: 2026-12-28
---
# Keep the baseline distance across font families

## Context

In studio, adding Latin letters to Japanese changes the pitch from 57.736 to 70 pt.
A tall inline background can obscure the preceding line.

## Decision

Give each line and inline background a one-em box with the baseline 0.88 em from the top.
Add each paragraph or list gap to the [leading](https://typst.app/docs/reference/model/par/#parameters-leading).
Preserve [marker edges](https://typst.app/docs/reference/text/highlight/#parameters-top-edge) and leave room around title rules.
Set both marker edges to `bounds` in bundled themes so the band follows each run of glyphs.
Require the pitch to cover one em and the [sample](ink-crosses-both-sample-and-slot.md) across all families before rounding.

## Alternatives

The highest accent and lowest descender can come from different faces.
Keep automatic breaks.
Optimized breaks changed eight of 320 paragraphs and widened the difference between line lengths in two.

## Consequences

Fallbacks can require a larger pitch.
Subtract the leading from an existing gap to preserve spacing.

## Confirmation

Check mixed fonts, blank lines, and wrapped titles in all four themes.
Revisit when Typst changes font selection or spacing.
