# M7 Milestone Plan — Primavera P6 Integration & Deterministic CPM Scheduling

**Status:** Partial / Completed Software & Offline + Genuine-XER Verification (`M7.1`–`M7.7` Completed; `M7.8` Partial — Software, Genuine P6 `.xer` Readback, `25.12` Cross-Format Round-Trip & MCP E2E Passed; Live P6 DB/GUI Import & Oracle PMXML `.xsd` Unverified)
**Architecture Reference:** [Primavera P6 Integration Architecture](../architecture/primavera-p6-integration.md), [Canonical Schedule Domain Model](../architecture/cemp-schedule-domain-model.md), [Calendar Engine & Deterministic CPM Core](../architecture/cemp-schedule-cpm-and-calendar-engine.md), [Budget, Resource Cost & Cash Flow Engine](../architecture/cemp-schedule-cost-and-cashflow-engine.md), [Extraction Contract](../architecture/cemp-schedule-extraction-contract.md), [Provenance & Human Review](../architecture/cemp-schedule-provenance-and-human-review.md), [Primavera XER Read Adapter](../architecture/cemp-primavera-xer-read-adapter.md), [Primavera XER Mapping](../architecture/cemp-primavera-xer-mapping.md), [Primavera XER Export Adapter](../architecture/cemp-primavera-xer-export-adapter.md), [Primavera PMXML Export Adapter](../architecture/cemp-primavera-pmxml-export-adapter.md), [Primavera Export Mapping](../architecture/cemp-primavera-export-mapping.md), [MCP Scheduling Tools](../architecture/cemp-mcp-scheduling-tools.md), [MCP Scheduling Security](../architecture/cemp-mcp-scheduling-security.md)
**ADR Reference:** [ADR-006: Primavera P6 Integration & Canonical Schedule Domain Strategy](../adr/ADR-006-primavera-p6-and-schedule-domain-strategy.md)
**Acceptance Records:** [M7.1 Acceptance](canonical-schedule-domain-acceptance-m7.1.md), [M7.2 Acceptance](calendar-cpm-acceptance-m7.2.md), [M7.3 Acceptance](budget-cashflow-acceptance-m7.3.md), [M7.4 Acceptance](extraction-review-acceptance-m7.4.md), [M7.5 Acceptance](xer-read-adapter-acceptance-m7.5.md), [M7.6 Acceptance](primavera-export-acceptance-m7.6.md), [M7.7 Acceptance](mcp-integration-acceptance-m7.7.md), [M7.8 Final Acceptance](primavera-p6-interoperability-final-acceptance-m7.8.md)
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
- **Acceptance Criteria:** Met — see [M7.1 Acceptance Record](canonical-schedule-domain-acceptance-m7.1.md).
- **Out of Scope:** CPM calculation, cash flow, PDF parsing, XER/PMXML I/O, MCP tool wiring.

### M7.2 — Calendar Engine & Deterministic CPM Core (**COMPLETED**)
- **Objective:** Implement deterministic working-calendar arithmetic, DAG validation, Forward/Backward pass, and float analysis.
- **Scope:** 5/6/7-day calendars, holidays, special working exceptions, activity-specific vs project default calendars, working time intervals, timezone (`chrono-tz` + fixed offsets)/integer-tick time representation, `FS`/`SS`/`FF`/`SF` relationships, positive/negative lag with explicit `lag_calendar_basis`, all 10 constraint types (`Hard` vs `PreferredTarget`), multi-critical-path support, negative float, and relationship-aware Free Float.
- **Dependencies:** `M7.1`.
- **Deliverables:** `calendar_engine`, `graph`, `constraints_engine`, `cpm`, and `analysis` modules in `crates/cemp-schedule` (`CalendarRegistry`, `CompiledCalendar`, `ScheduleDag`, `run_cpm`, `ScheduleEngine`).
- **Tests:** Offline calendar, constraint, CPM analytical, property-style inverse, determinism/provenance, and 100/1,000/10,000 scalability tests (`calendar_engine_tests`, `cpm_engine_tests`, `cpm_performance_tests`).
- **Security Boundaries:** Bounded graph/calendar traversal (`MAX_CALENDAR_SEARCH_DAYS`, `max_critical_paths`), zero floating-point schedule drift, fail-closed on dangling, cyclic, non-working strict pin, DST ambiguity/gap, or stale revision references.
- **Acceptance Criteria:** Met — see [M7.2 Acceptance Record](calendar-cpm-acceptance-m7.2.md).
- **Out of Scope:** Resource leveling, Monte Carlo simulation, Python worker execution, budget/S-curves (`M7.3`), PDF extraction (`M7.4`), XER/PMXML (`M7.5`–`M7.6`), MCP tools (`M7.7`).

