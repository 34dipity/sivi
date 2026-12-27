---
status: accepted
date: 2026-12-27
---
# Build each Rust verifier in its own stage

## Context

A fresh runner installs every Rust verifier for one job.
Editing a guide changes the image tag even when the worker needs no rebuild.

## Decision

Select a [Docker stage](https://docs.docker.com/build/building/multi-stage/) for each verifier.
BuildKit builds only the stages that the target needs.
Keep tool installation independent of the worker build.
Copy the worker and its offline registry into each target.
The container checks need only the worker.

Use the recipe, [tool pins](verification-tools-from-one-manifest.md), worker inputs, and target name to identify each image.
Keep the full source digest for detecting changes during verification.

## Alternatives

A shared image saves setup on a warm machine.
It makes every fresh runner install tools for unrelated jobs.

## Consequences

Each runner still builds the worker and fetches every locked dependency.
The cache key must cover the files that the worker build copies.

## Confirmation

Change the worker source or a lockfile and check that the tag changes.
A guide edit must leave the tag intact.
Revisit the split if worker preparation exceeds its [time budget](one-budget-per-verifier.md).
