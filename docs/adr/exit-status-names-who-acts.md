---
status: accepted
date: 2026-12-31
---
# Exit status names who acts

## Context

Scripts need to distinguish a failed write from a compiler defect.
A missing deck path needs a different remedy from a permission error.

## Decision

Each [diagnostic](../diagnostics.md) has an explicit severity and class.
For builds and checks, return 0 on success, 1 for content, 2 for command usage, 3 for a compiler defect, and 4 for the environment.
A warning counts as a content error only under `--deny-warnings`.
Defects take precedence over the environment, then usage, then content.

Keep the [stream contract](../spec/cli.md#streams).
Report deck read failures in the requested format.
Use `E0701` for PDF publication failures and retire `E0905` before version 0.1.0.

## Alternatives

Inferring the remedy from the code prefix would group all input errors together.

## Consequences

Scripts that used status 3 for a failed write must check for 4 instead.
A missing deck still returns 2.
A deck over the byte limit returns 1.

## Confirmation

Check every code and run the CLI with missing paths and a failed write.
Reconsider when two remedies need distinct recovery actions.
