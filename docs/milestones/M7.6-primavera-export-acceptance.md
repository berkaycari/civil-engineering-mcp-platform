# Milestone Acceptance Record — M7.6: Primavera P6 PMXML / XER Export Adapter

- **Milestone:** `M7.6` — Primavera P6 PMXML / XER Export Adapter
- **Status:** Accepted (Offline Structural & Self-Validation Verified; Live Primavera P6 Software & Oracle XSDs Not Present in Environment)
- **Branch:** `main`
- **Primary Crate:** `crates/cemp-primavera`

---

## 1. Delivered Scope

1. **Version-Aware Profiles, Compatibility Gates & Manifests** (`crates/cemp-primavera/src/export_profile.rs`):
   - Explicit `PrimaveraExportVersion` (`20.12`, `21.12`, `22.12`, `23.12`, `24.12`, `Unsupported`) with fail-closed rejection of unknown versions.
   - Explicit `PrimaveraExportMode` (`Strict` vs `Preview`) and `CompatibilityGatePolicy` (`RequireVerifiedNativeCompatibility` vs `AllowSyntheticProfileOnly`).
   - Explicit `ExportArtifactCertification` (`ImportReady`, `StructurallyVerifiedSyntheticOnly`, `PreviewDiagnosticOnly`, `Blocked`), `P6ChecksumStatus::NotGeneratedUnverified`, `PrimaveraExportManifest` (`cemp.primavera.export_manifest.v1`), and `PrimaveraExportValidationReport` (`cemp.primavera.export_validation.v1`).
2. **Shared Canonical Export IR, M7.4 Authorization & Deterministic ID Registry** (`crates/cemp-primavera/src/export_canonical.rs`):
   - Enforces M7.4 `check_schedule_export_eligibility` whenever `ExportAuthorizationPolicy::RequireHumanReview`, PDF provenance (`SourceProvenance`), `ExtractionBatch`, or `HumanReviewRecord` is present; enforces `ScheduleModel::validate_strict()` and `revision.model_sha256` equality on trusted non-PDF schedules.
   - `P6IdRegistry` preserves non-colliding P6 IDs cleanly and deterministically reallocates collisions (`EXPORT_P6_ID_COLLISION_REALLOCATED`).
   - Rejects non-terminating decimal hours (`EXPORT_NON_TERMINATING_DECIMAL_HOURS`), unsupported lag calendar basis on non-zero lags (`EXPORT_UNSUPPORTED_LAG_CALENDAR_BASIS`), direct activity control costs without assignments (`EXPORT_UNSUPPORTED_ACTIVITY_DIRECT_COST`), unmapped cost accounts (`EXPORT_UNSUPPORTED_COST_ACCOUNTS`), and unmapped FX rates (`EXPORT_UNSUPPORTED_FX_RATES`) instead of silently dropping or rounding data.
   - Preserves `CostAmount::Unknown` cleanly as absent/empty fields rather than `0`.
3. **Template-Verified, Deterministic XER Exporter & M7.5 Self-Validator** (`xer_template.rs`, `xer_export.rs`):
   - Verifies template SHA-256 (`XerTemplateError::Sha256Mismatch`), strict version match (`XerTemplateError::VersionMismatch`), and global `CURRTYPE`/`UMEASURE` tables while isolating unrelated template `PROJECT` rows (`XER_TEMPLATE_PROJECTS_ISOLATED`).
   - Rejects control chars (`\t`, `\r`, `\n`, C0) in `Strict` mode and normalizes explicitly in `Preview`.
   - Re-parses every exported XER byte stream via M7.5 `parse_xer_bytes`, audits via `audit_xer_document`, maps back via `map_xer_to_schedule_model`, and verifies round-trip equivalence via `compare_xer_round_trip`.
4. **Native Oracle Primavera P6 PMXML Exporter & `quick-xml` Validator** (`pmxml_export.rs`):
   - Generates version-namespaced `<APIBusinessObjects>` XML via `quick-xml` (never Microsoft Project XML).
   - Rejects `ScheduleDateTime::Date` without fabricating `00:00:00`, rejects disallowed XML 1.0 control bytes, and runs streaming `quick-xml` well-formedness, namespace, unique `ObjectId`, ISO 8601 `xsd:dateTime`, and foreign-key checks.
5. **Non-Destructive Atomic Filesystem Writer** (`export_fs.rs`):
   - `write_export_artifact_atomic` blocks `..` traversal, protects source/template paths, blocks implicit overwrite, writes sibling temp file + atomic rename, and verifies post-write SHA-256.
6. **Documentation**:
   - [CEMP Primavera XER Export Adapter Architecture](../architecture/cemp-primavera-xer-export-adapter.md)
   - [CEMP Primavera PMXML Export Adapter Architecture](../architecture/cemp-primavera-pmxml-export-adapter.md)
   - [CEMP Primavera P6 Cross-Format Export Mapping Specification](../architecture/cemp-primavera-export-mapping.md)

---

## 2. Quality Gates & Measured Offline Evidence

All checks ran locally on `main` after final edits (no `git push`, no GitHub Actions CI triggered):

- `cargo fmt --all -- --check`: passed.
- `cargo check --workspace --all-targets`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo test --workspace --all-targets`: passed (`cemp-primavera`: 19 tests across `xer_parser_and_encoding_tests`, `xer_mapping_and_audit_tests`, `xer_scale_performance_tests`, `xer_export_tests`, `pmxml_export_and_cross_format_tests`, `export_scale_performance_tests`).
- `cargo test --workspace --release`: passed.
- `git diff --check`: passed (zero whitespace/conflict errors).
- **Measured Synthetic Scale Timings (`export_scale_performance_tests`):**
  - **Debug (`--all-targets`):**
    - `n = 100`: XER `31.36 ms` (`14,923` bytes) | PMXML `20.07 ms` (`111,029` bytes)
    - `n = 1,000`: XER `283.63 ms` (`138,682` bytes) | PMXML `172.20 ms` (`1,092,650` bytes)
    - `n = 5,000`: XER `1618.26 ms` (`715,657` bytes) | PMXML `1121.98 ms` (`5,482,345` bytes)
  - **Release (`--release`):**
    - `n = 100`: XER `6.63 ms` (`14,923` bytes) | PMXML `2.51 ms` (`111,029` bytes)
    - `n = 1,000`: XER `58.59 ms` (`138,682` bytes) | PMXML `24.05 ms` (`1,092,650` bytes)
    - `n = 5,000`: XER `369.77 ms` (`715,657` bytes) | PMXML `151.15 ms` (`5,482,345` bytes)

---

## 3. Known Limitations & Unverified Boundaries

- **Live Primavera P6 Import NOT Verified Offline:** Oracle Primavera P6 desktop/EPPM software, genuine P6 XER templates, proprietary P6 XER trailer/checksum rules, and Oracle's copyrighted P6 PMXML `.xsd` schema files are **not** present in this offline environment. Consequently, `ExportArtifactCertification::ImportReady` remains blocked offline (`XER_CHECKSUM_UNVERIFIED_OFFLINE`, `PMXML_XSD_SCHEMA_NOT_AVAILABLE`), and all verified artifacts carry `StructurallyVerifiedSyntheticOnly` or `PreviewDiagnosticOnly`. Real P6 import and re-export comparison belong to `M7.8`.
- **Deferred Scope:** MCP tool wiring belongs to `M7.7`. Direct P6 COM/REST execution belongs to `M7.8`. Secondary CEMP entities (`CostAccount`, `ExchangeRateRecord`) remain explicitly blocked/reported rather than mapped into proprietary P6 enterprise tables in M7.6.
