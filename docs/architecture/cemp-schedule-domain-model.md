# Canonical Schedule Domain Model (`crates/cemp-schedule`)

**Milestone:** M7.1 — Canonical Schedule Domain Model (extended by M7.2 Calendar/CPM Engine and M7.3 Budget/Cash Flow Engine)
**Status:** Implemented (`M7.1`–`M7.3` accepted; `M7.4`–`M7.8` planned)
**Related ADR:** [ADR-006: Primavera P6 Integration & Canonical Schedule Domain Strategy](../adr/ADR-006-primavera-p6-and-schedule-domain-strategy.md)
**Architecture Context:** [Primavera P6 Integration Architecture](primavera-p6-integration.md), [Calendar Engine & Deterministic CPM Core](cemp-schedule-cpm-and-calendar-engine.md), [Budget, Resource Cost & Cash Flow Engine](cemp-schedule-cost-and-cashflow-engine.md)
**Milestone Plan:** [M7 Primavera P6 Milestone Plan](../milestones/M7-primavera-p6-milestone-plan.md)

---

## 1. Purpose & Architectural Boundaries

`crates/cemp-schedule` (`cemp-schedule`) defines CEMP's vendor-neutral Rust domain foundation for construction project scheduling. It provides deterministic, strongly typed representations for projects, Work Breakdown Structures (WBS), activities, logical dependencies, working calendars, resources, resource assignments, exact monetary costs, schedule constraints, CPM result structures, schema versioning, and structural validation.

### 1.1 Why the Model is Vendor-Neutral
- Core entities (`Project`, `WbsElement`, `Activity`, `Dependency`, `Calendar`, `Resource`, `ResourceAssignment`, `CostAccount`, `ExchangeRateRecord`, `ScheduleConstraint`, `ScheduleCalculationResult`) contain **zero** Primavera P6 (`XER`/`PMXML`), Microsoft Project, or CSI/Dlubal types.
- Software-specific metadata is isolated in deterministic `ExtensionMap` (`BTreeMap<String, BTreeMap<String, serde_json::Value>>`) bags keyed by adapter namespace.
- Future adapters (Primavera P6 in M7.5–M7.6, Microsoft Project later) map cleanly into and out of `ScheduleModel` without altering core domain semantics.

### 1.2 Why `cemp-schedule` Has Zero M8 Dependency
- All domain validation, integer-tick time representation, exact decimal cost representation, calendar definitions, and canonical serialization execute in pure, offline-testable Rust.
- `cemp-schedule` has zero dependency on Python, M8 (Python Engineering Worker Runtime), external processes, or installed scheduling software.

### 1.3 Why `cemp-schedule` Is Decoupled from Structural Analysis
- `cemp-schedule` does **not** depend on `cemp-structural` or `cemp-dask`, and does **not** depend on RFEM, AutoCAD, SAP2000, or ETABS adapters.
- Structural verification (`VerificationLevel::EngineeringChecked` in `cemp-adapter-api`/`cemp-structural`) and schedule validation (`ScheduleAuthorityStatus::ModelSchemaValidated` in `cemp-schedule`) remain strictly separated. Validating a schedule schema/model never grants or simulates `EngineeringChecked`.

---

## 2. Crate Structure

```
crates/cemp-schedule/
├── Cargo.toml
├── src/
│   ├── lib.rs          # Public crate exports and boundary docs
│   ├── ids.rs          # Distinct strongly typed entity IDs
│   ├── time.rs         # Integer-second durations, instants, TimeOfDay, explicit date/time types
│   ├── cost.rs         # ExactDecimal, CurrencyCode, Money, CostAmount, CostAccount, ExchangeRateRecord
│   ├── calendar.rs     # Vendor-neutral Calendar, WorkingWeek, WorkingInterval, holidays, exceptions
│   ├── project.rs      # Project and ScheduleMode
│   ├── wbs.rs          # Hierarchical WbsElement
│   ├── activity.rs     # Activity, ActivityType, ActivityStatus, PercentComplete
│   ├── dependency.rs   # Dependency, RelationshipType (FS/SS/FF/SF), LagCalendarBasis
│   ├── resource.rs     # Resource, ResourceType, ResourceUnit, ResourceAssignment
│   ├── constraints.rs  # ScheduleConstraint, ConstraintType, ConstraintStrength, ConstraintScope
│   ├── result.rs       # Future CPM result data structures (ScheduleCalculationResult, CpmActivityResult)
│   ├── schema.rs       # ScheduleModel aggregate, schema version constants, canonical JSON/SHA-256, CempRevisionBinding
│   └── validation.rs   # Structured ValidationReport, ValidationIssue, and graph cycle validation
└── tests/
    ├── domain_entities_tests.rs
    └── schedule_model_validation_tests.rs
```

