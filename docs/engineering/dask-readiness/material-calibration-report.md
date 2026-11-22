# DASK `Orgu_Avlu_R05` Material Calibration & Provenance Report (Workstream B)

- **Model Audited:** `11-orgu_avlu-N20-RELOCATED-CORES-nominal-unanalysed` (`Orgu_Avlu_R05_ExtendedModel.json`)
- **Machine-Readable Provenance Record:** [`material-provenance-record.json`](material-provenance-record.json)
- **Competition Lab Data Status:** `0` experimental specimen measurements (`Fiziksel_Olcum_Kayitlari.json`, `Stok_Envanteri.json`, `Gercek_Deney_Kampanyasi_Sablonu.json`, `Gercek_Deney_Sablonu.csv`)
- **Gate B Verdict:** **`BLOCKED`**

---

## 1. Material, Cross-Section, Thickness & Non-Structural Mass Inventory

### 1.1 Isotropic Frame Material (`id = 1`, `balsa`)

| Property | Model Value | Units | Evidence Class | Provenance Status | Critical Anomaly / Impact |
|---|---:|---|---|---|---|
| `elastic_modulus` (`E`) | `3.200e9` (`3,200 MPa`) | `Pa` | `unknown_or_unavailable` | `Unknown` | Provisional literature/nominal estimate; no balsa lot bend/tension test |
| `shear_modulus` (`G`) | `1.800e8` (`180 MPa`) | `Pa` | `unknown_or_unavailable` | `Unknown` | **CRITICAL (`MAT-ISO-G-MISMATCH-1`):** Deviates **85.38%** from isotropic `E/(2*(1+nu)) = 1.231e9 Pa`. SAP2000 `SetMPIsotropic` ignores `G` and uses `1.231 GPa` (**6.84× stiffer** in torsion) |
| `poisson_ratio` (`nu`) | `0.30` | `—` | `unknown_or_unavailable` | `Unknown` | Assumed isotropic default; unmeasured |
| `density` (`rho`) | `150.0` | `kg/m³` | `unknown_or_unavailable` | `Unknown` | Conflicts with `160 kg/m³` nominal midpoint (`[120, 220] kg/m³`) in `Tasarim_Tahmin_Politikasi.json` |
| `unit_weight` (`gamma`) | `1,470.9975` | `N/m³` | `unknown_or_unavailable` | `Unknown` | Computed `150.0 * 9.80665` from unmeasured density |
| `yield_strength` / `ultimate_strength` | `None` / `None` | `Pa` | `unknown_or_unavailable` | `Unknown` | Blocks strength/capacity verification (`CHK-03`) |

### 1.2 Orthotropic Surface Material (`id = 1`, `balsa_orthotropic_unmeasured`)

All **13** tracked orthotropic properties (`orthotropic_material.property_provenance`) explicitly record `InputProvenanceStatus::Unknown`:

| Property | Model Value | Units | Evidence Class | Provenance | Required Analyses |
|---|---:|---|---|---|---|
| `e1` (parallel to grain) | `3.200e9` | `Pa` | `unknown_or_unavailable` | `Unknown` | Linear Static, Modal, TH, RS |
| `e2` (transverse in-plane) | `1.600e8` | `Pa` | `unknown_or_unavailable` | `Unknown` | Linear Static, Modal, TH, RS |
| `e3` (out-of-plane / through-thickness) | `9.000e7` | `Pa` | `unknown_or_unavailable` | `Unknown` | Linear Static, Modal, TH, RS |
| `g12` (in-plane shear) | `1.800e8` | `Pa` | `unknown_or_unavailable` | `Unknown` | Linear Static, Modal, TH, RS |
| `g13` (transverse shear 1-3) | `1.600e8` | `Pa` | `unknown_or_unavailable` | `Unknown` | Linear Static, Modal, TH, RS |
| `g23` (transverse shear 2-3) | `4.500e7` | `Pa` | `unknown_or_unavailable` | `Unknown` | Linear Static, Modal, TH, RS |
| `nu12`, `nu13`, `nu23` | `0.30`, `0.28`, `0.24` | `—` | `unknown_or_unavailable` | `Unknown` | Linear Static, Modal, TH, RS |
| `density` / `unit_weight` | `150.0 kg/m³` / `1,470.9975 N/m³` | `kg/m³` | `unknown_or_unavailable` | `Unknown` | Modal, TH, RS |
| `parallel_strength`, `perpendicular_strength`, `shear_strength` | `None` | `Pa` | `unknown_or_unavailable` | `Unknown` | Strength design checks |

