---
status: accepted
date: 2026-12-26
---
# Read fit from labelled frames

## Context

[The earlier design](typst-measure-and-frame-walk-as-fit-oracles.md) found the slot of an item from the point where the item starts.
The report dropped a wide centered line, because the line starts outside its slot.
Typst 0.15.1 cuts a frame to a finite region, so a block with a fixed height hides its overflow.

## Decision

The emitter labels each region, block, list body, quotation, backdrop, and `decor` box.
The adapter reads the frame of each label and assigns items to the innermost frame.

The core checks the frame for agreement with `measure` and compares the measured height with the region's declared height.
It compares text advances, shape outlines, and visible images with the sides of their boxes.
Marks may extend into margins within theme limits.
The page must still contain them.

## Alternatives

Ink bounds would reject accents and side bearings.
`measure` alone misses wide lines.

## Consequences

A missing label or a disagreement between frame and measurement stops compilation.

## Confirmation

Tests reject wide lines in every alignment and accept trailing spaces.
Reconsider if Typst drops labels.
