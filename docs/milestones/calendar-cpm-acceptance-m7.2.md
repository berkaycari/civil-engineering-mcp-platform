# M7.2 Acceptance Record — Calendar Engine & Deterministic CPM Core

**Date:** 2026-11-14
**Milestone:** M7.2 — Calendar Engine & Deterministic CPM Core (`crates/cemp-schedule`)
**Status:** **ACCEPTED**
**Branch:** `main`
**Previous Accepted Commit:** `45cecacf93c0f3ae2cadfdac0715fdab83500d50` (M7.1 — Canonical Schedule Domain Model)

---

## 1. Scope & Architectural Contract

M7.2 turns the vendor-neutral `ScheduleModel` from M7.1 into a deterministic scheduling engine inside `crates/cemp-schedule`, completely offline-testable and independent of Primavera P6 (`XER`/`PMXML`), M8 Python Engineering Worker Runtime, structural crates (`cemp-structural`, `cemp-dask`), RFEM, AutoCAD, SAP2000, ETABS, and MCP tools.

### Implemented Components

1. **Timezone-Aware Calendar Engine (`src/calendar_engine.rs`):**
   - `CompiledTimeZone`: offline IANA database (`chrono-tz`) with full DST rules + explicit fixed UTC offsets (`+HH:MM`, `-HH:MM`, `UTC+HH:MM`, `Z`), failing closed on unknown timezones, DST gaps (`NonexistentLocalTime`), and DST fallback ambiguity (`AmbiguousLocalTime`).
   - `CompiledCalendar` & `CalendarRegistry`: explicit resolution precedence (`activity.calendar_id` -> `project.default_calendar_id` -> `MissingActivityCalendar`), exception precedence (`CalendarException` > `HolidayDefinition` > `default_working_week`), overlapping exception conflict rejection (`ConflictingCalendarExceptions`), half-open `[start, end)` interval semantics, interval-by-interval forward/backward stepping (`add_working_duration`, `subtract_working_duration`), signed `working_duration_between`, explicit `DateOnly` role resolution (`DateResolutionRole`), and `ResolvedLagCalendar` across all 5 `LagCalendarBasis` modes.
2. **Deterministic DAG & Topological Analyzer (`src/graph.rs`):**
   - `ScheduleDag`: deterministic `BTreeMap`/`BTreeSet` adjacency and Kahn topological sorting invariant to input vector ordering, cyclic core isolation excluding non-cyclic branches (`extract_cycle_core`), self-loop rejection, roots, terminals, and disconnected component detection.
3. **Constraint Engine (`src/constraints_engine.rs`):**
   - Full support for all 10 `ConstraintType` variants (`AsSoonAsPossible`, `AsLateAsPossible`, `StartOn`, `StartOnOrAfter`, `StartOnOrBefore`, `FinishOn`, `FinishOnOrAfter`, `FinishOnOrBefore`, `MandatoryStart`, `MandatoryFinish`), `Hard` vs `PreferredTarget` strengths, `Activity` vs `Project` scopes, non-working strict pin detection, `HardConstraintConflict` errors, and structured `ConstraintDeviation` diagnostics.
4. **Deterministic CPM Solver (`src/cpm.rs`):**
   - Forward Pass (`ES`, `EF`), Backward Pass (`LS`, `LF` anchored to `planned_project_finish` / project constraints or `calculated_project_finish`), reverse-topological `AsLateAsPossible` adjustment, signed working-time `Total Float` (negative float when deadlines precede early dates), relationship-aware `Free Float` (including parallel terminal comparison against project finish anchor), driving critical edge detection, and bounded deterministic critical-path enumeration (`DEFAULT_MAX_CRITICAL_PATHS = 128`) with truncation diagnostics.
5. **Orchestration & Provenance Verification (`src/analysis.rs`):**
   - `ScheduleEngine::calculate` / `calculate_with_config`, `ScheduleCalculationOutput`, `CalculationDiagnostic`, timestamp-invariant `canonical_result_sha256`, and `ScheduleEngine::verify_provenance` failing closed on stale revisions or modified scheduling inputs.

