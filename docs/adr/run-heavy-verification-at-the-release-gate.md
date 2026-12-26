---
status: amended
date: 2026-10-22
---
# Run heavy verification at the release gate

## Context

Every push and pull request ran all verifiers, the mutation campaigns, and three operating systems.
Daily work waited for evidence that only a release needs.
[Issue 11](https://github.com/34dipity/sivi/issues/11) records the cost.

## Decision

`cargo xtask push-check` runs the fast gate on the current host: formatting, lints, structure, tests, and dependency checks.
Pull-request CI repeats that gate on `ubuntu-26.04`, and one `required` job judges the results.
[Release check](../../.github/workflows/release-check.yml) runs the fast gate, every verifier, mutation testing, and native tests on the exact candidate.
A publication requires its success.
The [container boundary](bounded-container-verification.md) governs how the verifiers run.

## Alternatives

Heavy checks selected by changed path would keep their delay in daily work.
A release without heavy checks would lack their evidence.

## Consequences

A proof failure, a surviving mutant, or a platform defect can reach `main`, where it blocks the next release.
A heavy check that has not run supplies no evidence.

## Confirmation

`release-success` fails when any candidate job fails or skips.
Reconsider the split when a heavy check fits within the fast gate's time.
