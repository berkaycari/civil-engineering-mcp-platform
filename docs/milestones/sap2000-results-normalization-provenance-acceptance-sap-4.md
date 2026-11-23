# Milestone SAP-4 Acceptance Record — Result Extraction, SI Normalization & Immutable Provenance

- **Milestone:** `SAP-4` (from [sap2000-integration-roadmap.md](../architecture/sap2000-integration-roadmap.md))
- **Status:** `IMPLEMENTED_AND_VERIFIED`
- **Date:** 2026-11-22
- **Branch:** `main`
- **Parent Commit:** `ab9369d7f0e0d29d2094dfdc51a9daf290d18b23` (`SAP-3`)

---

## 1. Scope & Implemented Deliverables

1. **C# OAPI + `DatabaseTables` Result Extractor (`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ResultsExtractor.cs`):**
   - Refuses extraction when `GetModelIsLocked() == false` (`SAP2000_MODEL_UNLOCKED`) or when `expected_sdb_sha256` drifts (`SAP2000_STALE_RESULT`).
   - Enforces strict `Results.Setup` reset per extraction (`DeselectAllCasesAndCombosForOutput`, `SetOptionMultiValuedCombo(2)`, `SetOptionModeShape(1, 0, true)`, `SetCaseSelectedForOutput`, `SetComboSelectedForOutput`).
   - Extracts `JointDispl`, `JointReact`, `BaseReact`, `FrameForce`, `AreaForceShell`, `ModalPeriod`, `ModalParticipatingMassRatios`, and `ModeShape`, validating array lengths and rejecting non-finite (`NaN`/`Infinity`) values.
   - Cross-checks `JointDispl` against `DatabaseTables.GetTableForDisplayArray("Joint Displacements", ...)` (`max_abs_diff`).

2. **SI Normalization & Bundle Construction (`crates/cemp-structural/src/sap2000_extensions.rs`, `lib.rs`):**
   - Implemented `map_sap2000_results_to_bundles(...)` supporting all 16 CSI `eUnits` presets, `RawResultUnitMetadata` capture, `SupportReactionConvention::ReactionOnStructure` tagging, and validated `StructuralResultBundle::build_si` + optional `StructuralDynamicResultBundle::build_si` (modal).

3. **MCP Workflows, Catalog & Provenance Sealing (`apps/cemp-mcp/src/{workers,workflows}/sap2000.rs`, `lib.rs`, `catalog.rs`):**
   - Added `cemp_sap2000_results_preview` (`ReadOnly`), upgraded `cemp_sap2000_results_extract`, and added `cemp_sap2000_analysis_provenance`.
   - `cemp_sap2000_analysis_provenance` verifies `result_bundle_sha256` on disk, builds a `cemp.analysis.provenance.v2` `AnalysisProvenanceRecord` (`solver_name: "CSI SAP2000"`), validates `result_units`, computes `record_sha256`, and atomically registers both artifact and provenance record in `manifest.json`.
   - Total MCP catalog tools: `82`.

---

## 2. Verification & Runtime Evidence

### Automated Workspace Gates
- `cargo fmt --check`, `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`: Passed.
- `cargo test --workspace --all-targets` & `cargo test --workspace --release --target-dir target/release-verify`: Passed (including `sap2000_results_map_to_validated_static_and_modal_si_bundles` in `cemp-structural` and `sap2000_contract_test` mock bundle checks).
- `dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release` & `Cemp.Sap2000.Tests`: Passed (`10/10` tests, `0` warnings, `0` errors).
- `git diff --check`: Passed.

### Live OAPI Verification (`sap4_live_results_extract_si_crosscheck_and_provenance_seal`)
Executed on isolated scratch copy of `D:\Verification\Analysis Examples\Example 1-001.sdb` (`SAP2000 26.2.0.3006`, `OAPI 2.006`):
- Live solve (`load_cases=["1"]`) -> `cemp_sap2000_results_preview` (`is_locked: true`, `preview_only: true`).
- Stale `.sdb` SHA-256 rejected (`SAP2000_STALE_RESULT`).
- Live extraction produced validated `StructuralResultBundle` (`nodal_displacement_count: 4`, `support_reaction_count: 2`, `member_internal_force_count: 20`, `max_abs_displacement_magnitude_m: 0.005441`, `max_abs_moment_y_nm: 120554.74`, `max_abs_support_reaction_z_n: 89179.96`).
- `DatabaseTables` `"Joint Displacements"` cross-check: `max_abs_diff = 0.0` (`matches_within_tolerance: true`).
- `AnalysisProvenanceRecord` (`v2`, `record_sha256: 65c52b2d...`) registered in `manifest.json` and verified by `ProjectManifest::verify_all()`.
- User's pre-existing `SAP2000.exe` (`PID 29480`) remained untouched.
