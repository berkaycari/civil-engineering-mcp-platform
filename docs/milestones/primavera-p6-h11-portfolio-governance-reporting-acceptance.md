# Primavera P6-H11 Portfolio, Governance, Headless Reporting, and Timesheet Acceptance Record

**Status:** Accepted  
**Milestone:** P6-H11 — Portfolio Read Models, Threshold/Issue/Risk/Document Governance, Headless Reporting, and Scoped Timesheet Intake  
**Workspace Crates Modified:** `crates/cemp-schedule`

## 1. Delivered Scope

- **Portfolio & Cross-Project Read Models (`crates/cemp-schedule/src/portfolio_governance.rs`):**
  - Modeled `EpsNode`, `ObsNode`, `PortfolioProjectEntry` (`Accessible` vs `ClosedOrInaccessible`), shared resource demand aggregation, OBS ownership grouping, and collision-free `(ProjectId, ActivityId)` indexing.
- **Governance Registers (`ThresholdDefinition`, `IssueRegisterEntry`, `RiskRegisterEntry`, `WorkProductDocumentRef`):**
  - Deterministic threshold evaluation across total float & cost variance thresholds, and fail-closed `validate_work_product_document_ref` blocking path traversal, absolute paths, and unauthorized caller roles without dereferencing files automatically.
- **Headless Native Reporting (`generate_headless_schedule_report`):**
  - Produces reproducible `cemp-native-json.v1` artifacts carrying explicit data date, baseline ID, filters, date axis policy, currency, selection SHA-256, output SHA-256, and `native_p6_layout_preserved = false`.
- **Scoped Timesheet Intake (`reconcile_pending_timesheets`):**
  - Enforces allowed project scope, holds unapproved `PendingHumanApproval` / `RejectedByOwner` submissions separately from approved entries, and distinguishes connected vs host-only operator actions.
- **Test Suite (`crates/cemp-schedule/tests/p6_h11_portfolio_governance_reporting_tests.rs`):**
  - Validates a multi-project fixture with identical activity codes across projects, closed external link references, threshold triggers, document security checks, reproducible headless reports, and scoped timesheet reconciliation.

## 2. Explicit Scope Boundaries

- Native Oracle Primavera P6 Visualizer layout files (`.plf`) and live EPPM Team Member posting endpoints remain outside offline scope; headless artifacts explicitly identify themselves as `cemp-native-json.v1` with `native_p6_layout_preserved = false`.
