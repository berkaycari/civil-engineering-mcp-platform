# CEMP Primavera P6 Cross-Format Export Mapping Specification (`M7.6`)

**Shared IR Module:** `crates/cemp-primavera/src/export_canonical.rs`
**Capabilities & Profile Types:** `crates/cemp-primavera/src/export_profile.rs`

---

## 1. Shared Canonical Export Intermediate Representation (`CanonicalExportPackage`)

Both `export_schedule_model_to_xer` and `export_schedule_model_to_pmxml` execute [`build_canonical_export_package`] first so that XER and PMXML share a single source of truth for:
- M7.4 Human Review & revision SHA-256 verification (`evaluate_authorization`).
- Deterministic P6 numeric ID allocation (`P6IdRegistry`) and collision handling.
- Exact integer-tick duration-to-hours conversion (`duration_to_exact_hours`, `signed_duration_to_exact_hours`).
- Explicit `Unknown` vs `Zero` cost & quantity preservation.
- Explicit diagnostics and `FeatureLossRecord` entries for unsupported or normalized semantics.

---

## 2. Deterministic Numeric ID Management (`P6IdRegistry`)

- Primavera P6 requires positive integer `ObjectId` / internal IDs (`proj_id`, `wbs_id`, `clndr_id`, `task_id`, `task_pred_id`, `rsrc_id`, `rsrc_rate_id`, `taskrsrc_id`, `curr_id`, `unit_id`) distinct from user-visible string codes (`task_code`, `wbs_short_name`, `rsrc_short_name`, `proj_short_name`).
- `build_canonical_export_package` sorts every entity collection deterministically by canonical CEMP ID before ID allocation, ensuring identical export bytes across runs regardless of input collection order.
- When `preserve_existing_p6_ids = true`, valid numeric P6 IDs stored in `adapter_extensions["primavera_p6"]` are preserved (`IdAllocationOrigin::PreservedOriginalP6`) unless they collide with another claimed ID or a template-reserved ID (`ReservedP6Ids`), in which case a deterministic fresh ID is allocated and [`EXPORT_P6_ID_COLLISION_REALLOCATED`] is logged into `ExportIdMappingManifest`.

---

## 3. Canonical Domain Mapping Summary

| CEMP Domain Field | XER Representation (`%T`) | PMXML Representation (`<APIBusinessObjects>`) | Precision / Semantic Rule |
|---|---|---|---|
| `Project` (`project_id`, `code`, `name`, `data_date`, `plan_start`, `must_finish_by`) | `PROJECT` (`proj_id`, `proj_short_name`, `proj_name`, `last_recalc_date`, `plan_start_date`, `plan_end_date`) | `<Project>` (`ObjectId`, `Id`, `Name`, `DataDate`, `PlannedStartDate`, `MustFinishByDate`) | Requires `ScheduleDateTime::DateTime`; date-only rejected without silent midnight fabrication. |
| `WbsElement` hierarchy | `PROJWBS` (`wbs_id`, `parent_wbs_id`, `wbs_short_name`, `wbs_name`, `seq_num`, `proj_node_flag`) | Nested `<WBS>` (`ObjectId`, `ParentObjectId`, `Code`, `Name`, `SequenceNumber`) | Topological/deterministic parent ordering preserves root vs child WBS structure. |
| `Calendar` weekly shifts + exceptions | `CALENDAR` (`clndr_data` S-expression: `DaysOfWeek` 1..7 + `Exceptions` Excel serial) | `<Calendar>` (`StandardWorkWeek` Sunday..Saturday + `<HolidayOrExceptions>`) | `NonWorking` & `ModifiedWorkIntervals` mapped; multi-shift day windows preserved verbatim. |
| `Activity` identity, type, status, durations, `%` | `TASK` (`task_id`, `task_code`, `task_name`, `task_type`, `status_code`, `complete_pct_type`, durations in hours) | `<Activity>` (`ObjectId`, `Id`, `Name`, `Type`, `Status`, `PercentCompleteType`, durations in hours) | Non-terminating decimal hours (e.g., `1200s = 1/3h`) flagged (`EXPORT_NON_TERMINATING_DECIMAL_HOURS`) instead of silent float rounding. |
| `ScheduleConstraint` | `TASK.cstr_type` / `cstr_date` (`CS_MSOB`, `CS_FNLT`, etc.) | `<Activity>.PrimaryConstraintType` / `PrimaryConstraintDate` | Hard constraints without direct P6 hard/soft distinction log `EXPORT_CONSTRAINT_STRENGTH_NORMALIZED`. |
| `Dependency` (`FS`, `SS`, `FF`, `SF`, signed lag) | `TASKPRED` (`PR_FS`, `PR_SS`, `PR_FF`, `PR_SF`, `lag_hr_cnt`) | `<Relationship>` (`Finish to Start`, `Start to Start`, `Finish to Finish`, `Start to Finish`, `Lag`) | Non-zero lags under `TwentyFourHourCalendar` or unsupported explicit lag calendars trigger `EXPORT_UNSUPPORTED_LAG_CALENDAR_BASIS`. |
| `Resource`, `ResourceRate`, `ResourceAssignment` | `RSRC`, `RSRCRATE`, `TASKRSRC`, `UMEASURE`, `CURRTYPE` | `<Resource>` (`PricePerUnit`), `<ResourceAssignment>`, `<UnitOfMeasure>`, `<Currency>` | `CostAmount::Unknown` writes empty XER slot / omits XML element — never written as `0`. Direct activity cost without assignments emits `EXPORT_UNSUPPORTED_ACTIVITY_DIRECT_COST`. |
| `CostAccount` & `ExchangeRateRecord` | Not supported in M7.6 XER profile | Not supported in M7.6 PMXML profile | Explicitly flagged (`EXPORT_UNSUPPORTED_COST_ACCOUNTS`, `EXPORT_UNSUPPORTED_FX_RATES`) rather than dropped silently. |