### M7.3 — Budget, Resource Cost & Cash Flow Engine (**COMPLETED**)
- **Objective:** Implement deterministic cost aggregation, resource costing, FX provenance, time-phased distribution, and S-curve generation decoupled from CPM internals.
- **Scope:** Activity control budgets vs resource `unit_cost * quantity` composition without double counting, planned/actual/remaining costs, explicit currency & offline FX provenance, daily/weekly (`ISO_MONDAY`)/monthly working-time cash-flow distributions, cumulative S-curves across `PlannedEarly`/`PlannedLate`/`Actual`/`RemainingForecast`/`ActualPlusRemaining` scenarios, explicit unknown-cost vs zero-cost semantics, exact residual conservation (`sum == total`), and stale-CPM provenance rejection.
- **Dependencies:** `M7.1`, `M7.2`.
- **Deliverables:** `fx`, `resource_cost`, `budget_engine`, `cost_aggregation`, `cash_flow`, and `cost_analysis` modules in `crates/cemp-schedule` (`FxConverter`, `CostEngine`, `CostCalculationOutput`, `CostAggregationReport`, `CashFlowResult`).
- **Tests:** Offline decimal/rounding, resource costing, double-counting prevention, FX provenance, daily/weekly/monthly cash flow, multi-calendar & milestone scenarios, S-curve conservation, WBS rollups, stale CPM rejection, canonical SHA-256 invariance, and 100/1,000/10,000 scalability suites (`cost_and_fx_tests`, `cash_flow_and_scurve_tests`, `cost_performance_tests`).
- **Security Boundaries:** Zero floating-point monetary arithmetic, fail closed on ambiguous FX or stale CPM/revision, never silently coerce unknown costs to zero or alter `ScheduleAuthorityStatus`.
- **Acceptance Criteria:** Met — see [M7.3 Acceptance Record](budget-cashflow-acceptance-m7.3.md).
- **Out of Scope:** Earned Value Management (EVM) forecasting indices, resource leveling, historical rate tables, PDF extraction (`M7.4`), XER/PMXML (`M7.5`–`M7.6`), MCP tools (`M7.7`).

### M7.4 — PDF-to-Schedule Extraction Contract, Provenance & Human Review (**COMPLETED**)
- **Objective:** Define the structured extraction contract, cryptographic source provenance (`document_sha256`, 1-based `pdf_page`, `table_id`, 1-based `row_index`), uncertainty reporting, controlled canonical draft materialization, and mandatory Human Review Gate.
- **Scope:** Typed M7.4 IDs, `SourceDocumentDescriptor` & byte SHA-256 verification, `ExtractedField<T>` across all 8 `ExtractionStatus` variants, `ExtractionBatch` (`cemp.schedule.extraction_batch.v1`), `validate_extraction_batch`, non-destructive `apply_human_review_to_batch` (`HumanReviewRecord`), deterministic `materialize_extraction_draft`, M7.3 `Kilograms <-> Tonnes` validation compatibility repair, and `check_schedule_export_eligibility`.
- **Dependencies:** `M7.1`, `M7.2`, `M7.3`.
- **Deliverables:** `extraction_provenance`, `extraction`, `extraction_validation`, `human_review`, and `import_draft` modules in `crates/cemp-schedule`.
- **Tests:** Offline suites covering document hashing, path/depth/bounds rejection, 1-based provenance indices, uncertainty & missing currency blocking, forged self-approval rejection, non-destructive review preservation, staleness detection on model edits, all 6 export gate states, and `kg <-> tonnes` end-to-end validation + costing (`extraction_provenance_tests`, `human_review_and_gate_tests`).
- **Security Boundaries:** Strict `#[serde(deny_unknown_fields)]` with no approval fields on extraction payloads; bounded JSON depth and collection sizes; no PDF OCR engine or LLM client inside `cemp-schedule`; export blocked on missing, rejected, or stale review signatures.
- **Acceptance Criteria:** Met — see [M7.4 Acceptance Record](extraction-review-acceptance-m7.4.md).
- **Out of Scope:** Built-in PDF OCR or vision parsing inside Rust core, Primavera XER/PMXML export (`M7.5`–`M7.6`), MCP tool wiring (`M7.7`).

