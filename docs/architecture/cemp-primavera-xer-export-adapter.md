# CEMP Primavera XER Export Adapter Architecture (`crates/cemp-primavera`)

**Status:** Implemented (M7.6, Offline Structural & Round-Trip Verification)
**Primary Modules:**
- `crates/cemp-primavera/src/xer_export.rs`
- `crates/cemp-primavera/src/xer_template.rs`
- `crates/cemp-primavera/src/export_canonical.rs`
- `crates/cemp-primavera/src/export_profile.rs`
- `crates/cemp-primavera/src/export_fs.rs`

**Schema Versions:**
- `cemp.primavera.export_manifest.v1` (`PrimaveraExportManifest`)
- `cemp.primavera.export_validation.v1` (`PrimaveraExportValidationReport`)

---

## 1. Boundary & Architectural Rules

- `crates/cemp-schedule` remains **100% vendor-neutral** with zero Primavera XER serialization or schema types.
- `export_schedule_model_to_xer` depends on [`build_canonical_export_package`] so XER and PMXML share identical M7.4 review gates, deterministic ID allocation, unit/duration conversions, and diagnostic/feature-loss reporting.
- **No fabricated P6 checksums or false certification:** Because Primavera P6's proprietary XER checksum/trailer algorithm is not established offline, M7.6 sets [`P6ChecksumStatus::NotGeneratedUnverified`] and blocks [`ExportArtifactCertification::ImportReady`] under [`CompatibilityGatePolicy::RequireVerifiedNativeCompatibility`]. Offline verification emits [`ExportArtifactCertification::StructurallyVerifiedSyntheticOnly`] (or `PreviewDiagnosticOnly` in `Preview` mode).

---

## 2. Version Profiles, Mode Separation & Compatibility Gating

- **Supported Target Versions (`PrimaveraExportVersion`):** `20.12` (`P6R20_12`), `21.12` (`P6R21_12`), `22.12` (`P6R22_12`), `23.12` (`P6R23_12`), `24.12` (`P6R24_12`). Unknown strings map to `PrimaveraExportVersion::Unsupported(raw)` and fail closed in `Strict` mode (`XerTemplateError::UnsupportedVersion`) without silent fallback.
- **`PrimaveraExportMode::Strict` vs `Preview`:**
  - `Strict` requires an untampered `XerTemplateSpec`, rejects version mismatches (`XerTemplateError::VersionMismatch`), rejects `RequireVerifiedNativeCompatibility` unless a verified genuine template & checksum exist, rejects M7.4 review/hash violations, rejects control characters (`\t`, `\r`, `\n`, C0/NUL), rejects unsupported features (`LagCalendarBasis::TwentyFourHourCalendar`, direct activity control cost without `ResourceAssignment`, `CostAccount` hierarchy, FX rate tables), and rejects `ExportDiagnosticSeverity::Blocking` / `Error` findings.
  - `Preview` normalizes XER delimiter characters (`\t`, `\r`, `\n`) with explicit warning diagnostics (`XER_CONTROL_CHAR_NORMALIZED`) and certifies outputs as `PreviewDiagnosticOnly`.

---

## 3. Template Verification & Project Isolation (`xer_template.rs`)

[`load_and_verify_xer_template`] enforces:
1. Optional `expected_sha256` verification against raw template bytes (`XerTemplateError::Sha256Mismatch`).
2. Strict `XerParseMode::Strict` parse and `ERMHDR` version verification (`XerTemplateError::VersionMismatch` against both `spec.expected_version` and `options.target_version`).
3. Presence of mandatory global dictionary tables (`CURRTYPE`, `UMEASURE`).
4. **Scope Isolation:** Unrelated template `PROJECT` rows and their project data (`PROJWBS`, `TASK`, `TASKPRED`, `TASKRSRC`, project `CALENDAR`) are excluded from the exported schedule (`XER_TEMPLATE_PROJECTS_ISOLATED`), while their numeric IDs are added to `ReservedP6Ids` so newly allocated P6 IDs never collide with template records.
5. **Template Dictionary & Schema Extension Preservation:** Global `CURRTYPE`/`UMEASURE` entries and template-defined column lists (`clndr_data`, `CURRTYPE.base_exch_rate`, etc.) are preserved cleanly.

---

## 4. M7.4 Approval Gate, Non-Destructive Atomic Write & Self-Validation

1. **Authorization & Provenance Gate:**
   - PDF-origin models (`SourceProvenance::source_document` / `extraction_batch_id`), explicit `ExtractionBatch`/`HumanReviewRecord`, or `ExportAuthorizationPolicy::RequireHumanReview` must satisfy M7.4 `check_schedule_export_eligibility`.
   - Non-PDF models still enforce `model.validate_strict()` and verify `model.revision.model_sha256` matches `model.canonical_sha256()` (`EXPORT_STALE_MODEL_REVISION_HASH`).
2. **Automatic M7.5 Round-Trip Self-Validation:**
   - Every generated `.xer` byte stream is re-parsed via M7.5 [`parse_xer_bytes`] (`XerParseMode::Strict`), audited with [`audit_xer_document`], mapped back via [`map_xer_to_schedule_model`], and verified with [`compare_xer_round_trip`] across project, WBS, calendar, activity, dependency, constraint, resource, and assignment counts/identities before returning success.
3. **Non-Destructive Atomic Output (`export_fs.rs`):**
   - [`write_export_artifact_atomic`] rejects `..` path traversal, protects all `protected_source_paths`, refuses implicit overwrites unless `overwrite_authorized = true`, writes to a sibling temp file with `sync_all`, atomically renames, and verifies post-write SHA-256 against `manifest.output_sha256`.
