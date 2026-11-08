# M3.2 Acceptance Record - Engineering tables and unit-aware quantities

**Date:** 2026-11-08  
**Status:** Completed  
**Milestone:** M3.2 of M3

## Implemented

- Extended `cemp-units` with a `Mass` dimension and gram, kilogram, and tonne
  units. Mass and force remain distinct dimensions; no implicit gravity
  conversion exists.
- Added checked finite-value constructors and conversions while preserving the
  existing `Quantity::new` API used by geometry. Deserialization rejects
  non-finite values, and `try_to` exposes conversion failures without silently
  producing invalid values.
- Added checked quantity arithmetic APIs that reject non-finite operands,
  overflow, underflow, and division by zero without changing legacy operators.
  Checked cross-dimensional APIs are limited to dimensionally valid products
  and stress calculations: N/mm² to MPa, N/m² to Pa, and kN/m² to kPa.
- Added lossless CEMP integer cells encoded as deterministic decimal text with
  explicit integer column metadata, preserving the complete `i64` range.
- Added runtime `EngineeringUnit` and `QuantityValue` types for validated
  spreadsheet boundaries. Compatible conversions and explicit decimal-place
  rounding are supported; canonical values are not rounded during calculations.
- Added reusable `EngineeringTable`, `TableDefinition`, `TableColumn`,
  `TableRow`, typed `TableCellValue`, source coordinates, provenance, and
  deterministic validation diagnostics.
- Added `cemp-excel` mapping to and from the existing worksheet/cell model.
  Mapping preserves worksheet names, stable row IDs, quantity units, source
  coordinates, and project provenance through deterministic worksheet metadata.
  Data rows without IDs are rejected, and integer imports reject values outside
  the exact representable `i64` range.

## Boundaries

M3.2 does not implement quantity takeoff, concrete/reinforcement/formwork
calculations, workbook mutation, formula evaluation, Excel MCP tools, or
DXF-to-Excel workflows. Excel quantity headers use a deterministic
`column_id|column_name|unit` representation and a reserved `__cemp_row_id`
column; this is an interoperability format, not a general workbook-editing
protocol.

## Verification

Tests cover length, area, volume, mass, force distinction, finite-value
rejection, serialization unit checks, compatible/incompatible conversions,
negative and zero values, explicit rounding, table validation, typed table
round trips, source-coordinate preservation, metadata/provenance round trips,
deterministic worksheet mapping, invalid table data, missing row IDs, integer
boundaries, lossless integer export/import across the full `i64` range, and
checked arithmetic failure cases. Legacy arithmetic operators remain for
compatibility; future validated calculations must use checked APIs.
