# Primavera P6 XER to Canonical `ScheduleModel` Mapping Specification (`crates/cemp-primavera`)

**Status:** Implemented (M7.5)

---

## 1. Lookup & Identity Rules

All table mappings in `xer_mapping.rs` read columns strictly **by header name (`%F`)**, never by hard-coded column position:

| P6 Entity / Field | Canonical `cemp-schedule` Target | Notes / Safety Guarantee |
|---|---|---|
| `PROJECT.proj_id` | `ProjectId("P6-PROJ-{proj_id}")` | Multi-project files require explicit `XerReadOptions::selected_project_id`. |
| `PROJECT.proj_short_name` / `proj_name` | `Project::project_code` / `name` | Raw metadata preserved in `adapter_extensions["primavera_p6"]`. |
| `PROJECT.curr_id` via `CURRTYPE` | `Project::base_currency` | Header currency used next; falls back to `USD` only with explicit `XER_CURRENCY_UNSPECIFIED` warning. |
| `PROJWBS.wbs_id` | `WbsId("P6-WBS-{wbs_id}")` | Filtered strictly to selected `proj_id`; hierarchy via `parent_wbs_id` & `seq_num`. |
| `TASK.task_id` | `ActivityId("P6-ACT-{task_id}")` | **Never** keyed by editable `task_code`; duplicate `task_code`s remain separate entities and emit audit errors. |
| `TASK.task_code` / `task_name` | `Activity::activity_code` / `name` | Fallback `P6-TASK-{task_id}` flagged with `XER_MISSING_TASK_CODE`. |
| `TASKPRED.task_pred_id` | `DependencyId("P6-DEP-{task_pred_id}")` | Links referencing tasks outside selected project are NOT internalized and emit `XER_CROSS_PROJECT_DEPENDENCY`. |
| `CALENDAR.clndr_id` | `CalendarId("P6-CAL-{clndr_id}")` | Included when global, owned by selected project, or referenced by selected tasks/project. |
| `RSRC.rsrc_id` | `ResourceId("P6-RSRC-{rsrc_id}")` | Uses `UMEASURE`, `CURRTYPE`, and `RSRCRATE.cost_per_qty`. |
| `TASKRSRC.taskrsrc_id` | `ResourceAssignmentId("P6-TR-{taskrsrc_id}")` | Activity direct costs remain `CostAmount::unknown_with_reason(...)` to guarantee zero double-counting with M7.3. |

---

## 2. Duration, Lag, and Cost Semantics

- **Durations (`target_drtn_hr_cnt`, `remain_drtn_hr_cnt`, `act_drtn_hr_cnt`)**:
  - Parsed via exact base-10 `ExactDecimal::parse` (never `f32`/`f64`) in hours and converted deterministically to `ScheduleDuration` seconds (`hours * 3600`).
  - Fractional hours (e.g., `16.5h` -> `59,400s`) convert without workday-hours guessing (`8h/day` assumptions are forbidden).
  - Sub-second precision triggers explicit `XER_DURATION_SUBSECOND_ROUNDED` warning; negative values emit `XER_NEGATIVE_DURATION` error.
- **Lags (`TASKPRED.lag_hr_cnt`)**:
  - Supports negative lead and positive lag (`SignedDuration`), mapped with `PR_FS -> Fs`, `PR_SS -> Ss`, `PR_FF -> Ff`, `PR_SF -> Sf`.
- **Unknown vs Explicit Zero Cost (`CostAmount`)**:
  - Blank/missing `target_cost` / `act_reg_cost` / `remain_cost` or missing `RSRCRATE` maps to `CostAmount::Unknown { .. }`.
  - Literal `"0"` maps to `CostAmount::Known(Money::zero(currency))`.

---

## 3. Calendar S-Expression Mapping (`xer_calendar.rs`)

- Parses `CALENDAR.clndr_data` `DaysOfWeek` (`1`=Sunday .. `7`=Saturday) with multiple intra-day `(s|HH:MM|f|HH:MM)` working shifts.
- Parses `Exceptions` supporting Excel/Primavera serial dates (`d|<serial>`, 1899-12-30 epoch) and `YYYY-MM-DD` / `YYYYMMDD`, distinguishing non-working holidays (`intervals` empty -> `CalendarExceptionKind::NonWorking`) from special working exceptions (`CalendarExceptionKind::Working`).
- Missing or unparseable `clndr_data` **never** falls back to a fabricated 8h/day calendar; all weekdays stay non-working placeholders and emit `XER_CALENDAR_DATA_MISSING` / `XER_CALENDAR_DATA_UNPARSEABLE`.

---

## 4. Constraint Mapping (`TASK.cstr_type`, `cstr_type2`)

| P6 Code | Canonical `ConstraintType` | `ConstraintStrength` |
|---|---|---|
| `CS_ASAP` | `AsSoonAsPossible` | `PreferredTarget` |
| `CS_ALAP` | `AsLateAsPossible` | `PreferredTarget` |
| `CS_SNET` | `StartOnOrAfter` | `PreferredTarget` |
| `CS_SNLT` | `StartOnOrBefore` | `PreferredTarget` |
| `CS_FNET` | `FinishOnOrAfter` | `PreferredTarget` |
| `CS_FNLT` | `FinishOnOrBefore` | `PreferredTarget` |
| `CS_MSO` | `StartOn` | `PreferredTarget` |
| `CS_MFO` | `FinishOn` | `PreferredTarget` |
| `CS_MSOB` | `MandatoryStart` | `Hard` |
| `CS_MFOB` | `MandatoryFinish` | `Hard` |

Unsupported P6 constraint strings emit `XER_UNSUPPORTED_CONSTRAINT_TYPE` warnings without silent misinterpretation.

---

## 5. Pre-Calculated P6 CPM Separation Boundary

Primavera P6 exported calculation outputs (`early_start_date`, `early_end_date`, `late_start_date`, `late_end_date`, `total_float_hr_cnt`, `free_float_hr_cnt`) are **strictly excluded** from `ScheduleModel::calculation_results`:
- Stored in `Activity::adapter_extensions["primavera_p6"]` and `SourceProvenance::external_reference_notes`.
- When `XerReadOptions::compute_cpm_after_import` is `true` and validation succeeds, CEMP's M7.2 `ScheduleEngine::calculate` output is returned separately in `XerReadResult::recalculated_cpm` / `XerScheduleMapping::recalculated_cpm`.