### M7.5 — Primavera XER Read Adapter & Schedule Audit (**COMPLETED**)
- **Objective:** Parse Primavera P6 `.xer` files into the Canonical Schedule Model and perform deterministic schedule audits in a dedicated adapter crate (`crates/cemp-primavera`).
- **Scope:** Strict/diagnostic state-machine XER parser (`ERMHDR`, `%T`, `%F`, `%R`, `%E`), non-lossy encoding checks (`Auto`, `Utf8`, `Utf8BomRequired`, `Windows1252`), security bounds, calendar S-expression parser (`DaysOfWeek` & `Exceptions` without guessed `8h/day` fallbacks), column-order-independent header mapping (`PROJECT`, `PROJWBS`, `TASK`, `TASKPRED`, `CALENDAR`, `RSRC`, `TASKRSRC`, `CURRTYPE`, `UMEASURE`, `RSRCRATE`), multi-project selection & cross-project detection, relational & cycle audit (`XerScheduleAuditReport`), and `XerImportProvenance`.
- **Dependencies:** `M7.1`, `M7.2`, `M7.3`, `M7.4`.
- **Deliverables:** `crates/cemp-primavera` crate (`encoding`, `xer_model`, `xer_parser`, `xer_calendar`, `xer_audit`, `xer_provenance`, `xer_mapping`) + offline test suites.
- **Tests:** Valid XER, malformed XER (`Strict` vs `Diagnostic`), missing required tables, missing primary keys, dangling foreign keys, cycle detection, encoding edge cases, column reordering, multi-project isolation, and 100/1,000/5,000 scale benchmarks (`xer_parser_and_encoding_tests`, `xer_mapping_and_audit_tests`, `xer_scale_performance_tests`).
- **Security Boundaries:** Bounded file/line/table/row/field size limits, non-lossy transcoding, read-only non-destructive parsing, P6 CPM floats/dates kept out of `ScheduleModel::calculation_results`.
- **Acceptance Criteria:** Met (offline synthetic verification) — see [M7.5 Acceptance Record](xer-read-adapter-acceptance-m7.5.md).
- **Out of Scope:** XER/PMXML writing (`M7.6`), MCP tools (`M7.7`), live P6 database access (`M7.8`).

### M7.6 — Primavera PMXML / XER Export Adapter (**COMPLETED — Offline Synthetic Verification**)
- **Objective:** Implement non-destructive `XER` and `PMXML` export adapters with structural, reference, schema/profile, M7.4 authorization, and SHA-256 integrity checks.
- **Scope:** Canonical export IR & deterministic P6 ID registry (`export_canonical.rs`), version-aware compatibility/certification profile (`export_profile.rs`), template SHA-256/version verification & project isolation (`xer_template.rs`), XER exporter + M7.5 round-trip self-validator (`xer_export.rs`), native Oracle `<APIBusinessObjects>` PMXML exporter + `quick-xml` streaming self-validator (`pmxml_export.rs`), and non-destructive atomic file writer (`export_fs.rs`).
- **Dependencies:** `M7.4`, `M7.5`.
- **Deliverables:** Export modules in `crates/cemp-primavera` (`export_profile`, `export_canonical`, `xer_template`, `xer_export`, `pmxml_export`, `export_fs`) + architecture & mapping specs + offline test suites.
- **Tests:** Template integrity/version mismatch/project isolation, P6 ID preservation & collision reallocation, M7.4 human review & revision hash enforcement, control-char/unsupported-feature/non-terminating-decimal blocking, `Unknown` vs `0` preservation, native PMXML namespaces/date-only rejection, cross-format consistency & atomic write, and 100/1,000/5,000 scale benchmarks (`xer_export_tests`, `pmxml_export_and_cross_format_tests`, `export_scale_performance_tests`).
- **Security Boundaries:** Never overwrite original user/template files; require explicit human approval for PDF-origin models; never claim `ImportReady` without verified P6 checksums / Oracle XSDs (`StructurallyVerifiedSyntheticOnly` offline).
- **Acceptance Criteria:** Met (offline synthetic structural & round-trip verification; live P6 & Oracle XSD deferred to M7.8) — see [M7.6 Acceptance Record](primavera-export-acceptance-m7.6.md).
- **Out of Scope:** MCP tools (`M7.7`), live P6 GUI/COM/API automation or Oracle XSD checks (`M7.8`).

