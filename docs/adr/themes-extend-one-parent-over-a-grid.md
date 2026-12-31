---
status: accepted
date: 2026-12-31
---
# Extend one bundled theme on a grid

## Context

Changing one color requires copying a [theme](declarative-toml-themes-compiled-to-typst.md).
Authors need to trace inherited errors.

## Decision

A theme can extend one bundled theme.
Resolve files from the root.
Apply `[palette]` before `[colors]` per file.
Children override colors by name and inherit the rest.
Merge masters, slots, and styles by key.
Replace regions, marks, decorations, and image settings as units.
Use `"none"` to remove optional settings, slots, or masters.

Track each value's file and range.
Report conflicts at the child's key or `extends` and cite the parent.
Show origins in `theme show`.

Default to twelve columns between horizontal margins.
Name regions by column span, height, and vertical position.
Keep absolute regions available.

Use the first specified [master](one-deck-file-with-closed-front-matter.md).
Try the slide, deck default, first-page master on page one, then theme default.

## Alternatives

Two parents can conflict.
Templates can bypass measurement.

## Consequences

Validate the resolved model before emitting [labelled frames](fit-read-from-labelled-frames.md).
Read each field once in document order.
Mark repeats, ornaments, and page numbers as [artifacts](https://typst.app/docs/reference/pdf/artifact/).

## Confirmation

Compare all four resolved themes with snapshots.
Check overrides, inherited ranges, and master selection.
Revisit if authors need shared parents outside the bundle.
