---
status: proposed
date: 2026-12-29
---
# Keep a page for each slide when reporting errors

## Context

A malformed slide can hide errors on later slides.
Dropping a page can break links or send them elsewhere.
[Layout checks](fit-read-from-labelled-frames.md) depend on labels at the original positions.

## Decision

Keep one page per slide.
If a slide lacks the inputs for layout, emit only its [label](../../crates/sivi-core/src/emit.rs).
Check regions for each [bound slide](bindings-borrow-the-deck-and-theme.md).
Locate every slide's first page by its label.
Keep measured pages for [preview](../ui.md#the-preview), even after a layout error.
Only a build without errors can pass its pages to [export](../../crates/sivi/src/build.rs).

## Alternatives

Stopping early saves work but hides independent failures.
Laying out each slide alone loses cross-slide links and page numbers.

## Consequences

Checking a broken deck costs more.
A blank page in the preview keeps its place.

## Confirmation

Check links across consecutive failures.
Expect four independent errors on four slides in one run.
Verify that an existing PDF stays intact.
Revisit the decision if Typst stops keeping pages that carry only a label.
