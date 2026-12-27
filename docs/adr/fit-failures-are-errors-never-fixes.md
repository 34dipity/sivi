---
status: accepted
date: 2026-10-13
---
# Report overflow without shrinking or splitting content

## Context

Smaller text hurts legibility.
An automatic split can change meaning.
Taller slots can wrap paragraphs differently.

## Decision

Report each overflow beyond [tolerance](fixed-point-lengths-in-millipoints.md).
Give the source span, required height, available height, and excess, or identify the item and box.
Never resize, reposition, or split content.

Suggest a split at the last cumulative height that fits.
Suggest a different master only if the affected blocks alone bind to one slot and leave no required slot empty.
Keep the binding, layer, width, text style, and alignment override.
Require enough height and no horizontal overflow.
Exclude images because placement can depend on height.
Say when the blocks need a separate slide.

## Alternatives

Matching by block kind misses capacity limits and empty required slots.
Remeasuring each master adds work.

## Consequences

Authors choose the edit.
Other masters may fit after reflow.

## Confirmation

`fit_rules` and `split_rules` verify fit and split decisions.
Report tests reject changed wrapping and missing required slots.
Revisit when the theme adds layout controls.
