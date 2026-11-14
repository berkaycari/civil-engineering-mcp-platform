# CEMP Primavera XER Read Adapter Architecture (`crates/cemp-primavera`)

**Status:** Implemented (M7.5)  
**Schema Versions:**
- `cemp.primavera.xer_document.v1` (`XerDocument`)
- `cemp.primavera.xer_audit.v1` (`XerScheduleAuditReport`)
- `cemp.primavera.xer_import.v1` (`XerImportProvenance`)

---

## 1. Boundary & Crate Strategy

Primavera P6 `.xer` read support lives in its own dedicated workspace crate `crates/cemp-primavera`, depending downstream on `crates/cemp-schedule`:

- `crates/cemp-schedule` remains **100% vendor-neutral** with zero P6-specific schema types or parsers.
- `crates/cemp-primavera` has **zero dependency** on `cemp-structural`, `cemp-dask`, `cemp-project`, RFEM/AutoCAD adapters, or M8 Python workers.
- M7.5 is **strictly read-only**: no XER export, no PMXML serialization, no MCP tools, no live Primavera P6 COM/database automation.

---

## 2. Deterministic Encoding & Security Pipeline (`encoding.rs`)

Before any line scanning occurs:
1. Original raw byte digest is recorded as lowercase SHA-256 (`compute_xer_bytes_sha256`).
2. `XerSecurityLimits` bounds raw file bytes (`max_file_bytes`, default 64 MiB), tables (`max_tables`), row totals (`max_total_rows`, `max_rows_per_table`), columns/fields (`max_fields_per_row`, `max_field_bytes`), line lengths (`max_line_bytes`), and decoded text size (`max_parsed_bytes`).
3. Non-lossy decoding (`decode_xer_bytes`) enforces:
   - UTF-16 BOM (`FF FE` / `FE FF`) rejection (`UnsupportedBom`).
   - BOM conflict check (`BomEncodingConflict`) when UTF-8 BOM meets `XerEncoding::Windows1252`.
   - `Auto`: valid UTF-8 BOM (`Utf8Bom`), 7-bit ASCII (`Utf8Ascii`), or valid BOM-less UTF-8 (`Utf8WithoutBom`); rejects non-UTF-8 sequences (`InvalidOrAmbiguousUtf8`) without lossy `U+FFFD` replacement.
   - `Windows1252`: exact Microsoft Windows-1252 lookup across `0x80..=0x9F`, failing explicitly (`InvalidWindows1252Byte`) on undefined code points (`0x81`, `0x8D`, `0x8F`, `0x90`, `0x9D`).

---

## 3. State-Machine XER Parser (`xer_parser.rs`)

The parser models explicit states:
`ExpectHeader -> BeforeTable -> ExpectFields -> InRows -> AfterEndMarker`

Key invariants:
- `ERMHDR` must be the first non-empty record and carry an XER version field.
- Lines split strictly on `'\t'` (preserving consecutive-tab empty strings verbatim without collapsing fields).
- Columns are indexed by header name (`%F`) in `XerRow::fields_by_name`, making mapping resilient to P6 column reordering while preserving original `table_order` and `columns`.
- Unknown/custom P6 tables (such as `UDFTYPE`, `UDFVALUE`) and unrecognized columns are preserved losslessly in `XerDocument`.
- **Strict vs Diagnostic Mode**:
  - `XerParseMode::Strict`: immediately errors on missing/duplicate `%F`, pre-table `%F`/`%R`, duplicate column names, field-count mismatch, duplicate `%T` tables, missing `%E`, or trailing data after `%E`.
  - `XerParseMode::Diagnostic`: records structured `XerAuditIssue` findings and continues scanning safely **without** shifting fields on mismatched rows.

---

## 4. Relational Integrity & Schedule Audit Engine (`xer_audit.rs`)

`XerScheduleAuditReport` aggregates:
1. Parser diagnostics from `XerDocument::parse_diagnostics`.
2. Raw P6 relational integrity checks (`collect_raw_xer_audit`):
   - Missing or empty `PROJECT` table (`Fatal`).
   - Multi-project selection ambiguity (`XER_MULTI_PROJECT_SELECTION_REQUIRED`) or missing requested `selected_project_id` (`Fatal`).
   - Duplicate primary keys (`proj_id`, `clndr_id`, `wbs_id`, `task_id`, `task_pred_id`, `rsrc_id`, `taskrsrc_id`).
   - Duplicate project-level `task_code` (`XER_DUPLICATE_TASK_CODE`), handled without entity collision because canonical `ActivityId` uses immutable `task_id`.
   - Orphan parent WBS (`XER_ORPHAN_WBS_PARENT`), orphan task WBS (`XER_ORPHAN_TASK_WBS`), orphan task calendar (`XER_ORPHAN_TASK_CALENDAR`), orphan dependency tasks (`XER_ORPHAN_DEPENDENCY_TASK`), self-loops (`XER_SELF_LOOP_DEPENDENCY`), cross-project links (`XER_CROSS_PROJECT_DEPENDENCY`), and dependency cycles via deterministic Kahn topological check (`XER_DEPENDENCY_CYCLE`).
   - Missing/corrupted `CALENDAR.clndr_data`, invalid numbers, negative durations/costs.
3. Canonical domain validation issues mapped from `cemp_schedule::ScheduleModel::validate()`.

The report provides both canonical SHA-256 JSON (`to_canonical_json`) and deterministic engineering text formatting (`render_human_readable`).

---

## 5. Provenance & Authority Boundary (`xer_provenance.rs`)

- `XerImportProvenance` (`cemp.primavera.xer_import.v1`) records raw XER SHA-256, detected encoding, `ERMHDR` metadata, selected `proj_id`, per-table row counts, and canonical `ScheduleModel` SHA-256.
- Distinct from M7.4 PDF `ExtractionBatch` and `HumanReviewRecord`: XER imports cannot bypass M7.4 human review for downstream export workflows when required, and never populate `ScheduleModel::calculation_results` with external P6 float/date numbers.