> **Constitutive Preservation Guarantee:** CEMP now preserves all 9 independent orthotropic elastic constants (`E1, E2, E3, G12, G13, G23, nu12, nu13, nu23`) strictly without silent substitution (`e3=e2`, `g13=g12`, `nu13=nu12` rejected fail-closed in both `cemp_structural::build_sap2000_model_build_spec` and C# `Sap2000ModelBuilder.ValidateBuildSpec`). Live SAP2000 v26 closed-loop readback verified bit-for-bit persistence of all 9 distinct values.

### 1.3 Cross-Sections, Surface Thicknesses & Hardware Mass Discrepancy

- **Cross-Sections (`1`):** `S6` (`6×6 mm` rectangular balsa stick, `A = 3.6e-5 m²`). Actual stick-to-stick cross-sectional tolerances & adhesive fillets are unmeasured.
- **Surface Thicknesses (`2`):**
  1. Wall/gusset thickness (`3.000 mm`, `balsa_orthotropic_unmeasured`)
  2. `DASK Floor Diaphragm 3.000 mm Orthotropic` (`provenance = Assumed`; mapped onto `44` architectural `floorPlates` that had **zero** `thicknessMm`/`material` in `Orgu_Avlu_R05_Model.json`).
- **Competition Ballast & Hardware Mass Omission (`geometryDetails.hardware`):**
  - `16` physical competition hardware boxes exist in `Orgu_Avlu_R05_Model.json` (`A/B-roof-ply`, `A/B-roof-metal` ballast plates, `12` `weight-rod` bars), representing the majority of dynamic inertia (`~3.5+ kg` competition mass budget vs `0.1952 kg` in `ExtendedStructuralModel.nodal_masses` across `288` panel nodes!).
  - Furthermore, CSI SAP2000 v26 couples `MassFromElements` and `MassFromMasses` (`SetMassSource(false, true, ...)` silently zeroes BOTH in live OAPI); CEMP now sets both flags `true` and verifies persistence via `GetMassSource` readback.

---

## 2. Reproducible Calibration Workflow & Missing Data Checklist

Until real coupon data is imported via `cemp_python_worker_execute` (`cemp.scientific.balsa_coupon_stats.v1`) and `cemp_dask_calibration_update`, **Gate B remains `BLOCKED`**:

1. **Weigh & Sort Stock Inventory:** Measure actual mass (g) and dimensions (mm) of `6×6 mm` sticks and `3 mm` balsa sheets into `Fiziksel_Olcum_Kayitlari.json` (`physicalInventoryComplete: true`) to separate low/medium/high density batches instead of assuming `150` vs `160 kg/m³`.
2. **Stiffness & Constitutive Testing (`E1`, `E2`, `G12`, Strengths):** Perform 3-point bending / tension coupons on sticks (`E1`, `sigma_ult`) and panel coupons parallel/perpendicular to grain (`E1`, `E2`, `G12`) so constitutive modeling of stick members resolves whether sticks require orthotropic properties or measured `E_eff`/`J_eff`.
3. **Adhesive Joint Coupon Tests (`2,258` Joints):** Measure rotational and translational stiffness + failure capacity of bonded balsa-to-balsa and balsa-to-gusset joints (`semi_rigid_joints`).
4. **Explicit Ballast & Sensor Lumped Masses:** Weigh and assign exact centers of mass (`roof-metal`, `roof-ply`, `weight-rod`, accelerometer L-plate) to tower story/roof nodes with `InputProvenanceStatus::Measured`.
5. **Prohibition on Target-Frequency Fitting:** Never tune `E`, `G`, or `rho` backward to force an uncalibrated FE model to hit an expected natural frequency without physical test measurements.
