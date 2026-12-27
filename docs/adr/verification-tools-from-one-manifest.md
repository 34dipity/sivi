---
status: accepted
date: 2026-12-27
---
# Build verification images and workers from one tool manifest

## Context

The worker checks tool versions and the builder installs them.
Updating either copy alone can leave an offline verifier unable to run.

## Decision

Keep verification releases, image digests, and archive checksums in `verification/tools.toml`.
Pin the Quint lockfile digest to detect changes in its transitive dependencies.
A [Cargo build script](https://doc.rust-lang.org/cargo/reference/build-scripts.html) reads the manifest for the worker.
The builder passes tool versions and checksums as [Docker build arguments](https://docs.docker.com/build/building/variables/).
Keep a literal base image and digest in each external `FROM` instruction.
Renovate groups each image with its manifest entry.
The native tests compare the two sets of image references.
Include each image's inputs in its cache key.

Require the affected hosted checks before merging tool updates.
The lockfile checksum establishes byte identity only.
Keep local development tools in `mise.toml`.

## Alternatives

[Renovate](https://github.com/renovatebot/renovate/blob/44.169.0/lib/modules/manager/dockerfile/extract.ts) skips a base image supplied through a build argument without a default.

## Consequences

The image recipes depend on the builder to supply the tool versions and checksums.
A manifest change rebuilds the worker.

## Confirmation

Check that an invalid pin fails and that each recipe consumes its arguments.
Reconsider the manifest if a verifier requires independent upgrades across platforms.
