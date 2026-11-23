# Budget, Resource Cost & Cash Flow Engine (`crates/cemp-schedule`)

**Milestone:** M7.3 — Budget, Resource Cost & Cash Flow Engine  
**Status:** Implemented (`M7.1`–`M7.3` Completed; `M7.4`–`M7.8` Planned)  
**Architecture Context:** [Canonical Schedule Domain Model](cemp-schedule-domain-model.md), [Calendar Engine & Deterministic CPM Core](cemp-schedule-cpm-and-calendar-engine.md), [Primavera P6 Integration Architecture](primavera-p6-integration.md)  
**Milestone Plan:** [M7 Primavera P6 Milestone Plan](../milestones/primavera-p6-milestone-plan-m7.md)

---

## 1. Scope & Architectural Boundaries

M7.3 adds a deterministic, offline financial calculation layer inside `crates/cemp-schedule` operating strictly on `ScheduleModel` (M7.1) and `ScheduleCalculationResult` (M7.2).

- **Vendor-Neutral & Offline-First:** Contains zero Primavera P6 (`XER`/`PMXML`), MS Project, PDF/OCR, MCP, structural (`cemp-structural`, `cemp-dask`), or M8 Python runtime dependencies.
- **Zero Binary Floating Point (`f32`/`f64`):** All monetary calculations, exchange rates, cost aggregations, variance arithmetic, and period residual allocations execute via `ExactDecimal` checked integer math (`i128`, `scale <= 12`).
- **Unknown vs Known Zero Separation:** `CostAmount::Unknown` is never silently treated as zero; completeness flags (`is_complete`, `unknown_item_count`, `unknown_references`) propagate through resource assignments, activity compositions, WBS rollups, project totals, FX base consolidation, cash-flow period series, and cumulative S-curves.
- **No Silent Approval Promotion:** Calculation does not mutate `ScheduleModel::authority_status`.

---

## 2. Module Responsibilities

| Module | Core Types / Functions | Responsibility |
|---|---|---|
| `cost` | `ExactDecimal`, `RoundingMode`, `checked_neg`, `abs`, `round_to_scale`, `checked_div_rounded`, `allocate_proportionally` | Exact decimal scaling, rounding (`HalfUp`, `HalfEven`, `TruncateTowardZero`, `Floor`), division, and exact residual conservation |
| `fx` | `FxConfig`, `FxConverter`, `FxConversionRecord`, `FxError` | Offline FX lookup (direct, opt-in inverse), `effective_date <= as_of_date`, `source_priority` tie-breaking, ambiguity rejection, and rounding-delta audit |
| `resource_cost` | `ActualRateAssumptionPolicy`, `EvaluatedAssignmentCost`, `CostComponentSource`, `traceable_unit_conversion_factor`, `evaluate_resource_assignments` | Resource assignment cost evaluation, explicit cost vs `quantity * unit_cost`, SI mass conversions (`Kilograms <-> Tonnes`), incompatible-unit diagnostics |
| `budget_engine` | `CostCompositionPolicy`, `ActivityCostBasis`, `CostBucketSummary`, `ActivityCostComposition`, `ControlVsResourceVariance`, `compose_activity_costs` | Double-counting prevention across activity control budgets vs resource assignment totals, reconciliation variances, and ambiguity detection |
| `cost_aggregation` | `PhaseCostTotals`, `WbsCostRollup`, `CostAggregationReport`, `BaseCurrencyConsolidation`, `BudgetReconciliationSummary`, `aggregate_project_costs` | Multi-level Project, hierarchical WBS, Activity, Resource, ResourceType, CostAccount, and Currency rollups without cross-currency mixing |
| `cash_flow` | `CashFlowGranularity`, `CashFlowScenario`, `CostDistributionMethod`, `CashFlowConfig`, `CashFlowResult`, `compute_cash_flows` | Working-time weighted distributions across `Daily`, `WeeklyIsoMonday` (Monday–Sunday), and `Monthly` buckets + S-curves for all 5 scenarios |
| `cost_analysis` | `CostEngine`, `CostEngineConfig`, `CostCalculationOutput`, `CostCalculationResult`, `CostCalculationProvenance`, `compute_canonical_cost_result_sha256` | Validation, stale-CPM verification, consolidated diagnostics, provenance binding, and timestamp-invariant SHA-256 verification |

