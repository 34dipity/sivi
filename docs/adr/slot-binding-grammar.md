---
status: amended
date: 2026-10-13
---
# Bind a slide's blocks to a master's slots by one deterministic grammar

## Context

Nine items can fit a slot that limits lists to eight.
Authors need predictable assignments before [layout measures each block](fit-read-from-labelled-frames.md).

## Decision

A leading `#` takes the title slot.
A paragraph immediately after it takes the subtitle slot if present.
Each `##` labels the next section without filling it.
Blocks stay there until another heading.

In flow, prefer an eligible follower of the last slot, then the first eligible slot.
Check kind, `max_blocks` per slot and `max_depth` per list.
Refusals name the rule and preserve state.
Check required slots last.

## Alternatives

Row and item counts miss wrapping.
Binding by measured size could displace earlier blocks.
A code alone loses the reason.

## Consequences

A missing heading and a misplaced block can both earn `E0303` but need different advice.
Keep `E0306` for structural limits.
[Retire `E0405` and `W0102`](stable-diagnostic-codes-and-json-format.md).

## Confirmation

Kani checks slot choice and admission.
Replay Quint traces for three masters through `binder::step` and compare refusal reasons.
Reconsider if individual items need structural limits.
