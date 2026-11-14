# M7 Milestone Plan — Primavera P6 Integration & Deterministic CPM Scheduling

**Status:** In Progress (`M7.1`–`M7.2` Completed; `M7.3`–`M7.8` Planned)
**Architecture Reference:** [Primavera P6 Integration Architecture](../architecture/primavera-p6-integration.md), [Canonical Schedule Domain Model](../architecture/cemp-schedule-domain-model.md), [Calendar Engine & Deterministic CPM Core](../architecture/cemp-schedule-cpm-and-calendar-engine.md)
**ADR Reference:** [ADR-006: Primavera P6 Integration & Canonical Schedule Domain Strategy](../adr/ADR-006-primavera-p6-and-schedule-domain-strategy.md)
**Acceptance Records:** [M7.1 Acceptance](M7.1-canonical-schedule-domain-acceptance.md), [M7.2 Acceptance](M7.2-calendar-cpm-acceptance.md)
**Prerequisites:** M6.8 completion (`M6.8.6`–`M6.8.7`). Zero dependency on `M8` (Python Engineering Worker Runtime).

---

## 1. Sub-Milestone Breakdown

### M7.1 — Canonical Schedule Domain Model (**COMPLETED**)
- **Objective:** Establish the vendor-neutral Rust scheduling domain model in `crates/cemp-schedule` compatible with Primavera P6 and future MS Project adapters.
- **Scope:** Strongly typed IDs, integer-second time representation (`1 tick = 1 second`), explicit date/time variants, exact decimal monetary amounts (`ExactDecimal`), unknown-vs-zero cost semantics (`CostAmount`), core entities (`Project`, `WbsElement`, `Activity`, `Dependency`, `Calendar`, `Resource`, `ResourceAssignment`, `CostAccount`, `ExchangeRateRecord`, `ScheduleConstraint`, `ScheduleCalculationResult`), `adapter_extensions` bags, explicit `CempRevisionBinding` contract, `#[serde(deny_unknown_fields)]`, canonical JSON/SHA-256, and structured validation (`ScheduleModel::validate`).
- **Dependencies:** Pure workspace Rust dependencies only (`serde`, `serde_json`, `thiserror`, `schemars`, `chrono`, `uuid`, `sha2`, `hex`); decoupled from `cemp-structural`, `cemp-dask`, and `cemp-project` via `CempRevisionBinding`.
- **Deliverables:** `crates/cemp-schedule` workspace member with typed canonical schema, serde serialization, canonical SHA-256 hashing, validation, design documentation, and acceptance record.
- **Tests:** `18` offline tests (`7` domain entity tests, `10` validation/round-trip/determinism tests, `1` `compile_fail` ID type-safety doctest).
- **Security Boundaries:** Strict `#[serde(deny_unknown_fields)]` on core contracts; zero dependency on `cemp-structural`, `cemp-dask`, or external processes; schedule model validity never grants structural `EngineeringChecked`.
- **Acceptance Criteria:** Met — see [M7.1 Acceptance Record](M7.1-canonical-schedule-domain-acceptance.md).
- **Out of Scope:** CPM calculation, cash flow, PDF parsing, XER/PMXML I/O, MCP tool wiring.

### M7.2 — Calendar Engine & Deterministic CPM Core (**COMPLETED**)
- **Objective:** Implement deterministic working-calendar arithmetic, DAG validation, Forward/Backward pass, and float analysis.
- **Scope:** 5/6/7-day calendars, holidays, special working exceptions, activity-specific vs project default calendars, working time intervals, timezone (`chrono-tz` + fixed offsets)/integer-tick time representation, `FS`/`SS`/`FF`/`SF` relationships, positive/negative lag with explicit `lag_calendar_basis`, all 10 constraint types (`Hard` vs `PreferredTarget`), multi-critical-path support, negative float, and relationship-aware Free Float.
- **Dependencies:** `M7.1`.
- **Deliverables:** `calendar_engine`, `graph`, `constraints_engine`, `cpm`, and `analysis` modules in `crates/cemp-schedule` (`CalendarRegistry`, `CompiledCalendar`, `ScheduleDag`, `run_cpm`, `ScheduleEngine`).
- **Tests:** Offline calendar, constraint, CPM analytical, property-style inverse, determinism/provenance, and 100/1,000/10,000 scalability tests (`calendar_engine_tests`, `cpm_engine_tests`, `cpm_performance_tests`).
- **Security Boundaries:** Bounded graph/calendar traversal (`MAX_CALENDAR_SEARCH_DAYS`, `max_critical_paths`), zero floating-point schedule drift, fail-closed on dangling, cyclic, non-working strict pin, DST ambiguity/gap, or stale revision references.
- **Acceptance Criteria:** Met — see [M7.2 Acceptance Record](M7.2-calendar-cpm-acceptance.md).
- **Out of Scope:** Resource leveling, Monte Carlo simulation, Python worker execution, budget/S-curves (`M7.3`), PDF extraction (`M7.4`), XER/PMXML (`M7.5`–`M7.6`), MCP tools (`M7.7`).

