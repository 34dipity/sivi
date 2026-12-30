---
status: superseded
date: 2026-10-13
---
# Exit codes and streams of the command line

[Exit status names who acts](exit-status-names-who-acts.md) replaces this record.

## Context

People read diagnostics.
Editors and scripts read an exit status and may request one JSON document.

## Decision

`sivi build` writes a PDF to a file or to standard output.
`sivi check` and `sivi theme check` validate inputs.
JSON and PDF exclude each other on standard output.
Human diagnostics go to standard error.
`--color` and `NO_COLOR` control styling.
Only `SOURCE_DATE_EPOCH` sets the PDF creation date.

The original statuses were 0 for success, 1 for errors or denied warnings, 2 for usage or unreadable inputs, and 3 for `E0001` or `E09xx`.

## Alternatives

A single failure status would hide compiler defects.
Mixing streams would corrupt output.

## Consequences

Editors could read a [versioned JSON document](../schema/diagnostics-1.json).
The status alone grouped failed writes with compiler defects.

## Confirmation

The [process tests](../../crates/sivi/tests/cli.rs) check the streams and exit statuses.
