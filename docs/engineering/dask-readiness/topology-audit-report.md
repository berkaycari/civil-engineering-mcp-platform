# DASK `Orgu_Avlu_R05` Physical Model Topology Audit Report (Workstream A)

- **Model Audited:** `11-orgu_avlu-N20-RELOCATED-CORES-nominal-unanalysed`
- **Source Extended Model:** `Orgu_Avlu_R05_ExtendedModel.json` (SHA-256 `45d09c6ef00ac8d79d57c185e3c9937bd88632e9d57c8195f6f25ecca2b306397`, read-only)
- **Source Fabrication Model:** `Orgu_Avlu_R05_Model.json` (SHA-256 `9b2ef22df7aac8ffe4597cd01ed5911f5cfdb0ce572bed96532a1ab9d9e90ec4`, read-only)
- **Canonical Extended Model SHA-256:** `0c419d4ac449bb5c860cb9761be5c4b920589b8adc7d12188af03c6c122970ed`
- **Machine-Readable Artifact:** [`topology-audit-report.json`](topology-audit-report.json)
- **Gate A Verdict:** **`BLOCKED`**

---

## 1. Model Inventory & Raw Connectivity Graph Summary

Audit executed non-destructively via `cemp_dask::audit_dask_engineering_readiness` (`cemp_structural::audit_physical_topology`):

| Metric | Observed Count | Source / Engineering Meaning |
|---|---:|---|
| Nodes | `2,758` | All nodes referenced across sticks, panels, and floor plates (`0` isolated orphan nodes) |
| Frame Lines / Members | `1,067` | `927` beams (incl. `59` bridge parts + `868` story beams), `84` trusses/braces, `56` columns |
| 2D Surfaces | `116` | `16` wall panels, `56` gusset plates, `44` architectural floor plates (`40` tower + `4` bridge) |
| Base Support Nodes | `52` | `StructuralNodalSupport` ID 1 at `Z = 0.000 m` (`0` line supports) |
| Source Fabrication Glued Joints | `2,258` | `2,146` `other`, `56` `panel-edge`, `28` `column-splice`, `28` `bridge-end` |
| Mapped `SemiRigidJoint` Records | `520` | Generated only where part node IDs/ends coincided; `2,146` `other` joints skipped |
| Solver Coupling Applied to `semi_rigid_joints` | `0` | `build_sap2000_model_build_spec` previously emitted no SAP2000 link/spring elements for joint coupling |
| **Raw Node-ID Connected Components** | **`1,183`** | Literally `1,067` members + `72` wall/gusset 4-node quads + `44` 8-node floor octagons |
| Supported Raw Components | `44` | Only base columns/base elements touching the `52` restrained nodes at `Z = 0.0 m` |
| Floating Raw Components | `1,139` | `1,031` isolated single members, `64` floating wall/gusset panels, `44` floating floor plates |
| Floating Mass-Bearing Components | `64` | Panel components carrying `0.1952 kg` (`288` nodal masses) without ground support path |

---

## 2. Coincidence & Near-Node Gap Sensitivity (`0 mm` to `15 mm`)

Why did historical SAP2000 diagnostics report **`777` components** while raw node-ID sharing yields **`1,183` components**? Spatial distance-band analysis confirms both exact numbers deterministically:

| Euclidean Tolerance Band | Cross-Component Node Pairs | Resulting Merged Components | Physical CAD Cause |
|---|---:|---:|---|
| `0.001 mm` (Exact Duplicate Coordinates) | `456` | **`777`** | Coincident node IDs emitted per fabrication part (`1,183` -> `777` under coordinate matching) |
| `0.100 mm` (CSI SAP2000 Default `MergeTol`) | `456` | **`777`** | Matches the exact **`777`** components observed inside SAP2000 v26! |
| `1.000 mm` | `456` | **`777`** | Pure coincident-node interface tier |
| `3.050 mm` (Half of `6×6 mm` Balsa) | `520` | `753` | Stick ends trimmed to adjacent `6 mm` stick faces (`3.0 mm` half-width offset) |
| `4.550 mm` (Member + Panel Midplane) | `1,688` | `400` | `6/2 + 3/2 = 4.5 mm` centerline-to-midplane panel/gusset contact offset |
| `6.050 mm` (`6 mm` Balsa Width) | `2,156` | `304` | Full `6.0 mm` stick clearances / parallel chords |
| `9.050 mm` (Opposite Gusset Faces) | `2,508` | `266` | Gussets attached on opposite faces of `6 mm` framing (`6 + 3 = 9.0 mm`) |
| `12.050 mm` (Corner / Diagonal Clearance) | `3,522` | `182` | Corner brace/chord clearances (`10.5–12.0 mm`) |
| `15.050 mm` (Outer Search Envelope) | `3,862` | `182` | Outer diagonal corner node spacing (`3,406` pairs in `(0.1 mm, 15 mm]`) |

