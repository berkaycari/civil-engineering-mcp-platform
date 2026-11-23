# Milestone M6.7.6 Acceptance Record — End-to-End DASK Verification, Dynamic EngineeringChecked & Cross-Artifact Provenance

- **Milestone:** `M6.7.6` (DASK Maket End-to-End Dynamic Workflow — Phase 6)
- **Status:** Accepted
- **Date:** 2026-11-14
- **Branch:** `main`
- **Architecture Rule Verification:** `cemp-units`, `cemp-structural`, `cemp-adapter-api`, and `cemp-project` retain zero dependency on `cemp-dask`.

## 1. Scope Implemented

1. **Extended & Dynamic MCP Verification (`apps/cemp-mcp`)**
   - Upgraded `StructuralVerifyParams` and `run_structural_verification_workflow` (`apps/cemp-mcp/src/workflows/verification.rs`, `apps/cemp-mcp/src/lib.rs`) to accept optional `extended_model` / `extended_model_file` and `dynamic_result_bundle` / `dynamic_result_bundle_file`.
   - Routes cleanly across `verify_structural_engineering` (`CHK-01`..`CHK-12`), `verify_extended_structural_engineering` (`CHK-01`..`CHK-14`), and `verify_dynamic_structural_engineering` (`CHK-01`..`CHK-15`) without relaxing static Level 7 (`EngineeringChecked`) gates.
   - Extended `check_previous_freshness` to verify extended model SHA-256 digests and `CHK-15` dynamic result bundle SHA-256 digests across revisions.
   - Added MCP integration coverage (`test_mcp_cemp_structural_verify_extended_and_dynamic_checks` in `apps/cemp-mcp/tests/structural_verification_test.rs`) confirming both deterministic Level 7 `Promoted` pass (`CHK-01`..`CHK-15`) and fail-closed `CHK-15` rejection when modal cumulative participating mass is below 90%.

2. **Cross-Artifact Provenance Chain (`crates/cemp-dask/src/provenance_chain.rs`)**
   - Implemented `verify_dask_extended_workflow`, `verify_and_register_dask_workflow_artifacts`, and `verify_dask_cross_artifact_provenance` (`DaskWorkflowArtifactPaths`, `DaskCrossArtifactProvenanceBundle`, `DaskCrossArtifactVerificationReport`).
   - Binds raw DASK `engineering-v1` source JSON, mapped `ExtendedStructuralModel`, reversible `DaskEntityIdMap`, Excel quantity schedules (`.xlsx`), AutoCAD drawings (`.dxf`/`.dwg`), RFEM static `StructuralResultBundle`, RFEM dynamic `StructuralDynamicResultBundle`, `StructuralVerificationReport`, and `ArtifactManifest` under a single `project.id`, `project.revision`, and SHA-256 verification chain.
   - Populates `MaterialConstitutiveModel::Orthotropic` onto DASK base materials matched via `DaskEntityIdMap` (`OrthotropicMaterial` ID lookup) and populates base material `shear_modulus`, `yield_strength`, Timoshenko effective shear areas (`5/6 * A`), and `SA1_GEOMETRICALLY_LINEAR` static analysis settings in `crates/cemp-dask/src/extended_mapping.rs`.

3. **Canonical Hash Round-Trip Determinism (`crates/cemp-structural`)**
   - Hardened canonical SHA-256 computation on `ExtendedStructuralModel::canonical_sha256`, `StructuralResultBundle::canonical_sha256`, and `StructuralDynamicResultBundle::compute_canonical_sha256` with single-pass JSON round-trip normalization (while preserving identical `StructuralModel::canonical_sha256` delegation when `ExtendedStructuralModel::is_pure_base_1d()` is true) so in-memory hashes match disk-deserialized hashes identically.

## 2. Verification Evidence

- **Rust Format, Check & Clippy:**
  - `cargo fmt --check`: passed cleanly (exit 0).
  - `cargo check --workspace --all-targets`: passed cleanly (exit 0).
  - `cargo clippy --workspace --all-targets -- -D warnings`: passed with 0 warnings (exit 0).
- **Rust Test Suites:**
  - `cargo test --workspace --all-targets`: **332 passed, 0 failed, 0 ignored**.
  - `cargo test --workspace --release --target-dir target/m6.7-release`: **333 passed, 0 failed, 0 ignored** (including 1 doctest in `cemp-units`).
  - Highlights in `crates/cemp-dask/tests/verification_e2e_workflow_tests.rs` (4/4 passing):
    - Calibrated synthetic DASK 1.3.0 workflow promotes to Level 7 (`GateStatus::Promoted`, `VerificationLevel::EngineeringChecked`, `CHK-01`..`CHK-15` passing) and passes all 8 cross-artifact provenance checks (`dask_source_sha256_verified`, `extended_model_canonical_sha256_verified`, `entity_id_map_canonical_sha256_verified`, `excel_schedule_sha256_verified`, `autocad_drawing_sha256_verified`, `rfem_static_results_verified`, `rfem_dynamic_results_verified`, `verification_report_verified`).
    - Default/uncalibrated DASK model strictly blocks Level 7 (`GateStatus::Blocked`, zero false promotion).
    - Byte-level tampering in Excel `.xlsx` or AutoCAD `.dxf` and project revision bumps fail closed in `verify_dask_cross_artifact_provenance`.
    - Read-only verification against real DASK `02_Gelistirme/12_Orgu_Avlu/R04/Orgu_Avlu_R04_Model.json` (`2758` nodes, `1067` members, `8` wall assemblies) strictly blocks premature Level 7 promotion (`critical_unknown_count >= 1`, `CHK-15` blocked, unsupported findings surfaced) without mutating any DASK workspace file.
- **Python RFEM Worker Offline Tests:**
  - `python -m unittest discover -s workers/rfem-python/tests -p "test_worker.py" -v`: **60 passed, 0 failed**.
- **C# AutoCAD Solution:**
  - `dotnet build workers/autocad-dotnet/Cemp.AutoCad.sln -c Release -m:1 --disable-build-servers`: **0 warnings, 0 errors**.
  - `Cemp.AutoCad.Tests.exe`: **18/18 suites passed**.
- **Git Diff Check:**
  - `git diff --check`: passed (exit 0).

## 3. Known Limitations / Boundaries

- Live RFEM 6.16 solver execution for Modal and Time-History analyses depends on an active host RFEM session, explicit operator approval, and an available RFEM Dynamic Add-on license (`ERR_DYNAMIC_ADDON_UNAVAILABLE` guard returns fail-closed without falling back to fake solvers).
- Promoting the actual competition R04 model (`Orgu_Avlu_R04_Model.json`) to `VerificationLevel::EngineeringChecked` still requires supplying experimental balsa coupon properties, measured joint rotational stiffnesses, coplanar opening polygons for architectural cutouts, solved RFEM static/dynamic result bundles, and human engineering sign-off on `WallAssembly` splices.
- **Cross-Artifact SHA-256 Chain Scope:** The Excel (`.xlsx`) and AutoCAD (`.dxf`/`.dwg`) SHA-256 verification in `DaskCrossArtifactProvenanceBundle` proves **file/artifact integrity, existence, and `project_id` / `project_revision` manifest binding**; it does **not** by itself guarantee semantic engineering equivalence across Excel schedules, AutoCAD geometry, and RFEM structural elements (semantic cross-discipline checking remains an explicit engineering review / workflow check).
