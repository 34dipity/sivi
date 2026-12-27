---
status: amended
date: 2026-10-13
---
# Bind a slide's blocks to a master's slots by one deterministic grammar

## Context

Nine items can fit a slot that limits lists to eight.
Authors need predictable assignments before [layout measures each block](fit-read-from-labelled-frames.md).

## Decision

A leading `#` binds the title slot.
A paragraph immediately after it binds the subtitle slot if present.
Each `##` opens the next numbered section without filling its slot.
Blocks stay there until another heading.

In flow, prefer the slot that follows the previous slot if it admits the block.
Otherwise use the first eligible flow slot in order.
Check kind, `max_blocks` for block count, and `max_depth` for list nesting.
Refusals preserve state.
Check required slots at the end.

## Alternatives

Item, row, column, and line limits miss wrapping and reject content that fits.
Binding by measured size would let later blocks move earlier ones.

## Consequences

Themes must drop those limits.
Keep `E0306` for structural limits.
[Retire `E0405` and `W0102`](stable-diagnostic-codes-and-json-format.md).

## Confirmation

Kani checks slot choice and admission.
Replay Quint traces for three masters through `binder::step`.
Reconsider if a master needs a structural limit on individual items.
