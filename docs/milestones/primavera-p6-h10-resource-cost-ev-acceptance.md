# Primavera P6-H10 Complete Resource, Schedule, Financial Period, and Earned Value Acceptance Record

**Status:** Accepted  
**Milestone:** P6-H10 — Effective-Dated Resource Rates, Usage/Leveling, Expenses, Financial Periods, and Earned Value  
**Workspace Crates Modified:** `crates/cemp-schedule`, `crates/cemp-primavera`

## 1. Delivered Scope

- **Deterministic `RSRCRATE` Extraction (`crates/cemp-primavera/src/xer_mapping.rs`):**
  - Updated `build_resource_rate_lookup` to sort XER `RSRCRATE` rows chronologically by `(start_date, rsrc_rate_id, row_index)` so shuffled rate tables produce deterministic primary rates.
- **Resource Controls, Leveling & Expenses (`crates/cemp-schedule/src/resource_controls.rs`):**
  - Added `ResourceHierarchyNode`, `RoleDefinition`, `RoleSubstitutionRule`, `RateType`, `ResourceRateBand`, order-independent `resolve_effective_rate_band`, normalized basis-point `ResourceCurve`, and `evaluate_effective_dated_assignment_cost` separating `CostOrigin::CalculatedFromEffectiveRate`, `OverriddenAssignmentRate`, and `ImportedPostedActual`.
  - Added cross-project `compute_resource_usage_by_period` against eligible capacity calendars and repeatable local serial priority leveling `level_resources_local` (`cemp-heuristic-serial-priority.v1`) leaving `Completed` work immutable and preserving `InProgress` starts, paired with `HostLeveledReadbackSnapshot`.
  - Added `ActivityExpense` accrual spreads (`StartOfActivity`, `UniformOverActivity` with deterministic residual allocation, `EndOfActivity`), `ManualFutureBucket`, and `reconcile_spread_sources` failing closed on double-allocation overlaps.
- **Financial Periods & Immutable Audit (`crates/cemp-schedule/src/financial_periods.rs`):**
  - Added `FinancialPeriodLedger` managing `Open` / `Closed` / `Reopened` periods, append-only close/reopen/post audit events, duplicate batch / duplicate period-actual rejection, and `reconcile_period_vs_lifetime_actuals`.
- **Earned Value Management (`crates/cemp-schedule/src/earned_value.rs`):**
  - Added `EarnedValuePolicy` (`PhysicalPercentComplete`, `DurationPercentComplete`, `WeightedSteps`, `ZeroHundredMilestone`, `FiftyFifty` + 4 `EacFormula` modes) and `compute_earned_value` computing `PV`, `EV`, `AC`, `BAC`, `CV`, `SV`, `CPI`, `SPI`, `ETC`, `EAC` with explicit `UndefinedZeroDenominator` and `Unknown` states.
- **Comprehensive Tests (`crates/cemp-schedule/tests/p6_h10_resource_cost_ev_controls_tests.rs`):**
  - Verifies shuffled rate-band invariance, 2-band cost transition + overtime, cross-project overload, repeatable leveling leaving completed work untouched, expense accrual + manual bucket double-count rejection, 2 stored financial periods without duplicate actuals, and EVM with zero-denominator attribution.

## 2. Explicit Scope Boundaries

- `level_resources_local` uses the explicitly labeled CEMP heuristic (`cemp-heuristic-serial-priority.v1`) and is never presented as native Oracle P6 host leveling without an accompanying `HostLeveledReadbackSnapshot` produced on a live P6 installation.
