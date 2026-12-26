---
status: amended
date: 2026-12-26
---
# Stable diagnostic codes and one versioned JSON document

## Context

Editors, scripts, and people read the diagnostics of sivi.
A code that changes its meaning between releases breaks each filter on that code.

## Decision

Each diagnostic carries a code from one enum in the core, and `cargo xtask gen` writes the [catalog](../diagnostics.md) from that enum.
From version 0.1.0, a code keeps its meaning and is never reused.
Before that version, a withdrawn code leaves the catalog and frees its number.
`E09xx` names a defect of sivi, and each other hundred covers one stage of the build.
`--format json` writes one document, whose version rises when a field leaves or changes its type.
A program reads the code, the spans, and the slide, because messages can change.

## Alternatives

Messages without codes read well, but no script can filter them.
A stream of JSON lines would report during a build, which no reader needs yet.

## Consequences

A script can compare the diagnostics of two releases by code.
A new diagnostic takes one variant and one line of documentation.

## Confirmation

`cargo xtask check` refuses a catalog that differs from the enum.
Reconsider when a reader needs diagnostics during a build.
