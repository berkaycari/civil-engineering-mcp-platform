# Milestone H4 — Excel Preservation Patching, Formula Inspection & Office COM Recalculation Acceptance Record

- **Milestone:** `H4` (Post-M8 Hardening Phase 4, per `CEMP_HARDENING_ROADMAP.md`)
- **Date:** 2026-11-18
- **Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
- **Starting Baseline (`H6` + P6 Fix Accepted):** `6351c06`
- **Status:** **Implemented & Verified** (Cross-platform `cemp-excel` + `openpyxl` worker + MCP workflow verified; live Windows Office 16 `EXCEL.EXE` COM recalculation & PDF export smoke-tested)

---

## 1. Implemented Deliverables

| Component / Audit ID | Implemented Behavior | Primary Files |
| :--- | :--- | :--- |
| **`EXCEL-001` (`PreservationMode`)** | Separated `PreservationMode::StrictCanonical` (unchanged M3 fail-closed guarantee) from `PreservationMode::NonDestructivePatch` via `assess_workbook_preservation_with_mode`, exposing `WorkbookPackageInventory` (drawings, media, charts, formulas, merges, styles) while still rejecting corrupt OOXML, external links, and VBA macros (`vbaProject.bin`, `.xlsm`) | `crates/cemp-excel/src/preservation.rs`, `crates/cemp-excel/src/lib.rs`, `crates/cemp-excel/tests/preservation_tests.rs` |
| **`DASK-004` (External Tables)** | Added `ExternalTableReadOptions` + `read_external_table_from_worksheet` (header row detection, ID column mapping, explicit `column_units` overrides, trailing unit parsing `Mass (g)` / `Width [mm]`) and wired optional external parameters into `cemp_excel_read_table` | `crates/cemp-excel/src/lib.rs`, `crates/cemp-excel/tests/workbook_tests.rs`, `apps/cemp-mcp/src/tools.rs` |
| **Python Worker `openpyxl` (`H4.2`)** | Added optional `[excel]` extra (`openpyxl>=3.1.0,<4.0.0`) to `workers/python-runtime/pyproject.toml`, added `"openpyxl"` to `probe.py`, implemented `cemp.excel.inspect_and_patch.v1` (dual formula/cached inspection, `cell_patches` + `table_patches`, formula-overwrite guard `ERR_EXCEL_FORMULA_OVERWRITE_FORBIDDEN`, VBA macro block, untouched-sheet & OOXML drawing/media/chart readback verification) | `workers/python-runtime/cemp_python_worker/{excel.py, probe.py, registry.py}`, `workers/python-runtime/pyproject.toml`, `workers/python-runtime/tests/test_python_worker.py` |
| **Windows Excel COM Bridge (`H4.3`)** | Implemented `cemp.excel.com_recalculate_export.v1` behind isolated headless PowerShell COM automation (`Visible = False`, `DisplayAlerts = False`, `AutomationSecurity = 3` force-disabling macros) supporting `CalculateFullRebuild()`, atomic `.xlsx` save, and PDF export (`ExportAsFixedFormat`), failing closed with `ERR_EXCEL_COM_UNAVAILABLE` when Office is absent | `workers/python-runtime/cemp_python_worker/excel.py`, `crates/cemp-python-runtime/src/registry.rs` |
| **MCP Workflow & Security (`H4.4`)** | Registered `cemp_excel_inspect_formulas`, `cemp_excel_patch_preview`, `cemp_excel_patch_apply`, and `cemp_excel_com_recalculate_export` (`58` total MCP tools); enforced HMAC `SignedApprovalToken`, project revision check, file lock, post-patch preservation verification, `ArtifactManifest` registration, and blocked raw `cemp_python_worker_execute` calls for `MutationApply` operations | `apps/cemp-mcp/src/workflows/{excel_h4.rs, python_runtime.rs, mod.rs}`, `apps/cemp-mcp/src/lib.rs`, `apps/cemp-mcp/tests/{excel_h4_workflow_test.rs, stdio_handshake_test.rs}` |

---

## 2. Verification Evidence

- **27-Sheet Complex Workbook Test (`test_inspect_patch_preserves_27_sheets_21_drawings_charts_styles_and_formulas`):** Created a 27-sheet `.xlsx` containing 21 embedded PNG drawings (`xl/media/*`), 1 `BarChart` (`xl/charts/*`), custom `numFmt` (`#,##0.00" g"`), bold fonts, merged cells (`C1:D1`), and `=SUM(B2:B2)` formula; verified `inspect` + `patch` updated targeted cells, preserved all 27 sheets (`25` untouched sheets hash-verified), 21 media parts, drawings, chart, custom styles, and formulas, while rejecting unapproved formula overwrites and `..` path traversal.
- **Live Windows Office 16 `EXCEL.EXE` COM Smoke Test:** Executed `cemp.excel.com_recalculate_export.v1` against host `C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE` on a scratch workbook (`=B2*2` and `=SUM(B2:B3)` with initially missing cached values): recalculated values read back as `25` and `37.5` and exported a valid `%PDF-1.7` file.
- **Offline Multi-OS Fallback Verification:** Confirmed `ERR_EXCEL_COM_UNAVAILABLE` / `ERR_DEPENDENCY_MISSING` triggers cleanly without fabricating values when Excel COM is disabled/absent, plus mocked COM subprocess readback verification.

---

## 3. Known Limitations & Out of Scope

- VBA macro-enabled `.xlsm` workbooks and `xl/vbaProject.bin` payloads remain strictly blocked from mutation by security policy.
- Live Excel COM recalculation requires a Windows host with Microsoft Office Excel installed; cross-platform hosts rely on `openpyxl` inspection/patching and explicitly report `formula_recalculation_performed: false`.
