# M7.3 Acceptance Record — Budget, Resource Cost & Cash Flow Engine

**Date:** 2026-11-14  
**Milestone:** M7.3 — Budget, Resource Cost & Cash Flow Engine (`crates/cemp-schedule`)  
**Status:** **ACCEPTED**  
**Branch:** `main`  
**Previous Accepted Commit:** `aaab9a1c27a917874cef8bb1f135cbb5e833905f` (M7.2 — Calendar Engine & Deterministic CPM Core)

---

## 1. Scope & Architectural Contract

M7.3 implements a deterministic financial calculation layer on top of `ScheduleModel` (M7.1) and `ScheduleCalculationResult` (M7.2) strictly inside `crates/cemp-schedule`. The engine remains completely vendor-neutral and offline-capable, with zero dependency on `cemp-structural`, `cemp-dask`, RFEM, AutoCAD, SAP2000, ETABS, Primavera P6 (`XER`/`PMXML`), PDF/OCR tools, MCP handlers, or M8 Python runtimes.

### Implemented Capabilities

1. **Exact Monetary Arithmetic & Conservation (`src/cost.rs`):**
   - Added `RoundingMode` (`HalfUp`, `HalfEven`, `TruncateTowardZero`, `Floor`), `checked_neg`, `abs`, `round_to_scale`, `checked_div_rounded`, and `ExactDecimal::allocate_proportionally` (integer cross-scaled division without `f32`/`f64`, failing closed on zero divisors, overflow, or scales exceeding `MAX_DECIMAL_SCALE = 12`).
   - Proportional allocation deterministically assigns any rounding residual to the final positive-weight bucket so `sum(allocated) == total` holds identically for both positive and negative amounts.
2. **Offline Foreign Exchange & Provenance (`src/fx.rs`):**
   - `FxConverter`, `FxConfig`, `FxConversionRecord`, `FxError`: explicit `target = source * rate` (direct) and opt-in `allow_inverse` (`target = source / rate`), `effective_date <= as_of_date`, ordered `source_priority`, `AmbiguousExchangeRate` fail-closed detection on conflicting equal-date/priority records, `rounding_delta` capture, and original-currency identity preservation.
3. **Resource Assignment Costing (`src/resource_cost.rs`):**
   - Evaluates planned, actual, and remaining costs for every `ResourceAssignment` paired with its `Resource` (`Labor`, `Equipment`, `Material`, `Other`).
   - Supports explicit assignment costs (`ExplicitAssignmentCost`), derived `quantity * unit_cost` (`QuantityTimesUnitCost`), explicit `Kilograms <-> Tonnes` SI mass conversion (`traceable_unit_conversion_factor`), and incompatible-unit diagnostics (`INCOMPATIBLE_RESOURCE_UNIT`).
   - Enforces explicit `ActualRateAssumptionPolicy` (`AllowStaticResourceRateWithAudit` emitting `ACTUAL_DERIVED_FROM_STATIC_UNIT_COST` vs `RequireExplicitActualCost`).
4. **Non-Double-Counted Activity Budget Composition (`src/budget_engine.rs`):**
   - `compose_activity_costs` evaluates `CostCompositionPolicy::ResourceDetailTakesPrecedence`, `ActivityControlTakesPrecedence`, and `StrictReconciliation`.
   - Never adds activity control budgets on top of resource assignments; preserves both ledgers, computes `ControlVsResourceVariance` (`control - detail`), and marks partial resource detail + control budget as incomplete (`AMBIGUOUS_COST_COMPOSITION`).
   - Propagates explicit `CostAmount::Unknown` separately from known `0` via `CostBucketSummary` (`is_complete`, `unknown_item_count`, `unknown_references`).
5. **Multi-Level Aggregations & Variances (`src/cost_aggregation.rs`):**
   - `aggregate_project_costs` aggregates across Project, hierarchical `WbsCostRollup` (multi-level recursive rollups + top-level WBS reconciliation against Project totals), Activity, Resource, ResourceType, CostAccount, and Currency slices without silent currency mixing, plus optional `BaseCurrencyConsolidation` via `FxConverter`.
   - Applies documented signed variance conventions (`budget_vs_actual = planned - actual`, `budget_vs_forecast = planned - (actual + remaining)`, `remaining_vs_budget_balance = planned - remaining`).
6. **Time-Phased Cash Flows & Cumulative S-Curves (`src/cash_flow.rs`):**
   - Computes deterministic period series and cumulative S-curves across `Daily`, `WeeklyIsoMonday` (Monday–Sunday), and `Monthly` granularities and all 5 scenarios (`PlannedEarly`, `PlannedLate`, `Actual`, `RemainingForecast`, `ActualPlusRemaining`) using M7.2 `CompiledCalendar` working time (`working_duration_between`).
   - Handles zero-duration milestones (`ZERO_DURATION_MILESTONE_EVENT_COST`), missing CPM dates, incomplete actuals (`INCOMPLETE_ACTUAL_DATE_HISTORY`), and incomplete remaining forecasts (`INCOMPLETE_REMAINING_FORECAST`).