---

## 3. Core Design Decisions

### 3.1 Strongly Typed Identifiers (`src/ids.rs`)
Ten distinct newtype identifiers (`ProjectId`, `WbsId`, `ActivityId`, `DependencyId`, `CalendarId`, `ResourceId`, `ResourceAssignmentId`, `CostAccountId`, `ConstraintId`, `CriticalPathId`) enforce compile-time type safety so IDs of different entity kinds cannot be swapped. All IDs implement `Eq`, `Ord`, `Hash`, `Serialize`, `Deserialize`, and `JsonSchema`, validate non-empty trimmed syntax (`MAX_SCHEDULE_ID_LENGTH = 128`), and support explicit construction (`new`), deterministic UUID wrapping (`from_uuid`), and UUID v4 generation (`generate`).

### 3.2 Integer-Tick Time & Explicit Date/Time Separation (`src/time.rs`)
- **Canonical Resolution:** `CANONICAL_TICK_SECONDS = 1` (`1 tick = 1 second` stored in `i64`).
  - Eliminates IEEE-754 floating-point drift across sub-day durations and calendar intervals.
  - Represents `HH:MM` and `HH:MM:SS` working intervals losslessly.
  - `ScheduleDuration` enforces non-negativity (`ticks >= 0`); `SignedDuration` represents signed lags/leads and floats; `ScheduleTickInstant` represents canonical integer offsets in CPM results.
- **No Silent Workday Assumptions:** Calendar days (`86,400` s) are never silently converted to working days, and `1 workday = 8 hours` is never assumed. Converting workdays requires an explicit `DurationUnit::ExplicitWorkdays { minutes_per_workday }`.
- **Explicit Date/Time Variants:** `ScheduleDateTime` distinguishes `DateOnly(CalendarDate)`, `LocalDateTime { date_time, time_zone }`, and `Utc(TimestampUtc)` so missing times-of-day or time zones are never fabricated, and incompatible variants fail comparison explicitly.

### 3.3 Exact Money & Unknown-Cost vs Zero-Cost Semantics (`src/cost.rs`)
- **Zero Binary Floating-Point Money:** `ExactDecimal` stores `(mantissa: i128, scale: u8)` (`scale <= 12`) with checked arithmetic (`checked_add`, `checked_sub`, `checked_mul`), trailing-zero normalization, and canonical string JSON serialization (e.g., `"125000.5"`), avoiding IEEE-754 precision loss.
- **Currency & FX Provenance:** `CurrencyCode` validates 3-letter uppercase ISO-4217 codes. `ExchangeRateRecord` captures `source_currency`, `target_currency`, strictly positive `rate`, `effective_date`, `rate_source`, optional `reference_id`, and `recorded_at`.
- **Unknown vs Known Zero Cost:** `CostAmount` is an explicit enum:
  - `CostAmount::Known(Money)` — an explicitly known amount, including `Money::zero(currency)`.
  - `CostAmount::Unknown { reason }` — missing or unverified cost. Unknown costs are **never** silently coerced to zero and produce explicit `UNKNOWN_COST_FLAGGED` warnings during validation.

