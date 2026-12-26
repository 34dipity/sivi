---
status: amended
date: 2026-10-13
---
# Deliver the first version through local commits without a hosted repository

## Status

The repository has had a hosted remote since 2026-10-19.
The [release-gate decision](run-heavy-verification-at-the-release-gate.md) amended the gate timing on 2026-10-22.
The original decision records the initial workflow.

## Context

Comparable projects use issues, draft pull requests, hosted checks, and a review tool from their first change.
This project starts on one machine, by an explicit choice to involve none of them.

## Decision

The checkout is a local Git repository without a remote.
Each phase ends in one or more Conventional Commits on `main` after `just push-check` passes.
The hosted workflow files exist and pass actionlint and zizmor, and no record claims a hosted run.

## Alternatives

A hosted repository from the first commit would run the hosted checks and the review tool, in a workflow that the choice excludes.

## Consequences

When machines with other operating systems are available, `multi-machine` can run the checks there.
The results identify the machine and operating system for each local run.
Publishing the repository needs rulesets, required checks, and protected environments first.

## Confirmation

`git remote` prints nothing while this decision holds.
