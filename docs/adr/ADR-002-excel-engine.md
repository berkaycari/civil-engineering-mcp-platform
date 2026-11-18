# ADR-002: Rust XLSX engine boundary

**Status:** Accepted for M3.1  
**Date:** 2026-11-08

## Decision

CEMP uses two focused MIT-compatible Rust libraries behind the `cemp-excel`
boundary:

- `calamine 0.38` for workbook and worksheet inspection.
- `rust_xlsxwriter 0.102` (`MIT OR Apache-2.0`) for XLSX creation.

Both projects are actively maintained and publish pure-Rust implementations.
Using separate read and write adapters avoids forcing a writer to interpret
existing workbooks or a reader to provide mutation semantics that it does not
own.

## Alternatives considered

`umya-spreadsheet` provides broader workbook mutation and formatting support, but
its larger mutable object model is not needed for M3.1. `xlsxwriter-rs` is a
binding to a native C library and would add a platform/runtime dependency that
conflicts with CEMP's cross-platform Rust-first boundary.

## Boundaries and limitations

**M3.1** supports deterministic creation and inspection of basic canonical CEMP cell values (`StrictCanonical`).
**H4 Amendment (2026-11-18):** To support real styled multi-sheet engineering workbooks (with custom `numFmt`, formulas, merged cells, charts, and embedded PNG drawings) without sacrificing M3 strictness:

- `cemp-excel::preservation` adds `PreservationMode::NonDestructivePatch` (`assess_workbook_preservation_with_mode`) alongside `StrictCanonical`, allowing styled multi-sheet/formula/drawing workbooks to enter the sandboxed Python worker while still failing closed on corrupt OOXML, external network relationships, or VBA macro binaries (`vbaProject.bin`, `.xlsm`).
- `cemp-excel::read_external_table_from_worksheet` adds `ExternalTableReadOptions` for mapping external worksheets without `__cemp_metadata`.
- Sandboxed Python worker `cemp.excel.inspect_and_patch.v1` (`openpyxl`, registered under `MutationApply`) performs dual-pass formula/cached inspection (`data_only=False` + `data_only=True`) and atomic patched saves with readback and OOXML drawing/media/chart verification behind HMAC preview/approval gates (`cemp_excel_patch_preview` / `cemp_excel_patch_apply`).
- Isolated Windows COM worker `cemp.excel.com_recalculate_export.v1` (`cemp_excel_com_recalculate_export`, explicit `approved=true`, `AutomationSecurity = 3` macros force-disabled) executes `CalculateFullRebuild()` and PDF export using host Office `EXCEL.EXE`, failing closed (`ERR_EXCEL_COM_UNAVAILABLE`) on non-Windows/uninstalled hosts rather than fabricating calculated values.
