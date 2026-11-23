# Milestone Acceptance Record — M7.5: Primavera P6 XER Read Adapter & Schedule Audit

- **Milestone:** `M7.5` — Primavera P6 XER Read Adapter & Schedule Audit
- **Status:** Accepted (Offline-Verified; Live Primavera P6 Software Not Installed in Environment)
- **Branch:** `main`
- **Primary Crate:** `crates/cemp-primavera`
- **Related Hardening Fix:** Iterative cycle detection in `crates/cemp-schedule/src/validation.rs` (`detect_dependency_cycles`) preventing stack overflow on deep linear dependency chains (`>= 5,000` activities on Windows 1 MB default stack)

---

## 1. Delivered Scope

1. **Non-Lossy Encoding & Security Pipeline** (`crates/cemp-primavera/src/encoding.rs`):
   - Supports `Auto`, `Utf8`, `Utf8BomRequired`, and `Windows1252` modes with exact `DetectedEncoding` reporting (`Utf8Bom`, `Utf8Ascii`, `Utf8WithoutBom`, `Windows1252Explicit`).
   - Rejects undefined Windows-1252 bytes (`0x81`, `0x8D`, `0x8F`, `0x90`, `0x9D`), UTF-16 BOMs (`FF FE` / `FE FF`), BOM/Windows-1252 conflicts, and non-UTF-8 inputs under `Auto`/`Utf8` without lossy substitution.
   - Records raw input byte SHA-256 (`compute_xer_bytes_sha256`) and enforces configurable `XerSecurityLimits`.
2. **Deterministic State-Machine XER Parser & Typed Read Model** (`xer_model.rs`, `xer_parser.rs`):
   - Validates `ERMHDR`, `%T`, `%F`, `%R`, and `%E` markers in explicit parser states.
   - Splits lines strictly on `'\t'` preserving empty consecutive-tab fields without column shifting.
   - Resolves columns by `%F` header name (resilient to P6 column reordering), preserves original table/row order, and preserves unknown tables/columns losslessly.
   - Separates `XerParseMode::Strict` vs `XerParseMode::Diagnostic`.
3. **P6 Calendar S-Expression Parser** (`xer_calendar.rs`):
   - Parses `CALENDAR.clndr_data` `DaysOfWeek` (`1`=Sunday .. `7`=Saturday) with multi-interval working shifts and `Exceptions` (Excel serial dates & ISO dates).
   - Never fabricates an `8h/day` fallback on missing or corrupted `clndr_data`; emits explicit `Error` diagnostics (`XER_CALENDAR_DATA_MISSING`, `XER_CALENDAR_DATA_UNPARSEABLE`, `XER_CALENDAR_MISSING_DAYS_OF_WEEK`).
4. **Canonical `ScheduleModel` Mapping & Strict Authority Boundaries** (`xer_mapping.rs`):
   - Maps `PROJECT`, `PROJWBS`, `TASK`, `TASKPRED`, `CALENDAR`, `RSRC`, `TASKRSRC`, `CURRTYPE`, `UMEASURE`, and `RSRCRATE`.
   - Keeps P6 internal `task_id` cleanly separate from user-editable `task_code`.
   - Enforces explicit `selected_project_id` on multi-project `.xer` inputs.
   - Excludes P6 pre-calculated CPM outputs (`early_*`, `late_*`, `total_float_hr_cnt`, `free_float_hr_cnt`) from `ScheduleModel::calculation_results`, preserving them solely in `adapter_extensions["primavera_p6"]` and `SourceProvenance::external_reference_notes`.
   - Supports optional standalone M7.2 recalculation (`compute_cpm_after_import`) into `recalculated_cpm`.
5. **Relational Integrity Audit & Provenance** (`xer_audit.rs`, `xer_provenance.rs`):
   - Produces deterministic `XerScheduleAuditReport` (`cemp.primavera.xer_audit.v1`) with canonical SHA-256 JSON and `render_human_readable()`.
   - Produces `XerImportProvenance` (`cemp.primavera.xer_import.v1`), strictly separate from M7.4 PDF `ExtractionBatch` / `HumanReviewRecord`.
6. **Documentation**:
   - [CEMP Primavera XER Read Adapter Architecture](../architecture/cemp-primavera-xer-read-adapter.md)
   - [Primavera P6 XER Mapping Specification](../architecture/cemp-primavera-xer-mapping.md)

---

## 2. Quality Gates & Measured Test Evidence

All offline checks below ran locally on `main` (no `git push`, no GitHub Actions CI triggered):

- `cargo fmt --all -- --check`: passed after final edits.
- `cargo check --workspace --all-targets`: passed after final edits.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed after final edits.
- `cargo test -p cemp-schedule`: passed (`calendar_engine_tests`: 5, `cash_flow_and_scurve_tests`: 3, `cost_and_fx_tests`: 4, `cost_performance_tests`: 1, `cpm_engine_tests`: 6, `cpm_performance_tests`: 1, `domain_entities_tests`: 7, `extraction_provenance_tests`: 4, `human_review_and_gate_tests`: 4, `schedule_model_validation_tests`: 10, doc-test: 1 compile_fail).
- `cargo test -p cemp-primavera`: passed (`xer_mapping_and_audit_tests`: 4, `xer_parser_and_encoding_tests`: 4, `xer_scale_performance_tests`: 1).
- `cargo test --workspace --all-targets` & `cargo test --workspace --release`: passed.
- **Measured Synthetic Scale Timings (`xer_scale_performance_tests`):**
  - Debug profile (`--all-targets`): `100` activities = `16.28 ms`, `1,000` activities = `138.49 ms`, `5,000` activities = `710.88 ms`.
  - Release profile (`--release`): `100` activities = `3.36 ms`, `1,000` activities = `24.46 ms`, `5,000` activities = `145.66 ms`.

---

## 3. Known Limitations & Unverified Boundaries

- **Synthetic vs. Live P6:** All tests use synthetic offline `.xer` fixtures crafted from documented Primavera P6 XER conventions (`ERMHDR`, `%T`/`%F`/`%R`/`%E`, `clndr_data`). Real multi-megabyte exports produced directly by desktop/EPPM Primavera P6 have **not** been tested here (reserved for M7.8 live P6 interoperability testing).
- **Read-Only Scope:** XER/PMXML export (`M7.6`) and MCP tool handlers (`M7.7`) remain intentionally out of scope.
- **Unmapped P6 Enterprise Tables:** Secondary P6 tables (`UDFTYPE`, `UDFVALUE`, `PROJCALS`, baselines, expense items) are preserved losslessly in `XerDocument` rather than mapped into dedicated domain entities.
