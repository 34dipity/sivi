---
status: amended
date: 2026-10-13
---
# Emit deck text as Typst string literals to prevent markup injection

## Context

Typst can interpret deck text such as `#strong[title]` as markup and change the slide.

## Decision

Emit text from the deck only as Typst string literals in code mode.
`escape_rules::string_literal` escapes backslashes and double quotes.
It uses named escapes for newline, carriage return, and tab, and `\u{..}` for other control characters.

## Alternatives

Escaping markup directly requires tracking the whole grammar.
Typst's `raw` function alone would lose emphasis and links.

## Consequences

The emitter calls Typst functions on literals to preserve formatting.
Revisit escaping if a Typst upgrade changes how strings read back.

## Confirmation

The [Kani harness](../../crates/sivi-core/src/escape_rules.rs) checks one arbitrary Rust `char`.
The spelling must contain no raw control characters or unescaped quotes.
The local decoder must recover the original character.
Unit tests also decode complete literals.
The [Typst test](../../crates/sivi-typst/tests/boundary.rs) compares compiled metadata with the original sample text.

The [original account](https://github.com/34dipity/sivi/blob/e245fcf07e92f7766ee244f5bc9942429664bbf8/docs/adr/string-literal-emission-prevents-markup-injection.md) overstated the proof and named a target absent from the [fuzz manifest](../../fuzz/Cargo.toml).
