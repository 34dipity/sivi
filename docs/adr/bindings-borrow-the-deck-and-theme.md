---
status: accepted
date: 2026-12-28
---
# Bind slides and slots by borrowing the deck and theme

## Context

A position can point to a valid block in another deck.
With separate inputs, the emitter could print `Guest` from a binding for `Author`.

## Decision

Have [the binding](../../crates/sivi-core/src/bind.rs) borrow both inputs.
Keep shared references to each slide, master, slot, and block.
Use numbers to match [measurements](fit-read-from-labelled-frames.md) to their labels.

## Alternatives

Checking bounds still lets another deck of the same length pass.
Storing the inputs with the positions keeps them together but repeats each lookup.

## Consequences

Rust callers keep both inputs alive through layout.
Only the result of [the build](../../crates/sivi/src/build.rs) crosses into the preview.

## Confirmation

Check that each reference points into the original input.
Compare the generated source and diagnostics on the sample decks.
Reconsider if a binding must outlive its inputs.
