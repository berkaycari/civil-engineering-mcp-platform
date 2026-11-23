# M7.1 Acceptance Record — Canonical Schedule Domain Model

**Date:** 2026-11-14
**Milestone:** M7.1 — Canonical Schedule Domain Model (`crates/cemp-schedule`)
**Status:** **ACCEPTED**
**Branch:** `main`
**Previous Accepted Commit:** `2ba3739` (M7–M12 Roadmap & ADR-006 baseline, following M6.8.7 `31b713c`)

---

## 1. Scope & Architectural Contract

M7.1 establishes the vendor-neutral Rust scheduling domain foundation in `crates/cemp-schedule`, completely decoupled from `cemp-structural`, `cemp-dask`, and M8 (Python Engineering Worker Runtime), and without premature Primavera P6 (`XER`/`PMXML`), CPM solver, cash-flow, or PDF OCR implementations.

### Implemented Components

1. **Strongly Typed Identifiers (`src/ids.rs`):**
   - `ProjectId`, `WbsId`, `ActivityId`, `DependencyId`, `CalendarId`, `ResourceId`, `ResourceAssignmentId`, `CostAccountId`, `ConstraintId`, and `CriticalPathId`.
   - Compile-time separation verified by a `compile_fail` doctest, transparent string serialization, `Eq`/`Ord`/`Hash`, UUID generation, and format validation.
2. **Integer-Tick Time & Explicit Date/Time Types (`src/time.rs`):**
   - Canonical tick resolution of `1 tick = 1 second` (`i64`) via `ScheduleDuration`, `SignedDuration`, and `ScheduleTickInstant` with checked arithmetic and explicit `DurationUnit`.
   - Zero implicit `calendar day == working day` or `1 workday == 8 hours` assumptions.
   - Explicit separation of `CalendarDate` (date-only), `LocalCalendarDateTime` (local time + optional `TimeZoneId`), and `TimestampUtc` (absolute UTC instant) behind `ScheduleDateTime`.
3. **Exact Decimal Money & Cost Semantics (`src/cost.rs`):**
   - `ExactDecimal` (`i128` mantissa + `u8` scale up to 12) with canonical string serialization and checked arithmetic (zero binary floats).
   - `CurrencyCode` (3-letter uppercase ISO-4217), `Money`, `CostAccount`, and `ExchangeRateRecord` with rate provenance.
   - Explicit `CostAmount::{Known, Unknown}` semantics preventing silent coercion of missing budgets to zero.
4. **Vendor-Neutral Domain Entities (`src/project.rs`, `wbs.rs`, `activity.rs`, `dependency.rs`, `calendar.rs`, `resource.rs`, `constraints.rs`, `result.rs`):**
   - `Project` (`ScheduleMode`), `WbsElement`, `Activity` (`ActivityType`, `PercentComplete`, `PercentCompleteType`, `ActivityStatus`), `Dependency` (`RelationshipType::{Fs, Ss, Ff, Sf}`, `LagCalendarBasis`), `Calendar` (5/6/7-day and custom weekday presets, multi-interval shifts, `HolidayDefinition`, `CalendarException`), `Resource` / `ResourceAssignment` (`ResourceUnit`), `ScheduleConstraint` (`ConstraintType`, `ConstraintStrength::{Hard, PreferredTarget}`, `ConstraintScope`), and `ScheduleCalculationResult` / `CpmActivityResult` placeholders for M7.2.
5. **Schema Versioning, Revision Binding & Validation (`src/schema.rs`, `validation.rs`):**
   - `ScheduleModel` (`cemp.schedule.model.v1`), `CempRevisionBinding`, `ScheduleAuthorityStatus` (strictly distinct from structural `EngineeringChecked`), `SourceProvenance` placeholder for M7.4, deterministic `canonicalized()` / `to_canonical_json()` / `canonical_sha256()`, and `#[serde(deny_unknown_fields)]`.
   - `ScheduleModel::validate()` returning structured `ValidationReport` / `ValidationIssue` records covering schema, project, WBS cycles/uniqueness, activity bounds/references, dependency cycles/self/duplicate/lag checks, calendar intervals/exceptions, resource/assignment units, FX requirements, constraints, and calculation result consistency.

---

## 2. Modified & Created Files

- `Cargo.toml` (added `"crates/cemp-schedule"` workspace member)
- `crates/cemp-schedule/Cargo.toml` *(new)*
- `crates/cemp-schedule/src/lib.rs` *(new)*
- `crates/cemp-schedule/src/ids.rs` *(new)*
- `crates/cemp-schedule/src/time.rs` *(new)*
- `crates/cemp-schedule/src/cost.rs` *(new)*
- `crates/cemp-schedule/src/calendar.rs` *(new)*
- `crates/cemp-schedule/src/project.rs` *(new)*
- `crates/cemp-schedule/src/wbs.rs` *(new)*
- `crates/cemp-schedule/src/activity.rs` *(new)*
- `crates/cemp-schedule/src/dependency.rs` *(new)*
- `crates/cemp-schedule/src/resource.rs` *(new)*
- `crates/cemp-schedule/src/constraints.rs` *(new)*
- `crates/cemp-schedule/src/result.rs` *(new)*
- `crates/cemp-schedule/src/schema.rs` *(new)*
- `crates/cemp-schedule/src/validation.rs` *(new)*
- `crates/cemp-schedule/tests/domain_entities_tests.rs` *(new)*
- `crates/cemp-schedule/tests/schedule_model_validation_tests.rs` *(new)*
- `docs/architecture/cemp-schedule-domain-model.md` *(new)*
- `docs/milestones/canonical-schedule-domain-acceptance-m7.1.md` *(this record)*
- `docs/milestones/primavera-p6-milestone-plan-m7.md`
- `ROADMAP.md`

---

## 3. Verification Evidence

All checks were executed offline on Windows (`main`) after the final implementation edits:

1. `cargo fmt --all -- --check` — **PASSED**
2. `cargo check --workspace --all-targets` — **PASSED**
3. `cargo clippy --workspace --all-targets -- -D warnings` — **PASSED** (`0` warnings)
4. `cargo test -p cemp-schedule` — **PASSED** (`7` entity tests + `10` model/validation tests + `1` `compile_fail` ID doctest = `18` passed, `0` failed)
5. `cargo test --workspace --all-targets` — **PASSED** (all workspace debug tests green, including existing M6.8 tests)
6. `cargo test --workspace --release` — **PASSED** (all workspace release tests green)
7. `cargo tree -p cemp-schedule` — **VERIFIED** (zero dependency on `cemp-structural`, `cemp-dask`, `cemp-project`, Python/M8, RFEM, AutoCAD, SAP2000, ETABS, or Primavera-specific crates)
8. `git diff --check` — **PASSED**

---

## 4. Known Boundaries & Deferred Work

- **M7.2 (Not Implemented):** CPM Forward Pass, Backward Pass, Total/Free float, critical path calculation, and working-time calendar date stepping.
- **M7.3 (Not Implemented):** Budget aggregation, periodic cost distribution, and S-curve cash-flow computation.
- **M7.4 (Not Implemented):** PDF extraction ingestion contract, ambiguity workflow, and mandatory human approval gate (`SourceProvenance` fields are provided as non-breaking placeholders).
- **M7.5–M7.8 (Not Implemented):** Primavera P6 `XER`/`PMXML` adapters, scheduling MCP tools in `apps/cemp-mcp`, and live P6 interoperability testing.
