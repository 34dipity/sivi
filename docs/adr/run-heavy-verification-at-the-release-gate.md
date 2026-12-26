---
status: amended
date: 2026-10-22
---
# Run heavy verification at the release gate

## Context

[Issue 11](https://github.com/34dipity/sivi/issues/11) records the cost of running every verifier on each push.
An early failure in a full run can also hide the result of a later verifier.

## Decision

Run the fast gate on push and in pull requests.
For a release, run [Release check](../../.github/workflows/release-check.yml) on the candidate with no verifier selected.
Require the fast gate, every verifier, mutation testing, and native tests to pass.
Keep [container limits](bounded-container-verification.md) in both modes.

A manual selection runs one verifier and skips native tests.
Only the complete run can qualify a release.

## Alternatives

Path selection adds work to daily checks.
Requiring the full run for an image change delays feedback.

## Consequences

A defect may reach `main` and block a release.
A successful focused job still leaves the release gate closed.

## Confirmation

`release-success` fails for a focused run or any failed or skipped candidate job.
Reconsider the split when a heavy check fits the fast gate.
