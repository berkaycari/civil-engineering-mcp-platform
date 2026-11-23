# M3.3 Acceptance Record - Quantity takeoff and reporting

**Date:** 2026-11-08  
**Status:** Completed  
**Milestone:** M3.3 of M3

## Scope

M3.3 adds a deterministic, unit-aware, provenance-linked quantity takeoff
engine and Excel report readback. It supports concrete volume, reinforcement
steel mass, and formwork area for explicit typed inputs.

## Implementation

- Added extensible `QuantityInput`, `QuantityRow`, `QuantityReport`, and
  `QuantitySource` models to `cemp-excel`.
- Concrete and formwork use checked length products from `cemp-units`.
  Reinforcement uses checked mass-per-length, length, and bar-count operations.
- Negative, missing, stale, and non-finite inputs are rejected explicitly.
  Aggregation uses the checked runtime quantity addition API and reports
  reconciliation mismatches as diagnostics.
- Added bounded geometry measurement extraction for supported line, arc, circle,
  and polyline geometry. Missing source handles and invalid closed-polyline
  measurements produce diagnostics; no entity is silently treated as valid.
- Added deterministic quantity worksheet columns for element ID, quantity type,
  calculation inputs, formula, quantity, unit, source/provenance, and validation
  status. The report is reopened with `calamine` and semantically read back.
- Added explicit `__cemp_number` engineering-table metadata so numeric report
  values remain numeric instead of being inferred as lossless integer cells.

## Verification

The focused `cemp-excel` suite covers concrete volume, reinforcement mass,
formwork area, checked overflow behavior, invalid/non-finite inputs,
missing-source and stale-revision detection, aggregation, reconciliation
mismatches, supported geometry extraction, deterministic report generation, and
XLSX creation/readback.

The full workspace quality gates are:

- `cargo fmt --check`
- `cargo check --workspace --all-targets`
- `cargo test --workspace --all-targets`
- `cargo test --workspace --release`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `git diff --check`

## Known limitations and deferred work

- M3.3 consumes explicit typed inputs and bounded geometry measurements; it does
  not infer structural semantics from layers or arbitrary DXF entities.
- Full DXF-to-quantity mapping, explicit exclusion workflows, and end-to-end
  artifact registration are deferred to M3.5.
- Excel formulas are not used for engineering calculations. The existing
  recalculation boundary remains explicit: readback verifies stored report
  values, not external spreadsheet formula evaluation.
- Results require independent professional engineering review; CEMP does not
  claim design certification or code compliance.
