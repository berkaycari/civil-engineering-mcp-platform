# CEMP MCP Scheduling & Primavera Tools Architecture (`M7.7`)

## 1. Overview and Layering Boundary

The `apps/cemp-mcp` crate exposes CEMP's scheduling, CPM calculation, budget/cash-flow computation, Primavera P6 XER/PMXML export, Primavera P6 XER read/audit, what-if scenario simulation, and schedule comparison capabilities through six registered MCP tools.

Strict crate dependency separation is enforced:

- `crates/cemp-schedule` (`M7.1`–`M7.4`): Pure vendor-neutral scheduling domain model, deterministic CPM & calendar engine, resource costing & cash-flow engine, and extraction/review provenance contract. **Zero dependency on MCP or Primavera.**
- `crates/cemp-primavera` (`M7.5`–`M7.6`): Deterministic Primavera P6 XER read/audit/mapping and XER/PMXML export adapters. **Depends strictly on `cemp-schedule`, never `apps/cemp-mcp`.**
- `apps/cemp-mcp` (`M7.7`): Thin MCP protocol & security orchestration layer (`CempServer` + `workflows::scheduling`). Never duplicates CPM math, cost aggregation, XER parsing, or Primavera serialization logic.

## 2. Registered MCP Tools

All six tools return a canonical JSON envelope (`cemp.mcp.scheduling.response.v1`) with `success`, `outcome`, optional `error_kind`/`error_code`/`error_message`, typed `result`, structured `diagnostics`, `provenance`, `model_sha256`, `revision`, and `warnings`.

| Tool Name | Purpose | Workspace Side Effects | M7.4 Approval Required |
| --- | --- | --- | --- |
| `build_and_calculate_schedule` | Validate `ScheduleModel` (inline or file) and run deterministic M7.2 CPM + optional M7.3 cost & cash flow | Read-only (zero disk writes) | No |
| `validate_schedule_model` | Separate structural validation, CPM/cost feasibility, M7.4 human-review eligibility, and Primavera compatibility | Read-only (zero disk writes) | Reported separately (`export_eligible`) |
| `export_primavera_file` | Version-aware Primavera `.xer` or native Oracle `<APIBusinessObjects>` PMXML export using `write_export_artifact_atomic` | Writes ONLY approved workspace-relative `output_file` (temp + SHA-256 + atomic rename) | Yes (`source_aware` default) |
| `read_and_audit_schedule` | Bounded `.xer` parse, audit, and mapping to `ScheduleModel` + optional separate M7.2 CPM (`recalculated_cpm`) | Read-only (zero disk writes) | No (sets `Draft`, P6 metrics isolated) |
| `simulate_what_if_scenario` | Clones baseline, increments scenario revision, resets authority to `Draft`, applies typed `ScenarioChange` edits, computes CPM & cost deltas | Read-only (baseline & disk completely untouched) | No (scenario output is non-approved) |
| `compare_schedules` | Canonical ID-based structural entity diff + optional M7.2 CPM and M7.3 cost deltas preserving `Unknown` vs `0` | Read-only (zero disk writes) | No |

## 3. Authority and Format Separation

1. **`EngineeringChecked` Separation**: Every scheduling MCP response records `engineering_checked: false`. Schedule validation or CPM completion never asserts structural engineering sign-off.
2. **M7.4 Approval Preservation**: `read_and_audit_schedule` and `simulate_what_if_scenario` never mark models `HumanReviewed`. `export_primavera_file` enforces M7.4 cryptographic bindings via `cemp-primavera` (`HumanReviewRequired` / `StaleApproval` when missing or mismatched).
3. **PMXML vs Microsoft Project XML**: `export_primavera_file` with `format: "pmxml"` strictly emits native Oracle Primavera P6 `<APIBusinessObjects>` XML, never Microsoft Project XML.
4. **Offline vs Live P6 Certification (`ImportReady`)**: Offline XER/PMXML exports carry `StructurallyVerifiedSyntheticOnly` or `PreviewDiagnosticOnly`, never `ImportReady` (live Primavera P6 import/round-trip verification is deferred to `M7.8`).
5. **P6 Imported Date/Float Isolation**: `read_and_audit_schedule` stores imported P6 pre-calculated dates/floats strictly inside `adapter_extensions["primavera_p6"]` and `source_provenance.external_reference_notes`, leaving `ScheduleModel.calculation_results = None` while optional recalculation flows exclusively into `recalculated_cpm`.
6. **Multi-Project XER Selection**: Multi-project XER inputs without explicit `selected_project_id` fail closed with `project_selection_required`.
