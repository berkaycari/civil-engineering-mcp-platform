# DASK–CEMP Engineering Readiness Acceptance & Gate Report (Workstream D)

- **Audit Date:** `2026-11-22`
- **Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
- **Primary Audited Model:** `Orgu_Avlu_R05_ExtendedModel.json` (`11-orgu_avlu-N20-RELOCATED-CORES-nominal-unanalysed`, Canonical SHA-256 `0c419d4ac449bb5c860cb9761be5c4b920589b8adc7d12188af03c6c122970ed`)
- **Read-Only Source Integrity:** All files under `C:\Users\Berkay\Desktop\dask yarışma` remained untouched and SHA-256 identical before and after every offline and live check.
- **Final Engineering Acceptance Verdict (`Orgu_Avlu_R05`):** **`BLOCKED` (`overall_engineering_checked = false`, `Level 7 EngineeringChecked` NOT granted)**

## Reusable CEMP conversion updates (2026-11-23)

These rules run through the regular DASK extended-model converter. The R05 audit below records the historical export and its existing verdict.

- Architectural floor contours stay in the intermediate model. A project that actually models slabs may opt in with an explicit `floor_plate_thickness_m` and provenance. Contour-only nodes and contour mass are excluded from the default FE model.
- A source joint can declare `rigidNodePairs` using coincident nodes of its listed physical parts. The FE node aliases are deterministic and the source IDs remain in the intermediate model and conversion records. A verified eccentric connection may declare `rigidOffsetNodePairs` instead. SAP2000 builds and reads back six-degree-of-freedom Body constraints. The RFEM workflow rejects a model carrying these groups until RFEM support is implemented. Unresolved contacts carry unknown provenance. An explicit calibrated stiffness override remains a separate representation.
- A rod can declare `analysisStationNodeIds` for existing nodes on its open centerline. The converter splits the member at each station and distributes the single physical part mass by segment length. Shell connections require explicit boundary nodes covering the attached edge. Automatic shell remeshing and inference of joint pairs from cut faces remain pending.
- Map each assembled hardware mass for the active configuration by hardware ID and provenance. `massAttachmentFractions` specifies analysis node IDs and positive fractions that sum to one and reproduce the package center to within 1 micrometre in each Cartesian coordinate. Supply separate conversion options for different physical test configurations. The specification's nominal roof package is 1.10 kg per instrumented roof. An R05 configuration with 12 nominal 0.80 kg weight sets has approximately 11.80 kg of added test hardware. Use measured values when available.
- The preliminary balsa density is 160 kg/m³ with estimated provenance. SAP2000 uses the DASK nodal inventory for inertia and reads back the zero element-mass modifiers while keeping element weight. The self-weight load case is excluded from the same mass source. SAP readback also verifies frame releases and oriented shell axes. The existing constitutive gate still checks isotropic G consistency.
- Converted KYH1/KYH2 cases use the horizontal bridge direction where the declared bridge geometry establishes it. An explicit mismatched direction is rejected. R05 uses GlobalX. KYH3 ingestion and verified competition waveforms remain pending.

Offline evidence covers source ID preservation, coincident contact merging, eccentric group mapping, rod station splitting and mass conservation, hardware attachment validation, KYH direction rejection, and simulated SAP2000 readback defects. The .NET worker compiled and its 13-test harness passed. The live SAP2000 smoke and the existing connected-model smoke both returned a null-reference operation error, leaving live modifier and constraint verification pending. The new scope does not close any competition gate.

---

## 1. Separation of Verification Layers (`Orgu_Avlu_R05` vs Connected Calibration Scratch Test)

