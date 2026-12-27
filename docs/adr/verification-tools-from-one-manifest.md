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
The builder passes the same values as [Docker build arguments](https://docs.docker.com/build/building/variables/).
Include each image's inputs in its cache key.

Require the affected hosted checks before merging tool updates.
The lockfile checksum establishes byte identity only.
Keep local development tools in `mise.toml`.

## Alternatives

Comparing the existing copies in tests preserves independent recipes but adds a comparison for every pin.

## Consequences

The image recipes depend on the builder to supply the pins.
A manifest change rebuilds the worker.

## Confirmation

Check that an invalid pin fails and that each recipe consumes its arguments.
Reconsider the manifest if a verifier requires independent upgrades across platforms.