---

## 3. Core Engineering & Accounting Policies

### 3.1 Double-Counting Prevention (`CostCompositionPolicy`)
An activity may carry an activity-level budget (`activity.budgeted_cost`) and/or one or more `ResourceAssignment`s. Effective activity totals never sum both layers together:
- `ResourceDetailTakesPrecedence` *(default)*: Evaluated resource assignment costs govern effective activity costs; `activity.budgeted_cost` (control budget) is preserved separately and reconciled (`control - detail`). Partial known resource detail paired with a known control budget marks completeness `false` and emits `AMBIGUOUS_COST_COMPOSITION`.
- `ActivityControlTakesPrecedence`: Known activity control budgets govern effective costs when present, cross-checked against resource detail without double counting.
- `StrictReconciliation`: Fails closed (`BudgetError::ControlDetailMismatch`) whenever both known control budget and complete resource detail disagree.

### 3.2 Actual Cost Rate Policy (`ActualRateAssumptionPolicy`)
Because M7.1 `Resource::unit_cost` represents a single scalar rate (without historical effective-date rate tables):
- `AllowStaticResourceRateWithAudit` *(default)*: Derives missing `actual_cost` from `actual_quantity * resource.unit_cost` and records mandatory `ACTUAL_DERIVED_FROM_STATIC_UNIT_COST` diagnostics.
- `RequireExplicitActualCost`: Preserves missing explicit `actual_cost` as `CostAmount::Unknown`.

### 3.3 Foreign Exchange (`fx`) & Multi-Currency Separation
- Original currencies are **never** silently mixed inside single sums; `CostBucketSummary` maintains `known_totals_by_currency: BTreeMap<CurrencyCode, ExactDecimal>`.
- Optional reporting-currency consolidation runs explicitly via `FxConfig`.
- `ExchangeRateRecord::rate` follows `target = source * rate`. Inverse lookup (`target = source / rate`) requires `FxConfig::allow_inverse = true`.
- Ties on identical currency pair, `effective_date`, and source priority with different rates fail closed with `FxError::AmbiguousExchangeRate`.

### 3.4 Variance Sign Conventions
For currencies with complete phases:
- `budget_vs_actual_variance = planned - actual` (`> 0` underrun, `< 0` overrun)
- `budget_vs_forecast_variance = planned - (actual + remaining)` (`> 0` projected savings, `< 0` projected overrun)
- `remaining_vs_budget_balance = planned - remaining`

### 3.5 Cash-Flow Scenarios, Calendars & Residual Allocation
- **Scenarios:** `PlannedEarly` (`ES..EF`), `PlannedLate` (`LS..LF`), `Actual` (`actual_start..actual_finish` or to `data_date` when in progress), `RemainingForecast` (scheduled from `max(ES, data_date)`), and `ActualPlusRemaining`.
- **Weights & Calendars:** Positive-duration spans distribute across `Daily`, `WeeklyIsoMonday` (Monday–Sunday ISO weeks), or `Monthly` buckets in exact proportion to `CompiledCalendar` working seconds inside each bucket (`working_duration_between`). Non-working weekends and calendar holidays receive `0` weight. Zero-duration milestones with cost are attributed deterministically to their event period with notice `ZERO_DURATION_MILESTONE_EVENT_COST`.
- **Exact Conservation (`sum == total`):** `ExactDecimal::allocate_proportionally` rounds each positive-weight period to `allocation_scale` (`HalfUp` by default) and assigns any sub-cent rounding residual to the final positive-weight period so `sum(period_amounts) == total` holds identically across all scenarios.

### 3.6 Provenance, Stale Detection & Limitations
- `CostEngine::calculate_with_cpm` runs `ScheduleEngine::verify_provenance`, rejecting stale revisions (`StaleRevision`), modified model inputs (`StaleModelHash`), or cross-project CPM outputs (`ProjectMismatch`).
- `compute_canonical_cost_result_sha256` normalizes `calculated_at` timestamps to Unix epoch so identical models/configs yield byte-for-byte identical hashes across wall-clock runs and input collection permutations.
- **Known Scope Limits (Deferred to M7.4–M7.8):** Resource histograms/leveling, EVM CPI/SPI indices, time-phased historical rate tables, non-linear S-curve resource curves, PDF/XER/PMXML I/O, and MCP handlers remain outside M7.3.