---

## 2. Modified & Created Files

- `Cargo.toml` & `Cargo.lock` (added `chrono-tz = "0.10"`)
- `crates/cemp-schedule/Cargo.toml`
- `crates/cemp-schedule/src/lib.rs`
- `crates/cemp-schedule/src/calendar_engine.rs` *(new)*
- `crates/cemp-schedule/src/graph.rs` *(new)*
- `crates/cemp-schedule/src/constraints_engine.rs` *(new)*
- `crates/cemp-schedule/src/cpm.rs` *(new)*
- `crates/cemp-schedule/src/analysis.rs` *(new)*
- `crates/cemp-schedule/tests/calendar_engine_tests.rs` *(new)*
- `crates/cemp-schedule/tests/cpm_engine_tests.rs` *(new)*
- `crates/cemp-schedule/tests/cpm_performance_tests.rs` *(new)*
- `docs/architecture/cemp-schedule-cpm-and-calendar-engine.md` *(new)*
- `docs/architecture/cemp-schedule-domain-model.md`
- `docs/milestones/calendar-cpm-acceptance-m7.2.md` *(this record)*
- `docs/milestones/primavera-p6-milestone-plan-m7.md`
- `ROADMAP.md`

---

## 3. Verification Evidence & Performance

All checks ran offline on Windows (`main`) after final implementation edits:

- `cargo fmt --all -- --check` — **PASSED**
- `cargo check --workspace --all-targets` — **PASSED**
- `cargo clippy --workspace --all-targets -- -D warnings` — **PASSED** (`0` warnings)
- `cargo test -p cemp-schedule`:
  - `calendar_engine_tests`: `5` passed, `0` failed (5/6/7-day, variable weekday & multi-shift, leap/cross-year holidays & exceptions, IANA DST 23h/25h + gap/ambiguity rejection, calendar resolution precedence & error cases, property-style inverse/monotonicity checks)
  - `cpm_engine_tests`: `6` passed, `0` failed (single/milestone roundtrip, hand-calculated `FS`/`SS`/`FF`/`SF` with `+`/`-`/`0` lag, mixed calendars & `LagCalendarBasis`, multi-critical-path + truncation, negative float & all 10 constraints, DAG cycles + shuffling/SHA-256 invariance + provenance verification)
  - `cpm_performance_tests`: `1` passed, `0` failed
  - M7.1 regression suites (`domain_entities_tests` `7`, `schedule_model_validation_tests` `10`, doctest `1`): `18` passed, `0` failed
- `cargo test --workspace --all-targets` — **PASSED**
- `cargo test --workspace --release` — **PASSED**
- `cargo tree -p cemp-schedule` — **VERIFIED** (zero dependency on `cemp-structural`, `cemp-dask`, `cemp-project`, Python/M8, RFEM, AutoCAD, SAP2000, ETABS, or Primavera crates)
- `git diff --check` — **PASSED**

### Measured Scalability (`cpm_performance_tests`)

- **Release (`--release`):**
  - `100` activities / `180` deps: `run_cpm = 2ms`, `full_calculate = 3ms`
  - `1,000` activities / `1,890` deps: `run_cpm = 18ms`, `full_calculate = 24ms`
  - `10,000` activities / `18,990` deps: `run_cpm = 231ms`, `full_calculate = 311ms`
- **Debug (`dev` profile):**
  - `100` activities: `8ms` / `12ms`; `1,000` activities: `82ms` / `114ms`; `10,000` activities: `957ms` / `1301ms`

---

## 4. Known Boundaries & Deferred Work

- **M7.3 (Not Implemented):** Budget aggregation, FX conversion, periodic distribution, and cash-flow S-curves.
- **M7.4 (Not Implemented):** PDF extraction contract and mandatory human approval gate.
- **M7.5–M7.8 (Not Implemented):** Primavera P6 `XER`/`PMXML` read/write adapters, MCP tools in `apps/cemp-mcp`, and live P6 interoperability testing.
