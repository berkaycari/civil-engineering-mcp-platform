# Milestone M6.7.5 Acceptance Record — Full DASK-to-ExtendedStructuralModel Mapping

- **Milestone:** `M6.7.5` (DASK Maket End-to-End Dynamic Workflow — Phase 5)
- **Status:** Accepted
- **Date:** 2026-11-14
- **Branch:** `main`
- **Architecture Rule Verification:** `cemp-units`, `cemp-structural`, `cemp-adapter-api`, and `cemp-project` retain zero dependency on `cemp-dask`.

## 1. Scope Implemented

1. **Deterministic & Reversible Extended Entity Registry (`crates/cemp-dask/src/id_map.rs`)**
   - Appended additive `DaskEntityKind` buckets (`OrthotropicMaterial`, `SurfaceThickness`, `StructuralSurface`, `SurfaceOpening`, `NodalSupport`, `LineSupport`, `SemiRigidJoint`, `NodalMass`, `LoadCase`, `LoadCombination`, `LoadToMassConversion`, `DampingDefinition`, `ModalAnalysisSetting`, `Accelerogram`, `TimeHistoryAnalysisSetting`, `TimeHistoryCase`) plus `DaskEntityIdMap::with_additional_buckets`.
   - M6.7.1 entity IDs (`Node`, `RodPart`, `StructuralLine`, `StructuralMember`, `Section`, `Material`, etc.) remain bit-for-bit identical while all M6.7.5 extended/dynamic entities gain collision-free `dask_id <-> cemp_id` reversibility.

2. **Full `DaskIntermediateModel` -> `ExtendedStructuralModel` Mapping (`crates/cemp-dask/src/extended_mapping.rs`)**
   - **Orthotropic Balsa/Timber Constitutive Mapping:** Maps material entries into positive-definite `StructuralOrthotropicMaterial` (`E1`, `E2`, `E3`, `G12`, `G13`, `G23`, `nu12`, `nu13`, `nu23`, density, grain orientation) with honest provenance (`Measured` only when supplied in `DaskExtendedConversionOptions`, otherwise explicitly `Unknown` so missing lab coupon data never silently passes Level 7 `EngineeringChecked`).
   - **2D Planar Surfaces & Openings:** Maps DASK wall panels (`ShearWall`/`WallPanel`), gusset plates (`GussetPlate`), and floor plates (`FloorPlate`/`RoofSlab`) into `StructuralSurfaceThickness` (`MaterialReference::Orthotropic`) and `StructuralSurface` using explicit grain directions, local axes, and planarity verification (`1.0e-3 m`). Coplanar cutout polygons map into `StructuralSurfaceOpening`, whereas 2-point vertical wall door/clearance lines above floor plates remain preserved as architectural clearance metadata without violating parent slab coplanarity.
   - **Boundary Supports & Semi-Rigid Joints:** Generates shaking-table `StructuralNodalSupport` at base elevation, `StructuralLineSupport` on base perimeter lines, and `StructuralSemiRigidJoint` entries across incident `(node_id, member_ids, surface_ids)` using `ConnectionModelKind::SemiRigid` (avoiding unsupported `NonlinearSpring`) and explicit provenance for `WallAssembly` splices (`continuityBasis`, `jointApproval`).
   - **Exact Mass Conservation & Unit-Safe Dynamic Definitions (`g -> kg` vs `g -> m/s²`):** Distributes component, panel, floor, joint adhesive, and hardware masses onto tributary `StructuralNodalMass` entries with verified residual `< 1e-12 kg`, builds `G_SELF` (`StructuralLoadCase` + `LoadToMassConversion`), Rayleigh/modal damping (`2%`), Lanczos `StructuralModalAnalysisSettings`, Newmark-Beta direct integration settings, and `KYH1`/`KYH2` `AccelerationTimeHistory` excitations converted cleanly from `g₀` to `m/s²` (`STANDARD_GRAVITY_M_S2`).
   - All mapped models undergo `ExtendedStructuralModel::validate()`.

## 2. Verification Evidence

- **Crate tests & clippy:**
  - `cargo test -p cemp-dask --all-targets`: 10/10 tests pass (`6` in `dask_converter_tests.rs` + `4` in `full_model_mapping_tests.rs`), including real read-only verification against `PANEL-SIM_Model.json`, `Ikili_Yarik_R02_Model.json`, and `Orgu_Avlu_R04_Model.json` (`16` wall panels + `56` gussets + `44` floor plates = `116` validated 2D surfaces, `52` base nodes, zero fabricated `Measured` provenance).
  - `cargo clippy -p cemp-dask --all-targets -- -D warnings`: clean.

## 3. Known Limitations / Boundaries

- Raw DASK `engineering-v1` files in the DASK workspace currently omit experimental balsa orthotropic moduli, tested joint stiffnesses, floor slab thickness values, and `KYH1`/`KYH2` time-series files; until those inputs are supplied via `DaskExtendedConversionOptions` or lab files, M6.7.5 honestly assigns `Unknown`/`Assumed` provenance and blocks premature `EngineeringChecked` promotion (enforced in M6.7.6).
- Architectural 2-point floor clearance checks (`a`, `b`, `heightMm`) represent vertical wall doorway envelopes above horizontal floor slabs rather than planar slab holes unless explicit 4-vertex coplanar polygons are supplied via `options.coplanar_opening_polygons`.
