# M6.7.6.1 — Engineering Provenance Hardening Acceptance Record

**Status:** ACCEPTED  
**Date:** 2026-11-14  
**Baseline:** `aceb3941f061264c74cb2126252480b59c95a603` (`M6.7.6`)

## 1. Engineering Safety Hardening Summary

1. **Per-Property Orthotropic & Thickness Provenance (`cemp-structural`):**
   - Added `OrthotropicPropertyProvenance` (`e1`, `e2`, `e3`, `g12`, `g13`, `g23`, `nu12`, `nu13`, `nu23`, `density`, `parallel_strength`, `perpendicular_strength`, `shear_strength`) on `StructuralOrthotropicMaterial` and `MaterialConstitutiveModel::Orthotropic`, plus `provenance: Option<InputProvenanceStatus>` on `StructuralSurfaceThickness`.
   - `CHK-03-MATERIAL-COMPLETENESS` and `CHK-13-ORTHOTROPIC-AND-SURFACE-COMPLETENESS` reject/block any model where a blanket `Measured` tag coexists with omitted properties or non-`Measured` property-level statuses.
2. **Elimination of Silent Defaults (`cemp-dask`):**
   - Removed silent fallbacks in `crates/cemp-dask/src/provenance_chain.rs` (`E3 = E2`, `nu13 = nu12`, `nu23 = 0.24`, `G13 = G12`, `G23 = 0.25 * G12`) and `crates/cemp-dask/src/extended_mapping.rs` (`16 MPa` default `yield_strength`).
   - `build_orthotropic_material` forces omitted optional fields to `InputProvenanceStatus::Unknown` and derives the aggregate material status via `worst_status()`.
   - Individual `PropertyProvenanceRecord` entries are emitted for all 13 orthotropic properties, joint rotational/axial stiffnesses, damping ratio, floor thickness, and nodal mass properties.
3. **KYH1 / KYH2 Accelerogram Source Classification (`cemp-structural`, `cemp-dask`, `workers/rfem-python`):**
   - Added `AccelerogramSourceKind` (`OfficialRecord`, `Measured`, `SyntheticTest`, `Assumed`, `Unknown`) on `AccelerationTimeHistory` and `DaskAccelerogramInput`.
   - `CHK-15-DYNAMIC-MODEL-AND-RESULTS` blocks Level 7 promotion for `SyntheticTest`, `Assumed`, or `Unknown` accelerograms even if `provenance` is set to `Measured`.
   - `workers/rfem-python/client.py` (`_validate_structural_plan`) rejects `synthetic_test`, `assumed`, `unknown`, `provenance=unknown`, and `UNMEASURED_PLACEHOLDER` accelerograms with `ERR_UNVERIFIED_ACCELEROGRAM` before live RFEM execution.
4. **Quota Guardrail & Cross-Artifact Chain Scope:**
   - Tightened `max_core_budget` in `workers/rfem-python/client.py` for extended/dynamic plans from `35` to `28` (`3 + 25` categories = exact worst-case bound), explicitly documented as CEMP's per-operation guardrail (distinct from Dlubal's monthly subscription quota: Free 500 / Basic 3,000 / Pro 10,000 / Premium 25,000).
   - Documented in `M6.7.6` and `M6.7.6.1` that Excel/AutoCAD SHA-256 verification proves file integrity and `project_id`/`project_revision` manifest binding, not standalone semantic equivalence across disciplines.

## 2. Verification & Quality Gates

- `cargo fmt --check`: passed (`exit 0`).
- `cargo check --workspace --all-targets`: passed (`exit 0`).
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (`0` warnings).
- `cargo test --workspace --all-targets`: all workspace unit and integration tests passed (including `test_m6761_engineering_provenance_hardening_negative_and_positive_gates` and read-only `Orgu_Avlu_R04_Model.json` Level 7 block verification).
- `cargo test --workspace --release`: passed.
- `python -m unittest discover -s workers/rfem-python/tests -p "test_worker.py" -v`: **61 passed, 0 failed**.
- `dotnet build workers/autocad-dotnet/Cemp.AutoCad.sln -c Release -m:1 --disable-build-servers` & `Cemp.AutoCad.Tests.exe`: **0 warnings, 0 errors, 18/18 suites passed**.
- `git diff --check`: passed (`exit 0`).

## 3. Known Limitations

- Real `Orgu_Avlu_R04_Model.json` remains strictly blocked from Level 7 `EngineeringChecked` until laboratory balsa coupon data, measured joint stiffnesses, coplanar opening polygons, verified official KYH1/KYH2 records, RFEM static/dynamic result bundles, and human engineering sign-off are supplied.
- Live RFEM 6.16 solver execution for Modal and Time-History remains gated on host RFEM availability and Dynamic Add-on licensing.
