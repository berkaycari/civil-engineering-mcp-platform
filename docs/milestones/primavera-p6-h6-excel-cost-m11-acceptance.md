# Primavera P6-H6 Integrated Primavera, Excel Cost/S-Curve, and M11 Lineage Acceptance Record

**Status:** Accepted  
**Milestone:** P6-H6 — Integrated Primavera + Excel Cost/S-Curve + M11 Lineage & Revision Impact  
**Workspace Crates Modified:** `apps/cemp-mcp`

## 1. Delivered Scope

- **Project Controls Workflow (`apps/cemp-mcp/src/workflows/m11_project_controls.rs`):**
  - Exported cleanly through `apps/cemp-mcp/src/workflows/mod.rs`.
  - Implemented `validate_project_controls_lineage`: fails closed with `STALE_LINKED_QUANTITY` on revision or SHA-256 mismatch and `UNEXPLAINED_MANY_TO_MANY_ALLOCATION` when element allocation fractions fail to sum to `1.0` or split/merge without explicit `allocation_rationale`.
  - Implemented `build_project_controls_workbook`: generates a typed 6-worksheet `cemp_excel::WorkbookSpec` (`WorkPackages`, `ResourcesAndRates`, `CostAccounts`, `CashFlowWeekly`, `CashFlowMonthly`, `LineageProvenance`), keeps `CostAmount::Unknown` explicitly distinct (`"UNKNOWN"`) from explicit `0.00` costs, includes resource units/rate effective dates and explicit P6 time-phased boundary notes, and enforces currency reconciliation across WBS, cost accounts, weekly cash flows, and monthly cash flows within `0.01`.
  - Implemented `preview_project_controls_revision_impact`: produces deterministic per-activity finish/forecast deltas linked back to exact changed CAD/BOQ elements, quantities, artifact SHA-256 digests, and monthly cash-flow S-curve period deltas.
  - Implemented `execute_project_controls_bundle` and `verify_project_controls_bundle`: materializes schedule JSON, `.xlsx`, strict `.xer`, structurally verified `.xml` (PMXML), registers every artifact under lock in `manifest.json`, and verifies Excel sheet cells and manifest integrity on disk.
- **Integration Test (`apps/cemp-mcp/tests/p6_h6_project_controls_m11_test.rs`):**
  - Exercises a 2-revision engineering/construction schedule producing schedule + 6-sheet Excel + XER/PMXML + manifest verification, `Unknown` vs `0`, `0.01` reconciliation, stale link & unexplained split rejections, and revision-impact traceability back to `CAD-PIER-FND`.

## 2. Verification Summary

- Verified alongside full workspace debug + release test gates, `cargo fmt`, `cargo check`, `cargo clippy -- -D warnings`, and `git diff --check`.

## 3. Explicit Scope Boundaries

- Native Oracle P6 non-linear resource curves, stored financial-period actuals, live P6 GUI/DB runtime execution, and official Oracle `p6apibo.xsd` schema validation are **not claimed**; Excel sheets record `P6_TIME_PHASED_ASSUMPTION_NOTE` and PMXML validates against the local synthetic XSD profile.
