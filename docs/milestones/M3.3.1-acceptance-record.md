# M3.3.1 Acceptance Record - Quantity correctness and reporting hardening

**Date:** 2026-11-08  
**Status:** Completed  
**Milestone:** M3.3.1 of M3

## Hardening changes

- Quantity sources now require non-empty identity and exact project ID,
  revision, and element ID matches.
- Reconciliation validates the expected unit for each `QuantityKind`, rejects
  invalid independent values, reports incompatible units, and treats a missing
  independent total explicitly as zero. Non-zero calculated totals still
  produce a missing-total diagnostic.
- Reconciliation uses documented deterministic tolerances:
  `absolute <= 1e-9 + relative(1e-9) * max(abs(expected), abs(actual))`.
- Excel readback now verifies the workbook's unit cell, table provenance,
  worksheet existence, row identity/count, and semantic equality of every
  reconstructed row. A separate readback entry point supports verification of
  existing workbooks without overwriting them.

## Regression coverage

Tests cover mismatched source element identity, project/revision validation,
wrong physical units with equal numeric values, missing independent totals,
NaN/infinity rejection at the quantity boundary, tolerance behavior, changed
Excel units, changed or missing provenance, missing rows, and deterministic
semantic readback.

## Verification

- `cargo fmt --check`
- `cargo check --workspace --all-targets`
- `cargo test --workspace --all-targets`
- `cargo test --workspace --release`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `git diff --check`

The hardening preserves the M3.3 calculation models and does not add MCP,
formula evaluation, or full DXF-to-quantity automation. Those remain outside
this milestone's scope.
