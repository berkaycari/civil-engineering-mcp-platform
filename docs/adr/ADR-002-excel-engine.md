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

`cemp-excel` exposes typed values and worksheet coordinates rather than leaking
third-party workbook types. M3.1 supports deterministic creation and inspection
of basic cell values. Formula text is not evaluated: this slice does not promise
formula preservation or recalculation, and cached values from an existing file
must not be treated as newly calculated engineering results. Formatting,
styles, charts, macros, named ranges, and workbook mutation are deferred.
