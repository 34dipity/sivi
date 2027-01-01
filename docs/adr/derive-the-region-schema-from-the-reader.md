---
status: proposed
date: 2027-01-02
---
# Derive the region schema from the reader

## Context

The [theme schema](../schema/theme-1.json) repeats the fields of [RegionSection](../../crates/sivi-theme/src/schema.rs).
A missing coordinate can pass a stale editor check and fail in the reader.

## Decision

Use [Schemars](https://docs.rs/schemars/latest/schemars/generate/struct.SchemaSettings.html#method.draft07) in tests to derive a Draft 7 definition from the type that reads an absolute region.
Check that each coordinate accepts a string before applying the schema's `along` rule for points and percentages.
Compare the result with `definitions.region`.

## Alternatives

Sample themes exercise the reader but can miss a change to a required field.
Generating the whole document would also require a model of the differences between [complete and child themes](themes-extend-one-parent-over-a-grid.md).

## Consequences

Add Schemars as a development dependency so the executable stays free of the generator.
The published schema stays intact.
The unit constraint remains in the schema.
Revisit the comparison when coordinate types express units.

## Confirmation

Change a field name, type, required status, or unit reference and check that the comparison fails.
Reorder the [required names](https://json-schema.org/draft-07/draft-handrews-json-schema-validation-01#rfc.section.6.5.3) and check that the comparison passes.