### 3.4 Vendor-Neutral Calendar Model (`src/calendar.rs`)
- `Calendar` includes `calendar_id`, `project_id`, `name`, `calendar_type` (`Global`, `Project`, `Resource`, `ActivitySpecific`), `time_zone`, `default_working_week`, `holidays`, and `exceptions`.
- `WorkingWeek` maps all 7 `Weekday` values in deterministic `BTreeMap` order and provides constructors for 5-day (`five_day_mon_fri`), 6-day (`six_day_mon_sat`), 7-day (`seven_day`), and custom per-weekday shift patterns (`from_working_days`, `from_days`), including multiple `WorkingInterval` spans per day (`start < end <= 24:00:00`).
- `HolidayDefinition` and `CalendarException` (`Working` vs `NonWorking` date ranges) capture public holidays, site shutdowns, and makeup working days without P6-specific table encoding.

### 3.5 Revision & Provenance Integration Boundary (`src/schema.rs`)
- `cemp-schedule` does not depend directly on `cemp-project` (keeping the domain crate free of filesystem I/O and structural unit presets).
- `CempRevisionBinding` exposes an explicit binding contract (`cemp_project_id`, `cemp_project_revision`, `schedule_revision`, `model_sha256`, `source_artifacts`, `export_artifacts`) for higher-level orchestrators (`apps/cemp-mcp` / manifest integration) to register schedule artifacts under `cemp-project::ArtifactManifest`.
- `SourceProvenance` reserves structured provenance fields (`source_document`, `pdf_page`, `table_id`, `row_index`, `uncertainty_flags`, `confidence_note`) on `Activity` so M7.4 PDF extraction and human review can attach provenance without breaking the M7.1 canonical schema.

---

## 4. Public Entity & Type Reference

| Module | Key Public Types |
|---|---|
| `ids` | `ProjectId`, `WbsId`, `ActivityId`, `DependencyId`, `CalendarId`, `ResourceId`, `ResourceAssignmentId`, `CostAccountId`, `ConstraintId`, `CriticalPathId`, `ScheduleIdError` |
| `time` | `ScheduleDuration`, `SignedDuration`, `ScheduleTickInstant`, `DurationUnit`, `TimeOfDay`, `TimeZoneId`, `CalendarDate`, `LocalCalendarDateTime`, `TimestampUtc`, `ScheduleDateTime`, `ScheduleTimeError` |
| `cost` | `ExactDecimal`, `CurrencyCode`, `Money`, `CostAmount`, `CostAccount`, `ExchangeRateRecord`, `CostError` |
| `calendar` | `Calendar`, `CalendarType`, `Weekday`, `WorkingInterval`, `DaySchedule`, `WorkingWeek`, `HolidayDefinition`, `CalendarException`, `CalendarExceptionKind` |
| `project` | `Project`, `ScheduleMode` |
| `wbs` | `WbsElement` |
| `activity` | `Activity`, `ActivityType`, `PercentComplete`, `PercentCompleteType`, `ActivityStatus` |
| `dependency` | `Dependency`, `RelationshipType` (`Fs`/`Ss`/`Ff`/`Sf`), `LagCalendarBasis` |
| `resource` | `Resource`, `ResourceType`, `ResourceUnit`, `ResourceAssignment` |
| `constraints` | `ScheduleConstraint`, `ConstraintType`, `ConstraintStrength` (`Hard`/`PreferredTarget`), `ConstraintScope` |
| `result` | `ScheduleCalculationResult`, `CpmActivityResult`, `CriticalPathSummary`, `CpmCalculationMetadata` |
| `schema` | `ScheduleModel`, `SCHEDULE_MODEL_SCHEMA_VERSION`, `SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION`, `CempRevisionBinding`, `ArtifactProvenanceRef`, `ScheduleAuthorityStatus`, `SourceProvenance`, `ExtensionMap`, `ScheduleSchemaError` |
| `validation` | `ValidationReport`, `ValidationIssue`, `ValidationSeverity`, `ScheduleEntityKind`, `ScheduleValidationError` |

---

## 5. Validation & Schema Versioning