| Verification Layer | Connected Orthotropic Balsa Scratch Test (`Stage 4`) | Current Uncoupled `Orgu_Avlu_R05` (`Stage 4` Live Diagnostic) |
|---|---|---|
| **1. Software Execution** | `Verified` (`Cemp.Sap2000.Worker.exe` + SAP2000 v26.2.0.3006 solved `MODAL`, `ModHistLinear`, `DirHistLinear`) | `Verified` (worker executed isolated build & `MODAL-DASK-EIGEN` without crashing) |
| **2. Model Consistency (Readback)** | `Verified` (`0.000e0 m` coord drift; restraints, masses, frames, areas, `MSSSRC1`, and all `9` ortho constants matched `readback_hash = 803bf444...f0a8`) | **`Failed`** (`frame '2' connectivity mismatch (expected (11, 12), readback (10, 12))` — SAP2000 snapped coincident endpoint `11 -> 10`) |
| **3. Input Data Validity (Gates A–C)** | **`Blocked`** (`SyntheticTest` waveform; assumed properties for test) | **`Blocked`** (`Gate A`, `Gate B`, and `Gate C` all `Blocked`) |
| **4. Numerical Verification (Gate D)** | **`Pass`** (`f1 = 1.3566 Hz > 0`; `TH-MOD-X` `max_ux = 0.022982 m`, `max_ax = 3.8534 m/s²`; `TH-DIR-X` `max_ux = 0.023661 m`, `max_ax = 4.0727 m/s²`; provenance sealed) | **`Fail`** (`f1 = -0.003637258 Hz` unconstrained rigid-body mechanism; fail-closed SI bundle rejection) |
| **5. Engineering Acceptance (Gate E / Level 7)** | **`Blocked`** (`overall_engineering_checked = false`) | **`Blocked`** (`overall_engineering_checked = false`) |

---

## 2. Explicit Gate A–E Verdicts (`Orgu_Avlu_R05`)

| Gate | Domain | Status | Exact Blocking Findings |
|---|---|---|---|
| **Gate A** | Physical Topology ([`topology-audit-report.md`](topology-audit-report.md)) | **`BLOCKED`** | `1,183` raw connected components (`777` after `0.100 mm` coincidence merge); `1,139` floating raw components (`64` carrying nodal mass); `530` confirmed defects + `44` potential defects (`456` duplicate `0.000 mm` pairs, `3,406` pairs in `(0.1 mm, 15 mm]`, `44` floating architectural `floorPlates`, `72` surfaces needing `explicit_x_axis` angle translation, `2,146` unmapped `other` joints). Unsuitable for Linear Static, Modal, TH, and RS. |
| **Gate B** | Material Calibration ([`material-calibration-report.md`](material-calibration-report.md)) | **`BLOCKED`** | `20` unmeasured material/thickness entries (`Unknown`/`Assumed`); critical `MAT-ISO-G-MISMATCH-1` (`balsa` `G = 180 MPa` deviates `85.38%` from `E/(2*(1+nu)) = 1.231 GPa` while SAP2000 `SetMPIsotropic` ignores `G`); `150` vs `160 kg/m³` density discrepancy; `0` lab coupon tests in `Fiziksel_Olcum_Kayitlari.json`; `16` competition ballast hardware items omitted from nodal masses (`0.1952 kg` vs `~3.5+ kg`). |
| **Gate C** | Real KYH Records ([`earthquake-record-validation-report.md`](earthquake-record-validation-report.md)) | **`BLOCKED`** | Zero official DASK `KYH1`/`KYH2`/`KYH3` records on disk; R05 carries two identical `1.0 s` `Unknown` placeholders (`waveform_sha256 = 2c7908452748...`) vs `0.005 s` TH settings; `TH-KYH2` applies shaking along `GlobalY` instead of Spec §6.3 bridge-parallel `GlobalX`. |
| **Gate D** | Solver & Numerical Verification | **`FAIL`** (R05) / **`PASS`** (Connected Test) | R05 failed readback (`frame '2'` snapped `11 -> 10`) and solved to negative mechanism mode `f1 = -0.003637258 Hz`. Connected scratch balsa tower passed closed-loop readback + `ModHistLinear`/`DirHistLinear` + provenance seal. |
| **Gate E** | Final `EngineeringChecked` | **`BLOCKED`** | Cannot promote while Gates A, B, C, or D are not `PASS`, even if `HumanEngineeringReview { approved: true }` is supplied (`CHK-11` & Gate E reject forged/premature approval). |

---

## 3. Platform Engineering Hardening Implemented (Stages 2–4)

