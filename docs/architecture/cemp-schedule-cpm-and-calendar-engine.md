# Calendar Engine & Deterministic CPM Core (`crates/cemp-schedule`)

**Milestone:** M7.2 — Calendar Engine & Deterministic CPM Core
**Status:** Implemented
**Prerequisites:** [M7.1 Canonical Schedule Domain Model](cemp-schedule-domain-model.md)
**Related ADR:** [ADR-006: Primavera P6 Integration & Canonical Schedule Domain Strategy](../adr/ADR-006-primavera-p6-and-schedule-domain-strategy.md)

---

## 1. Architectural Overview & Module Map

The M7.2 engine operates exclusively inside `crates/cemp-schedule` on canonical `ScheduleModel` entities with zero dependency on Primavera P6 (`XER`/`PMXML`), `cemp-structural`, `cemp-dask`, `M8` Python workers, or MCP tools:

```
crates/cemp-schedule/src/
├── calendar_engine.rs     # Timezone/DST resolution, cached day intervals, working-time arithmetic, lag basis
├── graph.rs               # Deterministic Kahn topological sort (BTreeSet), cycle core extraction, components
├── constraints_engine.rs  # Resolution & feasibility of all 10 ConstraintType variants + PreferredTarget deviations
├── cpm.rs                 # Forward/Backward passes, ALAP pass, Total/Free float, driving edges, critical paths
└── analysis.rs            # Validation + CPM orchestration, diagnostics, canonical result SHA-256, provenance checks
```

---

## 2. Canonical Time, Time Zones & Half-Open Working Intervals

### 2.1 Epoch Tick Convention
- All calculated CPM dates (`early_start`, `early_finish`, `late_start`, `late_finish`, `calculated_project_start`, `calculated_project_finish`) use `ScheduleTickInstant(i64)` representing **signed integer Unix epoch seconds** (`DateTime<Utc>::timestamp()`).
- Because all instants share one physical UTC second timeline, activities belonging to calendars in different IANA time zones (e.g., `UTC`, `Europe/Istanbul`, `America/New_York`) are compared and lagged without timezone conversion ambiguity or floating-point drift.

### 2.2 Time Zone & DST Handling (`CompiledTimeZone`)
- Compiled via `chrono_tz::Tz` (offline embedded IANA TZDB) plus explicit fixed UTC offsets (`+HH:MM`, `-HH:MM`, `UTC+HH:MM`, `Z`).
- Unknown time-zone strings fail closed with `CalendarEngineError::UnsupportedTimeZone`.
- Local calendar date-time resolution checks `from_local_datetime`:
  - `LocalResult::Ambiguous` (DST fall-back repeated hour) fails closed with `CalendarEngineError::AmbiguousLocalTime`.
  - `LocalResult::None` (DST spring-forward skipped hour) fails closed with `CalendarEngineError::NonexistentLocalTime`.
  - Span intervals defined in local time across DST transitions preserve exact elapsed physical seconds (e.g., 23-hour spring-forward days and 25-hour fall-back days for `00:00..24:00` shifts).

### 2.3 Half-Open Interval Arithmetic (`[start, end)`)
- Every intra-day working span `[s, e)` has integer epoch second boundaries `s < e`.
- **Startable working instant:** `s <= t < e` (`is_working_instant`).
- **Finish boundary:** `s < t <= e` (`is_working_finish_instant`).
- `add_working_duration(start, d)`:
  - For `d == 0`: returns `start` directly so milestones do not cross non-working gaps unnecessarily.
  - For `d > 0`: aligns to `next_working_instant(start)` and steps interval-by-interval (never 1 second at a time) using checked integer math, returning a finish boundary in `(s, e]`.
- `subtract_working_duration(finish, d)`:
  - Exact inverse of `add_working_duration`, aligning to `previous_working_finish_instant(finish)` and stepping backward interval-by-interval onto `[s, e)`.
- Bounded search windows (`MAX_CALENDAR_SEARCH_DAYS = 36_600`) and fast non-working capability detection ensure zero-working-day calendars fail immediately with `NoWorkingTimeAvailable`.