### M7.7 — MCP Tool Integration & Security (**COMPLETED**)
- **Objective:** Expose the six unified scheduling MCP tools in `apps/cemp-mcp` with full validation, what-if dry-run, schedule comparison, and path/approval security.
- **Scope:** Thin MCP handlers in `apps/cemp-mcp/src/workflows/scheduling/` (`build_and_calculate_schedule`, `validate_schedule_model`, `export_primavera_file`, `read_and_audit_schedule`, `simulate_what_if_scenario`, and `compare_schedules`) plus hardened stdio JSON-RPC line-byte and nesting-depth bounds (`apps/cemp-mcp/src/stdio_transport.rs`).
- **Dependencies:** `M7.4`, `M7.5`, `M7.6`.
- **Deliverables:** MCP tool registrations on `CempServer`, JSON schemas, workflow handlers, integration/security test suite (`apps/cemp-mcp/tests/scheduling_mcp_tests.rs`), and [MCP Scheduling Tools](../architecture/cemp-mcp-scheduling-tools.md) / [MCP Scheduling Security](../architecture/cemp-mcp-scheduling-security.md) specs.
- **Tests:** End-to-end `rmcp` protocol discovery/invocation, schema rejection, stdio line/depth limits, CPM/cost/cash-flow execution with `Unknown` vs `0` semantics, M7.4 approval/stale gate enforcement, synthetic vs genuine Primavera separation, multi-project XER isolation, baseline immutability under what-if & comparison, path traversal / Windows drive / UNC / ADS / junction containment, protected source overwrite prevention, and bounded file/request/output/entity limits.
- **Security Boundaries:** Workspace-contained relative paths only, explicit `overwrite_authorized` + protected-source refusal, default `RequireHumanReview` gate for Primavera export, offline exports capped below `ImportReady`, `engineering_checked: false` on all scheduling outputs, and original model immutable during `simulate_what_if_scenario`.
- **Acceptance Criteria:** Met — see [M7.7 Acceptance Record](mcp-integration-acceptance-m7.7.md).
- **Out of Scope:** Live Primavera P6 GUI/COM/REST execution (`M7.8`) or M8 Python worker execution.

### M7.8 — Live P6 Interoperability, Round-Trip Tests & Final Acceptance (**PARTIAL — Software, Genuine `.xer` Readback, `25.12` Round-Trip & MCP E2E Passed; Live P6 DB Import & Oracle XSD Unverified**)
- **Objective:** Verify exported XER and PMXML artifacts against real Primavera P6 (when available), run export -> P6 import -> P6 re-export -> CEMP readback comparison, harden real P6 `.xer` interoperability, and produce the M7 Final Acceptance Record.
- **Scope:** Primavera `25.12` support, genuine 9-token `ERMHDR` + EPS project-root WBS + sibling `wbs_short_name` disambiguation + `RSRC.curr_id`/`CURRTYPE.base_exch_rate` FX synthesis, read-only smoke verification on six genuine P6 `.xer` files (`15.2`, `23.12`, `25.12`), synthetic `25.12` cross-format & CPM round-trip tests, spawned `cemp-mcp` stdio JSON-RPC E2E suite, full Rust workspace quality gates, and final acceptance documentation.
- **Dependencies:** `M7.7`.
- **Deliverables:** `crates/cemp-primavera/tests/interoperability_and_reproducibility_tests.rs`, `apps/cemp-mcp/tests/primavera_mcp_e2e_stdio_test.rs`, and [M7.8 Final Acceptance Record](primavera-p6-interoperability-final-acceptance-m7.8.md).
- **Tests:** Genuine local P6 `.xer` read/audit/CPM smoke verification (read-only), synthetic `23.12`/`25.12` P6 convention round-trip, `25.12` XER vs PMXML consistency & determinism tests, and spawned `cemp-mcp` stdio JSON-RPC E2E test (`425` debug / `427` release workspace tests passing).
- **Security Boundaries:** Explicit distinction between offline/readback verification and live P6 GUI/database import (`ImportReady` blocked offline); private local `.xer` exports read-only and never committed.
- **Acceptance Criteria:** `Partial` accepted — all local/CI offline quality gates and genuine `.xer` readback pass; live P6 GUI/database import/re-export and official Oracle PMXML `.xsd` validation remain truthfully documented as unverified.
- **Out of Scope:** Direct P6 database writes or M8 Python worker runtime features.

---

## 2. M7 Test & Acceptance Strategy Summary

- **CPM:** Single activity, FS chain, SS/FF/SF, positive/negative lag, multi-predecessor/successor, cycles, disconnected activities, multiple critical paths, negative float, mixed-calendar activities.
- **Calendar:** 5/6/7-day calendars, holidays, special workdays, activity-specific calendars, weekend start/finish boundaries.
- **Budget:** Fixed activity budget, unit price × quantity, multi-resource, multi-currency, daily/weekly/monthly distribution, cumulative S-curve, missing budget handling.
- **File Adapter:** Valid/corrupt XER, missing tables/keys, dangling foreign keys, valid/corrupt PMXML, schema mismatch, export-readback round-trip.
- **MCP:** Schema validation, error handling, determinism, path traversal protection, workspace boundaries, large/malformed inputs, source immutability.
- **Truthfulness Rule:** Real Primavera P6 sample files and live import tests must be used where available; if live P6 testing is not executed, the acceptance record must explicitly state that live P6 import is **NOT VERIFIED** and must never present synthetic test passes as live P6 acceptance.