### M7.3 — Budget, Resource Cost & Cash Flow Engine
- **Objective:** Implement deterministic cost aggregation, time-phased distribution, and S-curve generation decoupled from CPM internals.
- **Scope:** Activity fixed budgets, resource `unit_cost * quantity`, planned/actual/remaining costs, explicit currency & FX provenance, daily/weekly/monthly distributions, cumulative S-curve, Early Start vs Late Start cash-flow scenarios, extensible distribution strategy (linear baseline), and explicit unknown-cost vs zero-cost semantics.
- **Dependencies:** `M7.1`, `M7.2`.
- **Deliverables:** `BudgetEngine` and `CashFlowEngine` in `crates/cemp-schedule`.
- **Tests:** Fixed budget, unit-price × quantity, multi-resource, multi-currency rejection/FX provenance, daily/weekly/monthly buckets, cumulative S-curve conservation, Early vs Late S-curve divergence, missing-budget flagging (never silent `0.0`).
- **Security Boundaries:** Reject NaN/infinity/negative invalid costs and silent currency mixing.
- **Acceptance Criteria:** Sum of distributed periodic costs equals total planned/remaining cost within exact tolerance; missing budgets trigger explicit review flags.
- **Out of Scope:** Earned Value Management (EVM) forecasting variants beyond planned/actual/remaining, accounting/ERP integration.

### M7.4 — PDF-to-Schedule Extraction Contract, Provenance & Human Review
- **Objective:** Define the structured extraction contract, source provenance (`pdf_page`, `table_id`, `row_index`), uncertainty reporting, and mandatory Human Review Gate.
- **Scope:** Ingestion contract for LLM-extracted schedule data, ambiguity/conflict flags (unreadable duration, ambiguous link, missing code, unexplained budget, conflicting dates), preview summary generation, and approval-token enforcement blocking unapproved exports.
- **Dependencies:** `M7.1`, `M7.2`, `M7.3`.
- **Deliverables:** Extraction contract schema, provenance validator, and Human Review Gate state machine in `crates/cemp-schedule`.
- **Tests:** Missing/ambiguous field detection, conflicting date rejection, export blocked when unapproved/unresolved flags exist, provenance preservation through calculation.
- **Security Boundaries:** No PDF OCR engine inside `cemp-schedule`; LLM cannot bypass review gate or self-approve deliverables.
- **Acceptance Criteria:** Unresolved extraction ambiguities deterministically block final export until human review and explicit approval are recorded.
- **Out of Scope:** Built-in PDF OCR or vision parsing inside Rust core.

### M7.5 — Primavera XER Read Adapter & Schedule Audit
- **Objective:** Parse Primavera P6 `.xer` files into the Canonical Schedule Model and perform deterministic schedule audits.
- **Scope:** Read `PROJECT`, `PROJWBS`, `TASK`, `TASKPRED`, `TASKRSRC`, `CALENDAR`, `UDF` and reference tables; map into canonical entities; audit dangling logic, cycles, negative float, high float, and open-ended activities.
- **Dependencies:** `M7.1`, `M7.2`, `M7.3`.
- **Deliverables:** `XerReader` and `ScheduleAuditor` in `crates/cemp-schedule`.
- **Tests:** Valid XER, malformed XER, missing required tables, missing primary keys, dangling foreign keys, encoding edge cases, audit diagnostic accuracy.
- **Security Boundaries:** Workspace path containment, bounded file/line size limits, read-only non-destructive parsing.
- **Acceptance Criteria:** Valid XER files round-trip into canonical models and produce accurate audit diagnostics; malformed/incomplete XERs fail closed with structured errors.
- **Out of Scope:** XER writing, live P6 database access.

