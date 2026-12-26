---
status: amended
date: 2026-10-13
---
# Record each advisory inside the pinned Typst with its exposure and the condition that removes it

## Context

`cargo audit --deny warnings` refuses the lockfile of `typst 0.15.1`, which sivi pins exactly.
Eight advisories name crates under Typst, and no Typst release drops them.

## Decision

`.cargo/audit.toml` ignores each advisory by identifier.
Each entry names the dependency path, the reason no untrusted input reaches it, and the condition that removes the entry.
Any other advisory fails the audit.

The fast gate reads the database at a pinned commit, which Renovate moves.
A [weekly run](../../.github/workflows/advisories.yml) and the release gate read the newest database.

## Alternatives

Without `--deny warnings`, the audit would hide future unmaintained crates.
A patched dependency tree would fork Typst.
With the newest database in the fast gate, one advisory would fail every pull request at once.

## Consequences

An advisory for a path that sivi does feed, such as the SVG decoder, fails the audit.
A change can merge before sivi meets a newer advisory.

## Confirmation

The audit refuses a lockfile with a crate that the pinned database names.
A failed weekly run opens an issue.
Every Typst upgrade removes the entries whose crate left the tree.
