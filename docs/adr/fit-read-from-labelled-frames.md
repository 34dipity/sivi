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

The emitter labels each placed box and lays its content out in a region far taller than a page.
The adapter reports each labelled frame and the box that holds each item.
The core compares the frame height with the declared height.
It compares the sides of the box with the advance of text, the outline of a shape, and the visible part of an image.
`measure` aligns the content and finds the split points.

## Alternatives

Ink bounds would refuse correct lines, because accents and side bearings leave the box.
`measure` alone would miss each horizontal overflow.

## Consequences

An item without a labelled box, or a frame that differs from `measure`, is a defect of sivi.

## Confirmation

Boundary tests refuse a long line in each alignment and accept a paragraph with trailing spaces.
Reconsider when a Typst update drops labels.
