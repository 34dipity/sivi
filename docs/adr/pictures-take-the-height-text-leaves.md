---
status: accepted
date: 2026-12-27
---
# Pictures take the height text leaves

## Context

In an 840 × 440 pt slot, a picture with a 16:9 aspect ratio needs 472.5 pt at full width.

## Decision

Keep the [fit and layer](images-as-slots-with-fit-and-layers.md) of a picture alone in its slot.
Reserve one em per picture at the slot's text size.
Add the gaps.

[Measure](https://typst.app/docs/reference/layout/measure/) the stack with the reserved boxes.
Share spare height equally among pictures.
Use the larger of the measured height and the slot height.
Check the [frame](fit-read-from-labelled-frames.md) for the chosen height.
Use [contain](https://typst.app/docs/reference/visualize/image/#parameters-fit) and keep the source order and alternative text.

## Alternatives

Full width can force a tall picture off the page.
A zero reserve could hide a picture.

## Consequences

The reserve applies to the box.
Since pictures fill spare space, omit line estimates and warnings about full slots.
A wide picture can occupy less height.
On overflow, keep each reserved box and count complete blocks for split advice.

## Confirmation

Check the box sizes, printed resolution, reading order, and the threshold for overflow.
Revisit the reserve if themes need a different limit.
