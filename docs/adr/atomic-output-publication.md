---
status: amended
date: 2026-10-13
---
# Publish output atomically through a staged file

## Context

A reader can open the previous output while a build writes its replacement.
A failed write must keep that output intact.

## Decision

Create a staging file beside the target, write all bytes, sync them, and rename the file into place.
On failure, remove any file staged by the operation and report both the primary error and any cleanup error.

## Alternatives

Writing in place exposes partial output.
Moving files across file systems can require a copy.

## Consequences

Publication needs space for both files and assumes atomic rename on the same file system.
An interruption can leave a staging file.
The tests model process interruption and make no claim about power loss.

## Confirmation

Kani checks ordering, termination, and cleanup decisions.
The [revised checks](one-verifier-per-class-of-property.md) inject failures before each operation and interrupt the publication loop after each step.
Revisit the protocol if a file system lacks atomic replacement.
