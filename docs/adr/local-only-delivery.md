---
status: superseded
date: 2026-10-13
---
# Deliver the first version through local commits without a hosted repository

## Context

The first changes took place in a local Git repository.
The [archive decision](prebuilt-archives-from-github-releases.md) supersedes the [original delivery plan](https://github.com/34dipity/sivi/blob/0c52e0cc4ddf1ce4771efbc2c90e4c1bfa813bc8/docs/adr/local-only-delivery.md).

## Decision

The initial workflow used local commits on `main` after `just push-check`.
The plan required local checks of the workflow files.

## Alternatives

A hosted repository would have provided pull requests and checks on Linux, macOS, and Windows from the first change.

## Consequences

The local checks covered one machine.
The [release gate](run-heavy-verification-at-the-release-gate.md) later added hosted verification.

## Confirmation

The hosted repository and its pull requests ended the local workflow.
