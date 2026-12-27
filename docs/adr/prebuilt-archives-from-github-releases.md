---
status: accepted
date: 2026-12-27
---
# Distribute prebuilt archives through GitHub Releases

## Context

A source build requires Rust and a copy of the repository.
The compiler embeds fonts and color schemes with separate licenses.
The [local delivery decision](local-only-delivery.md) predates the hosted repository.

## Decision

Prepare a ZIP archive per target for [GitHub Releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases).
Support macOS on Arm64, Linux on x86-64 and Arm64 with musl, and Windows on x86-64.
Include the executable, licenses, and third-party notices.
Identify the compiled dependencies and bundled assets in a [CycloneDX](https://cyclonedx.org/docs/1.5/json/) software bill of materials.
Record SHA-256 checksums for the archive and its inventory.

Keep packaging separate from publication.
A release requires the [full verification run](run-heavy-verification-at-the-release-gate.md) on the same commit and explicit approval.

## Alternatives

A source installation avoids four native builds.
It leaves users to install the toolchain and build the compiler on each machine.

## Consequences

Each [hosted runner](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) needs the tools to build and inspect its archive.
A change to an embedded asset can change both the notices and the inventory.

## Confirmation

Unpack each archive into an empty directory and use the executable to build the same fixture twice.
Compare the PDF checksums within and across targets.
Revisit the target list if a native runner becomes unavailable.
