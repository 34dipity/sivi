---
status: amended
date: 2026-10-22
---
# Bound image preparation and verification at the Docker boundary

## Context

A fixed deadline on each proof discarded valid work without limiting resource use.
The [revised portfolio](one-verifier-per-class-of-property.md) replaces the [original path selection](https://github.com/34dipity/sivi/blob/6848cb3fb05ed0a24d6b714def3ce3c0603c6b3b/docs/adr/bounded-container-verification.md).

## Decision

Reserve one campaign per Docker engine.
Limit rootless BuildKit and workers to two processors, four GiB of memory, no swap, and 256 processes and threads.
Check cgroup limits before verification.
Workers read immutable sources without network access.

The [budget decision](one-budget-per-verifier.md) gives image preparation and each verifier separate deadlines.
Exhaustion, cancellation, and infrastructure failures leave incomplete evidence.
Keep logs and container identities, and hold the reservation until cleanup succeeds.

## Alternatives

A deadline per harness penalizes slower hosts.

## Consequences

The [release gate](run-heavy-verification-at-the-release-gate.md) needs `cgroup v2` and trusts kernel accounting and [rootless BuildKit](https://github.com/moby/buildkit/blob/v0.35.2/docs/rootless.md).

## Confirmation

Run `cargo xtask proofs --self-check` to exercise resource limits.
Revisit the boundary if exhaustion yields a verdict.