7. **Orchestration, Stale-CPM Detection & Canonical Hashing (`src/cost_analysis.rs`):**
   - `CostEngine::calculate`, `calculate_with_config`, `calculate_with_cpm`, `verify_provenance`, and timestamp-invariant `compute_canonical_cost_result_sha256`.
   - Fails closed via `ScheduleEngine::verify_provenance` on stale revisions, modified inputs, or mismatched project IDs without altering `ScheduleModel::authority_status`.

---

## 2. Modified & Created Files

- `crates/cemp-schedule/src/cost.rs`
- `crates/cemp-schedule/src/lib.rs`
- `crates/cemp-schedule/src/fx.rs` *(new)*
- `crates/cemp-schedule/src/resource_cost.rs` *(new)*
- `crates/cemp-schedule/src/budget_engine.rs` *(new)*
- `crates/cemp-schedule/src/cost_aggregation.rs` *(new)*
- `crates/cemp-schedule/src/cash_flow.rs` *(new)*
- `crates/cemp-schedule/src/cost_analysis.rs` *(new)*
- `crates/cemp-schedule/tests/cost_and_fx_tests.rs` *(new)*
- `crates/cemp-schedule/tests/cash_flow_and_scurve_tests.rs` *(new)*
- `crates/cemp-schedule/tests/cost_performance_tests.rs` *(new)*
- `docs/architecture/cemp-schedule-cost-and-cashflow-engine.md` *(new)*
- `docs/architecture/cemp-schedule-domain-model.md`
- `docs/milestones/primavera-p6-milestone-plan-m7.md`
- `docs/milestones/budget-cashflow-acceptance-m7.3.md` *(this record)*
- `ROADMAP.md`

---

## 3. Local Verification Evidence & Performance

All checks ran strictly offline on Windows (`main`), without remote CI or `origin` push per M7.3 requirements:

- `cargo fmt --all -- --check` — **PASSED**
- `cargo check --workspace --all-targets` — **PASSED**
- `cargo clippy --workspace --all-targets -- -D warnings` — **PASSED** (`0` warnings)
- `cargo test --workspace --all-targets` — **PASSED**
- `cargo test --workspace --release` — **PASSED**
- `git diff --check` — **PASSED**
- `cemp-schedule` breakdown (`37` integration tests + `1` compile-fail doctest across debug & release):
  - `cost_and_fx_tests`: `4` passed (`ExactDecimal` rounding/division/allocation conservation, resource costing & SI conversions & static-rate audit policy, double-counting prevention & strict/ambiguous composition, FX direct/inverse/priority/effective-date/ambiguity)
  - `cash_flow_and_scurve_tests`: `3` passed (Daily/Weekly ISO Monday/Monthly buckets, Early vs Late divergence, 5/6/7-day calendars & holidays & milestone event cost, cross-year S-curves, unknown/incomplete actuals & remaining forecasts, WBS rollups & multi-currency FX consolidation & variances, stale CPM rejection, canonical SHA-256 invariance across shuffled collections and varying `calculated_at`)
  - `cost_performance_tests`: `1` passed (verified exact totals, WBS reconciliation, and cash-flow period sums across `100` / `1,000` / `10,000` activities and `200` / `2,000` / `20,000` resource assignments):
    - Debug: `100` acts (`1` period): `50 ms`; `1,000` acts (`10` periods): `505 ms`; `10,000` acts (`92` periods): `10,541 ms`
    - Release: `100` acts (`1` period): `6 ms`; `1,000` acts (`10` periods): `61 ms`; `10,000` acts (`92` periods): `734 ms`
  - Existing M7.1 + M7.2 suites (`calendar_engine_tests` `5`, `cpm_engine_tests` `6`, `cpm_performance_tests` `1`, `domain_entities_tests` `7`, `schedule_model_validation_tests` `10`, `ids.rs` doctest `1`) — all **PASSED**

---

## 4. Known Scope Boundaries & Deferred Work

- **Not in M7.3 (Deferred):** Earned Value Management (`CPI`/`SPI`/`EAC`) indices, time-phased historical rate cards, non-linear S-curve resource curves, resource leveling/histograms, PDF extraction/human-review workflows (`M7.4`), Primavera P6 `XER`/`PMXML` adapters (`M7.5`–`M7.6`), MCP tool wiring (`M7.7`), and live P6 interoperability testing (`M7.8`).
- **Workspace Validation Boundary Note:** M7.1 `ScheduleModel::validate_strict` still treats different units between `Resource` and `ResourceAssignment` as a validation error (`RESOURCE_UNIT_MISMATCH`), whereas `resource_cost::evaluate_resource_assignments` supports traceable `Kilograms <-> Tonnes` conversions directly at the unit-cost level.