### 2.4 Calendar Resolution & Date Resolution Precedence
1. Effective activity calendar: `activity.calendar_id` -> `project.default_calendar_id` -> fail closed with `MissingActivityCalendar` (never falls back to a hardcoded 5-day 8-hour week).
2. Daily interval resolution precedence on date `D`:
   - `CalendarException` covering `D` (overlapping conflicting exceptions fail closed with `ConflictingCalendarExceptions`).
   - `HolidayDefinition` (exact date or recurring annual month/day).
   - `default_working_week[weekday]`.
3. `ScheduleDateTime::DateOnly(D)` resolution uses explicit context role (`StartBoundary`, `StrictStartDate`, `StartUpperBound`, `FinishBoundary`, `StrictFinishDate`):
   - Working date `D`: first working interval start (for starts) or last working interval end (for finishes).
   - Non-working date `D`: hard strict pins (`StartOn`, `FinishOn`, `MandatoryStart`, `MandatoryFinish`) fail with `ConstraintOnNonWorkingDate`; range boundaries (`StartOnOrAfter`, `StartOnOrBefore`, `FinishOnOrAfter`, `FinishOnOrBefore`, `project_start`, `planned_project_finish`) resolve deterministically to local day start/end boundaries.

---

## 3. Dependency Graph, Lags & CPM Solver

### 3.1 Deterministic DAG (`src/graph.rs`)
- Nodes and outgoing/incoming edges are stored in `BTreeMap` / `BTreeSet`.
- Topological sorting uses Kahn's algorithm backed by a `BTreeSet` min-queue so outputs are invariant to input `Vec` ordering.
- Cyclic graphs extract only the cyclic core (`extract_cycle_core`) excluding acyclic lead-in/tail branches.

### 3.2 Relationship Types & `LagCalendarBasis`
All four precedence relationships are supported identically in Forward Pass, Backward Pass, ALAP adjustment, and Free Float calculation:
- `Fs` (`EF_pred + lag <= ES_succ`), `Ss` (`ES_pred + lag <= ES_succ`), `Ff` (`EF_pred + lag <= EF_succ`), `Sf` (`ES_pred + lag <= EF_succ`).
- `apply_lag` and its exact backward dual `unapply_lag` evaluate signed lags (`lag > 0` lag, `lag == 0` exact, `lag < 0` lead) against `PredecessorCalendar`, `SuccessorCalendar`, `ProjectDefaultCalendar`, `TwentyFourHourCalendar` (continuous UTC seconds), or `ExplicitCalendar(CalendarId)`.

### 3.3 Float & Multi-Critical-Path Semantics
- **Total Float:** `cal_A.working_duration_between(ES_A, LS_A)` (signed; negative when `LS_A < ES_A` against `planned_project_finish` or hard deadlines).
- **Free Float:** minimum early edge slack across all outgoing edges `(A -> S)` (`Fs`, `Ss`, `Ff`, `Sf`), measured on `A`'s calendar; terminal activities without outgoing dependencies compare `EF_A` against the project backward finish anchor (`planned_project_finish` or `calculated_project_finish`).
- **Criticality & Critical Paths:** activities with `Total Float <= config.critical_float_threshold` (`0` by default, including negative float) connected by driving critical edges (`edge_early_slack <= 0`) are enumerated deterministically up to `config.max_critical_paths` (default `128`), emitting a `CRITICAL_PATHS_TRUNCATED` diagnostic when capped.

---

## 4. Constraints & Deterministic Result Provenance

- All 10 `ConstraintType` values are handled: `AsSoonAsPossible`, `AsLateAsPossible` (reverse-topological free-float push without delaying successors), `StartOn`, `StartOnOrAfter`, `StartOnOrBefore`, `FinishOn`, `FinishOnOrAfter`, `FinishOnOrBefore`, `MandatoryStart`, and `MandatoryFinish`.
- `ConstraintStrength::Hard` enforces schedule bounds and rejects incompatible bounds or predecessor-violated mandatory pins with `ConstraintError::HardConstraintConflict`.
- `ConstraintStrength::PreferredTarget` leaves dates unconstrained and reports structured `ConstraintDeviation` diagnostics.
- `ScheduleEngine::calculate_with_config` validates inputs, runs CPM, computes `canonical_result_sha256` (normalizing `calculated_at` to Unix epoch `0`), binds `source_schedule_revision` and `source_model_sha256` (hash of scheduling inputs excluding `calculation_results`), and provides `ScheduleEngine::verify_provenance` to fail closed on stale revisions or un-bumped input edits.
