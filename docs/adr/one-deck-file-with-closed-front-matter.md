---
status: amended
date: 2026-10-13
---
# Keep one deck file with closed front matter

## Context

Writers often reorder slides.
Two masters can accept the same content.
Keep slide order and explicit layout choices together.

## Decision

Keep the deck in one Markdown file.
A line containing only `---` separates slides.
Deck front matter can declare `theme`, `default_master`, `title`, `author`, `date`, and `lang`.
The separator can open slide front matter with `master` and `id`.
Reject unknown or misplaced keys.
Use the [master selection order](themes-extend-one-parent-over-a-grid.md) before binding.
A master name specifies structure independently of style.

## Alternatives

A manifest puts the order in a second file.
Inferring the master from the blocks could change the layout when a writer adds one bullet.

## Consequences

Replace the text on each slide front matter line with one space per byte.
Keep each line break as LF to preserve the positions of later blocks.
Distinguish separators from Setext underlines and fenced code.

## Confirmation

Check the [scanner](../../crates/sivi-markdown/src/scanner.rs) and [deck tests](../../crates/sivi/tests/decks.rs) when changing delimiters or master selection.
Revisit the decision if a deck can span files.