### M7.6 — Primavera PMXML / XER Export Adapter
- **Objective:** Implement non-destructive `XER` and `PMXML` export adapters with structural, reference, schema, and SHA-256 integrity checks.
- **Scope:** Template-assisted XER writer (validating all tables, keys, date formats, encoding, delimiters, WBS/TASK/TASKPRED/CALENDAR/TASKRSRC links), PMXML writer/reader with XSD schema validation, non-destructive versioned file creation, SHA-256 digest generation, and `cemp-project` revision binding.
- **Dependencies:** `M7.4`, `M7.5`.
- **Deliverables:** `XerWriter`, `PmxmlAdapter`, and non-destructive export pipeline in `crates/cemp-schedule` + `cemp-project`.
- **Tests:** Valid PMXML generation & XSD validation, malformed XML rejection, XER export structural/key verification, non-overwrite verification (original untouched), offline XER/PMXML export-then-readback comparison.
- **Security Boundaries:** Never overwrite original user files; require explicit human approval; SHA-256 proves integrity/revision binding only (not engineering correctness).
- **Acceptance Criteria:** Exported XER and PMXML files pass offline structural, foreign-key, schema, and readback checks with deterministic SHA-256 manifest records.
- **Out of Scope:** Live P6 GUI automation or direct SQL writes.

### M7.7 — MCP Tool Integration & Security
- **Objective:** Expose the six unified scheduling MCP tools in `apps/cemp-mcp` with full validation, what-if dry-run, schedule comparison, and path/approval security.
- **Scope:** Thin MCP handlers for `build_and_calculate_schedule`, `validate_schedule_model`, `export_primavera_file`, `read_and_audit_schedule`, `simulate_what_if_scenario`, and `compare_schedules` (including Activity ID change matching & ambiguity reporting).
- **Dependencies:** `M7.4`, `M7.5`, `M7.6`.
- **Deliverables:** MCP tool registrations, JSON schemas, workflow handlers, and integration tests in `apps/cemp-mcp`.
- **Tests:** Input/output schema validation, error handling, deterministic outputs, path traversal blocking, workspace containment, oversized/malformed file rejection, original-file immutability under what-if & export.
- **Security Boundaries:** No arbitrary file access outside workspace, no unapproved export, original model immutable during `simulate_what_if_scenario`.
- **Acceptance Criteria:** All 6 MCP tools pass end-to-end Rust integration tests and security boundary checks.
- **Out of Scope:** Live Primavera P6 GUI/COM/REST execution.

### M7.8 — Live P6 Interoperability, Round-Trip Tests & Final Acceptance
- **Objective:** Verify exported XER and PMXML artifacts against real Primavera P6 (when available), run export -> P6 import -> P6 re-export -> CEMP readback comparison, and produce the M7 Acceptance Record.
- **Scope:** Live P6 import smoke tests, round-trip comparison against synthetic and real P6 sample files, full Rust workspace quality gates, and final acceptance documentation.
- **Dependencies:** `M7.7`.
- **Deliverables:** Live interoperability test report, sample-file round-trip evidence, and `docs/milestones/M7-acceptance-record.md`.
- **Tests:** Real P6-generated XER/PMXML readback, CEMP-exported XER/PMXML import into target P6 version, re-export round-trip diff.
- **Security Boundaries:** Explicit distinction between offline synthetic verification and live P6 verification; never claim live P6 compatibility from synthetic tests alone.
- **Acceptance Criteria:** All offline quality gates pass (`fmt`, `check`, `test`, `test --release`, `clippy -D warnings`); live P6 import/round-trip results (or explicit environment unavailability) are truthfully documented in the acceptance record.
- **Out of Scope:** Direct P6 database writes or M8 Python worker runtime features.

---

## 2. M7 Test & Acceptance Strategy Summary

- **CPM:** Single activity, FS chain, SS/FF/SF, positive/negative lag, multi-predecessor/successor, cycles, disconnected activities, multiple critical paths, negative float, mixed-calendar activities.
- **Calendar:** 5/6/7-day calendars, holidays, special workdays, activity-specific calendars, weekend start/finish boundaries.
- **Budget:** Fixed activity budget, unit price × quantity, multi-resource, multi-currency, daily/weekly/monthly distribution, cumulative S-curve, missing budget handling.
- **File Adapter:** Valid/corrupt XER, missing tables/keys, dangling foreign keys, valid/corrupt PMXML, schema mismatch, export-readback round-trip.
- **MCP:** Schema validation, error handling, determinism, path traversal protection, workspace boundaries, large/malformed inputs, source immutability.
- **Truthfulness Rule:** Real Primavera P6 sample files and live import tests must be used where available; if live P6 testing is not executed, the acceptance record must explicitly state that live P6 import is **NOT VERIFIED** and must never present synthetic test passes as live P6 acceptance.