- **Schema Version Constants:**
  - `SCHEDULE_MODEL_SCHEMA_VERSION = "cemp.schedule.model.v1"`
  - `SCHEDULE_CALCULATION_RESULT_SCHEMA_VERSION = "cemp.schedule.cpm_result.v1"`
- **Strict Deserialization:** All core structs enforce `#[serde(deny_unknown_fields)]`, and `ScheduleModel::from_json_str` checks `schema_version` explicitly before deserialization, returning `ScheduleSchemaError::UnsupportedSchemaVersion` or `MissingSchemaVersion` on mismatch.
- **Deterministic Serialization & Hashing:** `ScheduleModel::canonicalized()`, `to_canonical_json()`, and `canonical_sha256()` deterministically sort all entity collections and `BTreeMap` maps, making canonical hashes invariant to input collection order.
- **Structured Validation (`ScheduleModel::validate`):** Never panics on invalid inputs; returns deterministically sorted `ValidationIssue` entries (`severity`, `entity_type`, `entity_id`, `field`, `code`, `message`) covering:
  - Schema version, positive `schedule_revision`, and SHA-256 hex format.
  - Project required text fields, currency, timezone, default calendar resolution, and start/finish ordering.
  - WBS uniqueness (IDs and project-level codes), parent resolution, project ownership, and multi-node cycle detection (`CIRCULAR_WBS_HIERARCHY`).
  - Activity uniqueness, WBS/calendar/cost-account references, non-negative durations, zero-duration milestones (`NON_ZERO_MILESTONE_DURATION`), `[0, 100]` completion percentage bounds, planned/actual date ranges, non-negative known costs, FX rate requirement for foreign currencies (`MISSING_FX_RATE`), and unknown-cost flagging (`UNKNOWN_COST_FLAGGED`).
  - Dependency uniqueness, predecessor/successor existence, self-dependency rejection (`SELF_DEPENDENCY`), duplicate `(predecessor, successor, relationship_type)` rejection (`DUPLICATE_DEPENDENCY`), explicit lag calendar validation, negative lag warning (`NEGATIVE_LAG_LEAD`), and deterministic DFS cycle detection (`CIRCULAR_DEPENDENCY`).
  - Calendar 7-day completeness, working/non-working interval consistency, non-overlapping `start < end <= 24:00:00` spans, holiday/exception validation.
  - Resource and assignment unit consistency (`RESOURCE_UNIT_MISMATCH`), non-negative quantities, cost account hierarchy cycles, FX rate positivity (`> 0`), and constraint date/strength rules.
  - Calculation result revision match (`STALE_CALCULATION_REVISION`), activity/critical-path reference integrity, and `ES <= EF` / `LS <= LF` ordering.

---

## 6. Operational Modules & Deferred Scope (`M7.4`–`M7.8`)

- **Implemented in M7.2:** Deterministic calendar working-time engine (`calendar_engine`), DAG topological validation (`graph`), constraint solver (`constraints_engine`), Forward/Backward/ALAP CPM solver (`cpm`), and orchestration/provenance API (`analysis`) — see [Calendar Engine & Deterministic CPM Core](cemp-schedule-cpm-and-calendar-engine.md).
- **Implemented in M7.3:** Exact FX conversion (`fx`), resource assignment costing (`resource_cost`), non-double-counted activity composition (`budget_engine`), multi-level project/WBS/account/resource/currency rollups (`cost_aggregation`), time-phased Daily/Weekly/Monthly cash flows & cumulative S-curves (`cash_flow`), and provenance-checked orchestration (`cost_analysis`) — see [Budget, Resource Cost & Cash Flow Engine](cemp-schedule-cost-and-cashflow-engine.md).

The following capabilities remain **intentionally excluded** and deferred to subsequent milestones:
- **M7.4:** PDF extraction ingestion contract, ambiguity workflow, and mandatory human approval gate.
- **M7.5–M7.6:** Primavera P6 `.xer` and `.pmxml` read/write adapters and XSD/foreign-key export pipelines.
- **M7.7–M7.8:** Scheduling MCP tool wiring in `apps/cemp-mcp` and live Primavera P6 round-trip acceptance.
