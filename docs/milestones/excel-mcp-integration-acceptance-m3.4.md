# M3.4 Acceptance Record — Excel MCP Integration

## Implemented

- Added `cemp_excel_inspect` with bounded non-empty typed cell output.
- Added `cemp_excel_read_table` for CEMP metadata worksheets, including typed
  values, units, source coordinates, required columns, and provenance.
- Added deterministic `cemp_excel_table_preview` and approval-gated
  `cemp_excel_table_apply`.
- Preview tokens bind the relative target path, worksheet, table payload, current
  file SHA-256, and project identity/revision. Apply recomputes this binding.
- Apply writes an exclusive temporary workbook, reopens it, compares the typed
  table semantically, and then replaces the target with rollback protection.
- Existing workbooks are only updated when the target worksheet is
  CEMP-managed. Formula/error cells are rejected rather than silently rewritten.
- Registered outputs use `ArtifactType::ScheduleXlsx`; manifest identity,
  revision, SHA-256, size, and freshness are verified through the existing
  project APIs.

## Tool contract

All paths are workspace-relative. The four tools accept typed JSON-schema DTOs.
`cemp_excel_table_preview` is read-only. The apply tool requires
`approved: true`, the preview token, and an optional expected project revision.
An apply request with changed file content, project revision, or table payload is
rejected.

## Boundaries and known limitations

- Formula evaluation/recalculation is not supported.
- `.xlsm` and non-XLSX files are rejected.
- Existing workbook rewrites support only values that the inspection layer can
  represent. Formula/error cells and unmanaged target worksheets are rejected;
  styles, macros, external links, and other unsupported workbook features are not
  silently claimed to be preserved.
- A workspace without a manifest can create an unregistered workbook. When a
  manifest exists, registration is atomic and failure restores the prior
  workbook.

## Verification

- `cargo test -p cemp-mcp --all-targets`
- New regression coverage verifies preview read-only behavior, explicit approval,
  token invalidation after target changes, semantic readback, typed table reading,
  and safe path handling.
