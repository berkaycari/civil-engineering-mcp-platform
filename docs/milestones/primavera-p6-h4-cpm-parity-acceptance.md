# Primavera P6-H4 CPM Parity and Progressed Modes Acceptance Record

**Status:** Accepted  
**Milestone:** P6-H4 — Deterministic CPM Parity, Progressed Modes & Multiple Float Paths  
**Workspace Crates Modified:** `crates/cemp-schedule`

## 1. Delivered Scope

- **CPM Engine Extensions (`crates/cemp-schedule/src/cpm.rs`):**
  - Added `OutOfSequenceMode` (`RetainedLogic` default, `ProgressOverride`, `ActualDates`), `CriticalPathMethod` (`TotalFloatThreshold` default, `LongestPath`), and `MultipleFloatPath`.
  - Extended `CpmConfig` with `out_of_sequence_mode` and `critical_path_method` without breaking any default or existing callers.
  - Added progressed scheduling support honoring `project.data_date`, `ActivityStatus::Completed` (`actual_start` / `actual_finish`), `ActivityStatus::InProgress` / `Suspended` (`remaining_duration`), consistent edge activation across forward/backward/free-float passes, `LongestPath` backward driving-edge traversal, and deterministic `compute_multiple_float_paths`.
- **P6 Parity & Unsupported Boundary Diagnostics (`crates/cemp-schedule/src/p6_parity.rs`):**
  - Implemented `P6ScheduleSettingsProfile` (`engine_version = "cemp-cpm-h4.v1"`), `inspect_unsupported_scheduling_boundaries` (flagging `ResourceDependent`, `LevelOfEffort`, `WbsSummary`), `ExpectedActivityReference`, `P6ParityMismatch`, `CpmParityReport`, and `evaluate_cpm_parity`.
  - Exported all new types and functions cleanly via `crates/cemp-schedule/src/lib.rs`.
- **Parity Regression Suite (`crates/cemp-schedule/tests/p6_h4_cpm_parity_tests.rs`):**
  - Verifies FS/SS/FF/SF relationships, positive and negative lags, `LagCalendarBasis` variants (`PredecessorCalendar`, `SuccessorCalendar`, `ProjectDefaultCalendar`, `TwentyFourHourCalendar`), split shifts, night shifts, holidays/exceptions, constraints, milestones, open ends, shuffled-input determinism, discriminating out-of-sequence behavior across `RetainedLogic` / `ProgressOverride` / `ActualDates`, `LongestPath` vs `TotalFloatThreshold`, `compute_multiple_float_paths`, and mismatch attribution.

## 2. Verification Summary

- `cargo fmt --all -- --check` — passed
- `cargo check --workspace --all-targets` — passed
- `cargo clippy --workspace --all-targets -- -D warnings` — passed
- `cargo test -p cemp-schedule -p cemp-primavera --all-targets` — passed (including all P6-H4 tests)
- `git diff --check` — passed

## 3. Explicit Scope Boundaries

- Live Oracle Primavera P6 Pro/EPPM runtime comparison is **not verified** in this offline workspace; reference checks use hand-calculated fixtures and `CpmParityReport`.
- Resource leveling, dynamic `LevelOfEffort` hammock spanning, and `WbsSummary` rollup timing are explicitly surfaced via `inspect_unsupported_scheduling_boundaries` rather than implicitly emulated.
