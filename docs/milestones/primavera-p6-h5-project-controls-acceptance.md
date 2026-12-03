# Primavera P6-H5 Acceptance Record — Recurring Project Controls

- **Milestone:** `P6-H5` — Build the recurring project-controls workflow
- **Status:** **PASSED (Software & Deterministic MCP Controls)**
- **Implementation:**
  - [`crates/cemp-schedule/src/project_controls.rs`](../../crates/cemp-schedule/src/project_controls.rs)
  - [`apps/cemp-mcp/src/workflows/scheduling/primavera_hardening.rs`](../../apps/cemp-mcp/src/workflows/scheduling/primavera_hardening.rs) (`cemp_schedule_controls_preview`, `cemp_schedule_controls_apply`)
- **Verified Capabilities:**
  - Immutable `ScheduleSnapshotRecord` registration with canonical `snapshot_sha256` and named `BaselineAssignment`.
  - Cross-revision activity identity reconciliation (`ExactMatch`, `ApprovedRemap`, `AmbiguousMatch`, `Added`, `Removed`, `Split`).
  - Periodic progress update preview and HMAC-approved application with policy enforcement (progress regression, duplicate/conflicting rows, impossible actual sequences, actuals past data date, out-of-sequence progress, approved exceptions).
  - Configurable GAO / P6 Check Schedule style health audit (`HEALTH.DANGLING_LOGIC`, `HEALTH.EXCESSIVE_OR_NEGATIVE_LAG`, `HEALTH.CONSTRAINTS`, `HEALTH.NEGATIVE_FLOAT`, `HEALTH.HIGH_FLOAT`, `HEALTH.OUT_OF_SEQUENCE`, `HEALTH.OVERDUE_MILESTONES`, `HEALTH.BASELINE_GAPS`, `HEALTH.MATERIAL_VARIANCE`).
  - Compact structured `BaselineVarianceReport` preserving baseline SHA-256, milestone finish slip, float delta, critical-path shifts, cost delta, unmatched rows, and approved overrides.
- **Verification Evidence:**
  - `cargo test -p cemp-schedule --test p6_h5_project_controls_tests` (`3 passed; 0 failed`)
  - Exercised end-to-end via MCP stdio JSON-RPC (`cemp_schedule_controls_preview` / `cemp_schedule_controls_apply`) in `p6_h12_both_journeys_via_actual_mcp_stdio_calls`.