### Engineering Interpretation
1. **Unmerged Coincident Nodes (`456` pairs at `0.000 mm`):** These represent identical spatial points assigned separate node IDs per fabrication part. In live SAP2000 v26 readback (`live_sap2000_orgu_avlu_r05_isolated_readback_and_modal_diagnostic`), SAP2000 internally snapped Frame `'2'` endpoint `(11, 12)` onto coincident joint `(10, 12)` without explicit user/CEMP topology control.
2. **Physical CAD Trim & Offset Gaps (`3–12 mm`, `3,406` pairs):** `Orgu_Avlu_R05_Model.json` is an **outer-face fabrication cut-list model**, NOT a centerline structural wire model. Beams are trimmed `3 mm` short of column centerlines, and walls/gussets are offset `4.5 mm` (`6/2 + 3/2`) from member centerlines.
3. **Why Automatic Node Merging / Rigid Links Are Prohibited:** Blindly merging nodes across `3–12 mm` collapses true gusset offsets and introduces spurious rigid zones; blindly adding stiff rigid links injects unverified infinite rotational/translational glue stiffness across PVA/epoxy joints, artificially raising modal frequencies and distorting seismic base shear.

---

## 3. Categorized Topology Findings & Remediation Options

| Category | Count | Key Finding IDs / Summary | Affected DOFs | Structural Significance |
|---|---:|---|---|---|
| **Confirmed Modeling Defects** | `530` | `TOP-GLOBAL-DISCONNECTED-COMPONENTS` (`1,139` floating raw / `777` merged); `TOP-FLOOR-PLATES-FLOATING-SHELLS` (`44` architectural `floorPlates` lacking thickness/material emitted as detached `3 mm` orthotropic shells); `TOP-SURF-AXIS-*` (`72` orthotropic wall/gusset surfaces whose `explicit_x_axis` required explicit local axis angle translation); `TOP-COINCIDENT-N*` (unmerged `0.000 mm` node pairs) | Full 6-DOF + Membrane/Bending | Causes negative/zero eigenvalues (`f1 < 0 Hz`), unstable equilibrium, uncoupled mass panels, and incorrect SAP2000 snapping/grain axes |
| **Potential Defects Requiring Review** | `44` (detailed + total `3,406` band pairs) | `TOP-GAP-N*` (`3–12 mm` member-to-member and panel-to-member offsets matching `2,258` fabrication glued joints) | Translational & Rotational | Requires fabrication drawing verification to separate bonded face contacts from intentional clearances, plus glue coupon stiffness calibration |
| **Intentional or Acceptable Discontinuities** | `0` (pending DASK markup) | Configurable via `TopologyAuditConfig::intentional_discontinuity_notes` once team supplies confirmed expansion/architectural clearances | — | None marked intentionally separated in current R05 file |
| **Unresolved Cases** | `0` in top 500 detailed (`>12.5 mm` pairs in full `3,862` set) | Outer corner gaps `12.5–15.0 mm` | Full 6-DOF | Must be verified against diagonal/brace shop details |

- **Zero-length members:** `0`
- **Duplicate overlapping members:** `0`
- **Release mechanisms (`member_hinges`):** `0` (though uncoupled component boundaries act as full 6-DOF mechanisms)

### Documented Remediation Options & Risks
1. **Option A — Reconstruct Verified Centerline Wire Model + Calibrated Eccentric/Semi-Rigid Connections (Recommended):**
   - *Evidence required:* Shop drawing confirmation that trimmed member ends butt tightly against adjacent column faces; coupon test values for PVA/balsa joint translational & rotational stiffness (`k_trans`, `k_rot`) and tear-out strength.
   - *Risk if done without evidence:* Overestimated joint fixity over-stiffens lateral drift and elevates higher-mode response.
2. **Option B — Exclude Non-Structural `floorPlates` Unless Physical Diaphragms Exist:**
   - *Evidence required:* Confirmation from the competition team whether `floorPlates` (`40` tower + `4` bridge, `boundaryBasis: "outer-face"`) are strictly rentable-area geometry checks (`checks: area/opening`) rather than physical balsa/cardboard slabs.
   - *Risk if omitted when physical slabs exist:* Underpredicts torsional diaphragm coupling and slab mass.

---

## 4. Analysis Suitability Matrix (`Orgu_Avlu_R05_ExtendedModel.json`)

| Analysis Method | Suitability Status | Primary Blocking Reasons |
|---|---|---|
| **Linear Static** | **`UNSUITABLE`** | `1,139` floating raw components (`777` merged at `0.1 mm`) render the global stiffness matrix `[K]` singular / statically indeterminate by mechanism modes; `44` floating floor plates. |
| **Modal Eigenanalysis** | **`UNSUITABLE`** | Produces rigid-body / negative eigenvalues (verified live in SAP2000 v26: `f1 = -0.003637258 Hz`) and `64` floating mass-bearing wall/gusset panels disconnected from ground supports. |
| **Linear Time-History (`ModHist` / `DirHist`)** | **`UNSUITABLE`** | Cannot run valid modal superposition without positive mode shapes, nor represent inertial load transfer from disconnected floating panels (`64` components) or skipped glued joints (`2,146`). |
| **Response Spectrum** | **`UNSUITABLE`** | Depends directly on physically valid modal eigenanalysis (`MODAL`) and connected mass participation ratios (`>= 90%`). |