1. **Non-Mutating Physical Topology, Material, Earthquake & Gate Auditors (`cemp-structural`, `cemp-dask`):**
   - [`crates/cemp-structural/src/engineering_readiness.rs`](../../../crates/cemp-structural/src/engineering_readiness.rs): Deterministic O(N) spatial-grid gap scanner, tolerance sensitivity sweep (`0.001 mm` to `15 mm`), SAP2000 default area local-1/explicit-X rotation solver (`sap2000_area_rotation_from_explicit_x`), isotropic `G` / orthotropic substitution checks, synthetic vs official accelerogram classifier, and Gate A–E evaluator.
   - [`crates/cemp-dask/src/readiness.rs`](../../../crates/cemp-dask/src/readiness.rs): Cross-audits `DaskModel` (`2,258` joints, `44` `floorPlates`, `geometryDetails.hardware`, `KP*` bridge §6.3 shake-table axis inference) with `ExtendedStructuralModel` and read-only SHA-256 verification.
2. **Fail-Closed Constitutive, Orientation, Mass Source & Provenance Enforcement:**
   - [`crates/cemp-structural/src/sap2000_extensions.rs`](../../../crates/cemp-structural/src/sap2000_extensions.rs): Maps snapshot `j.mass` to `StructuralNodalMass`; fails closed if `e3`/`g13`/`g23`/`nu13`/`nu23` is missing (zero silent substitution); drops fake `1e-5` `alpha_ortho`; computes true `local_axis_angle_deg` from `explicit_x_axis`; rejects oblique `ArbitraryVector`; validates TH samples; sets CSI-coupled `mass_from_elements = true, mass_from_masses = true`.
   - [`crates/cemp-structural/src/verification.rs`](../../../crates/cemp-structural/src/verification.rs): Hardens `CHK-11-INPUT-PROVENANCE` so empty `context.provenance_records` never defaults an unmeasured `ExtendedStructuralModel` to `Measured`.
   - [`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ModelBuilder.cs`](../../../workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ModelBuilder.cs): `ValidateBuildSpec` rejects incomplete iso/ortho materials, decoupled `(MassFromElements=false, MassFromMasses=true)` mass sources (discovered empirically via live OAPI probe), and invalid TH inputs before touching SAP2000 COM, plus post-`SetMassSource` `GetMassSource` readback verification.
   - [`apps/cemp-mcp/src/workflows/sap2000.rs`](../../../apps/cemp-mcp/src/workflows/sap2000.rs): Expanded `verify_sap2000_model_readback_against_spec` checking joint restraints, translational masses, frame endpoints & sections, area vertices & sections, `mass_sources`, and all 9 independent orthotropic constants.

---

## 4. Actionable Checklist Required from the DASK Team to Unblock Gates

1. **Physical Topology (`Gate A`):** Confirm CAD face-trim vs centerline rule and provide measured translational/rotational glue joint spring constants for `panel-edge`, `column-splice`, `bridge-end`, and `other` contacts (`2,258` joints); confirm `44` `floorPlates` are architectural checks rather than structural shells (or provide exact slab thickness/material/connections).
2. **Physical Material & Mass (`Gate B`):** Populate `Fiziksel_Olcum_Kayitlari.json` / `Gercek_Deney_Sablonu.csv` with weighed balsa sticks/sheets (`rho`) and mechanical coupon tests (`E`, `G`, `E1..nu23`, strengths); clarify stick torsional/shear modulus (`180 MPa` vs isotropic `1.231 GPa`); assign explicit measured lumped masses for roof metal/ply plates, weight rods, and accelerometer L-plate.
3. **Earthquake Inputs (`Gate C`):** Download and place official DASK `KYH2`/`KYH3` records (and final Day-1 `KYH1`) with documented source URL, SHA-256, component orientation, unit tag, `dt`, baseline/filter history; confirm `TH-KYH2` excitation axis aligns with `GlobalX` per Spec §6.3 unless an orthogonal test is explicitly intended.
4. **Human Engineering Sign-off (`Gate E`):** After Gates A–D pass on the calibrated model and verified live analysis outputs, attach signed `HumanEngineeringReview` bound to final `model_sha256` and `result_bundle_sha256`.
