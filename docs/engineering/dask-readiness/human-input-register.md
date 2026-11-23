# DASK Engineering Readiness — Reconciled Design Decisions & Human-Input Register

- **Date:** `2026-11-22`
- **Audited Model:** `Orgu_Avlu_R05` (`Orgu_Avlu_R05_Model.json` / `Orgu_Avlu_R05_ExtendedModel.json`)
- **DASK Source Integrity:** Read-only; zero files modified under `C:\Users\Berkay\Desktop\dask yarışma`.
- **Related Audit Artifacts:**
  - [`dask-engineering-readiness-acceptance-report.md`](dask-engineering-readiness-acceptance-report.md)
  - [`topology-audit-report.md`](topology-audit-report.md)
  - [`material-calibration-report.md`](material-calibration-report.md)
  - [`earthquake-record-validation-report.md`](earthquake-record-validation-report.md)
  - [`earthquake-acquisition-register.json`](earthquake-acquisition-register.json)

## Design baseline for the next revision (2026-11-23)

Use architectural floor contours, explicitly attested rigid glue contacts, a six-DOF fixed base, and estimated 160 kg/m³ balsa density. Preserve the separate bridge pieces. R05 has 56 gusset plates arranged in 28 two-sided sets, and 12 assembled weight sets across both towers. The roof mass for KYH1/KYH2 is nominally 1.10 kg per tower. Use bridge-parallel GlobalX in the R05 layout. Actual hardware attachments, as-built geometry, material and joint measurements, verified earthquake records, and numerical readback remain required for engineering acceptance.

---

## 1. Existing Documented Design Assumptions (Not Unknown)

The following preliminary mass-estimation assumptions are already documented in the DASK repository and must be treated as **explicitly documented `estimated` baseline assumptions** (never as `Measured` physical evidence):

### 1.1 Balsa Density (`Tasarim_Tahmin_Politikasi.json`, `Arastirma_2026-10-28.md`)
- **Nominal preliminary density:** `160 kg/m³` (`0.16 g/cm³`, WoodSolutions / FWPA dry balsa reference).
- **Sensitivity band:** `120–220 kg/m³` (explicitly NOT a statistical confidence interval or batch guarantee).
- **Basis:** `estimated` (shared preliminary mass-estimation assumption across both `6×6 mm` rods and `3 mm` sheets).
- **Constitutive boundary:** Elastic modulus (`E`), shear modulus (`G`), strength, and damping **must never be derived from density**. Actual batch/part weighings always take precedence over `160 kg/m³`.

### 1.2 Adhesive Mass Budget (`Tasarim_Tahmin_Politikasi.json`, `Arastirma_2026-10-28.md`, `DASK_2026_Proje_Gelistirme_Kurallari.md`)
- **Reference contact area:** `36 mm²` (`6×6 mm` face).
- **Nominal cured adhesive mass:** `0.01 g` per `36 mm²` (`0.005–0.02 g` sensitivity range), scaled by deduplicated physical face contact area (`m = A / 36 × dose`).
- **Unmodeled cured adhesive reserve:** `5 g` nominal (`2–10 g` sensitivity range), plus `5 g` (`2–10 g`) for labels/minor splices.
- **Unconfirmed mechanical/application parameters:** `wetSolidsFraction = null`, `applicationWasteFraction = null`; adhesive brand, curing behavior, application method, rotational/shear stiffness, and joint capacity remain `unknown`.
- **Constitutive boundary:** These are **mass-budget assumptions only** and cannot be used to infer joint stiffness, shear stiffness, or ultimate connection capacity.

---

## 2. Reconciliation of `150 kg/m³` vs `160 kg/m³` Density Discrepancy

| Source | Density (`kg/m³`) | Provenance / Basis | Origin & Recommended Usage |
|---|---:|---|---|
| `Tasarim_Tahmin_Politikasi.json` & `Arastirma_2026-10-28.md` | `160.0` (`120–220`) | `estimated` (WoodSolutions/FWPA nominal) | **Canonical DASK preliminary mass assumption** for rods and sheets. |
| `Orgu_Avlu_R05_Model.json` (`stocks`) & `Kurallar` §6 | `~119.4–180.6` (`4.3–6.5 g/stick`, `36–54 g/sheet`) | `estimated` (inventory mass range) | Unweighed nominal stock estimate; does not override `160 kg/m³` or future lab weighings. |
| `Orgu_Avlu_R05_Model.json` (`parts[].mass`) | `null` | `unknown` (`basis: "unknown"`) | Individual R05 parts carry no weighed mass yet. |
| `Orgu_Avlu_R05_ExtendedModel.json` (`cemp-dask` `extended_mapping.rs:1705`, `converter.rs:461`) | `150.0` (`gamma = 1470.9975 N/m³`) | `Unknown` (CEMP hardcoded fallback) | **Origin of `150 kg/m³`:** CEMP's internal fallback constant used when `fallback_volume_density_kg_m3` is `None`. |

**Reconciliation Decision:**
- For **preliminary mass-budget and sensitivity calculations** (explicitly labeled `Estimated`, never `Measured` or `EngineeringChecked`), `160 kg/m³` (`[120, 220] kg/m³`) should be supplied via `DaskExtendedConversionOptions.fallback_volume_density_kg_m3` rather than CEMP's `150 kg/m³` fallback.
- For **Level 7 (`EngineeringChecked`)**, neither `150` nor `160 kg/m³` is acceptable: weighed batch/part measurements (`Fiziksel_Olcum_Kayitlari.json`) are required and must never be overwritten by `160 kg/m³`.

---

## 3. Existing Specimen Protocols vs Remaining Missing Measurements

Existing documented protocols in `02_Gelistirme/05_Numune_Deneyleri/M01_Gercek_Deneyler/Protokol_Numune_Deneyleri.md` already cover:
1. **`material-bending`:** `6×6 mm` balsa stick 3-point bending (`L = 200 mm`, `L_span = 160 mm`, `0.5 mm/min`, `R² >= 0.985`) -> longitudinal bending modulus `E`.
2. **`column-splice`:** Staggered/butt+gusset splice axial tension/compression + 4-point bending -> `k_ek / k_tam` and `P_kopma`.
3. **`beam-column`:** T/corner joint with double-sided `3 mm` balsa gussets -> `M–theta`, `k_theta` (`Nmm/rad`), failure mode (adhesive slip vs fiber failure).
4. **`bridge-end`:** Bidirectional cyclic horizontal (`±delta`) -> energy dissipation and hysteretic loop area.
5. **`base`:** `6×6 mm` column foot bonded to steel base plate + wood/gusset shoe under combined bending + axial compression -> anchorage rotational compliance & separation moment.

**Measurements Still Missing to Calibrate CEMP / SAP2000:**
- **Batch/Part Physical Mass (`rho`):** Zero weighed sticks/sheets/parts currently in `Fiziksel_Olcum_Kayitlari.json`.
- **Stick Shear/Torsional Modulus (`G`) & Material Strength:** `material-bending` gives `E` only; torsion or short-span shear tests are needed to resolve `MAT-ISO-G-MISMATCH-1` (`180 MPa` vs isotropic `1.231 GPa` ignored by SAP2000 `SetMPIsotropic`), plus compression/tension/bending failure strengths.
- **Orthotropic `3 mm` Sheet Properties (`E1, E2, E3, G12, G13, G23, nu12, nu13, nu23` + strengths):** Not covered by `material-bending` (which tests `6×6 mm` sticks only); longitudinal/transverse sheet coupons and in-plane shear tests are needed for walls and gussets.
- **Joint Translational/Shear Stiffness (`k_trans` in `N/m`):** `beam-column` measures rotational `k_theta` (`Nmm/rad`), whereas `panel-edge` wall-to-frame shear transfer, `column-splice` shear/axial compliance, `bridge-end` axial/shear transfer, and the `2,146` `other` glued joints also require translational stiffness and ultimate shear/tension capacities (`P_ult`, `V_ult`).
- **Explicit Failure Modes & Damping:** Failure mode classification across all 5 specimen types (adhesive cohesive/adhesive peel vs balsa crushing/splitting) and measured structural damping ratio (`zeta` vs assumed `2%`).

---

## 4. Human-Input Register (8 Questions Requiring Engineering Decisions)

| # | Question | Responsible Owner | Current Evidence in Repo | Why Needed / Impact on CEMP & SAP2000 |
|---|---|---|---|---|
| **1** | Do the `44` `floorPlates` objects (`40` tower + `4` bridge, `boundaryBasis: "outer-face"`, zero thickness/material in `R05_Model.json`) represent **architectural area/disk60/access check contours** or **physical load-bearing slabs**? | **DASK Team** (confirm against **Spec §5.1 / §5.7**) | `Kurallar` §5.1 prohibits unauthorized floor slabs (`şartname dışı kat döşemesi`); `R05_Model.json` has `thickness = null`, `checks = unknown`. | Currently mapped as `44` floating `3 mm` orthotropic shells (`TOP-FLOOR-PLATES-FLOATING-SHELLS`), adding phantom stiffness/mass. If architectural only, exclude from FE shell mesh. |
| **2** | Are the `3–12 mm` nodal gaps (`3,406` pairs: `3 mm` stick trim, `4.5 mm` panel midplane offset, `9–12 mm` gusset/corner clearances) intentional **CAD outer-face fabrication details** or **centerline FE connection omissions**? | **DASK Team** + **Professor / Advisor** | `R05_Model.json` notes `6×6 mm ayrı fiziksel parça`; `SAP2000` sees `777` disconnected components (`f1 < 0 Hz`). | Determines whether to reconstruct a connected centerline FE model with explicit eccentric offsets/end-offsets or calibrated link elements (automatic merging/rigid links remain prohibited). |
| **3** | How should the `2,258` documented glued joints (`2,146` `other`, `56` `panel-edge`, `28` `column-splice`, `28` `bridge-end`) be represented mechanically in SAP2000 (link elements, end releases + partial fixity, or rigid-offset + measured springs)? | **Professor / Advisor** + **DASK Team** (via `Protokol_Numune_Deneyleri.md`) | `520` `SemiRigidJoint` records exist in `ExtendedModel` with placeholder `25 N·m/rad`; `2,146` `other` joints were skipped; `SAP2000` currently receives `0` joint links. | Controls load path continuity, natural periods, drift, and joint demand extraction. Requires measured `k_rot` and `k_trans` from coupon tests. |
| **4** | Do the existing `56` double-sided `3 mm` gusset details (`3b = 18 mm` check, `2×3 mm = 6 mm` thickness) accurately represent intended physical fabrication and load transfer? | **DASK Team** + **Professor / Advisor** | `Kurallar` §4 & §5.5 / Fig A.6 check `3b` & thickness; `R05_Model.json` flags `"deney yapılmadı"` and `"yan yüz aktarımı ayrıntılandırılmalı"`. | Confirms whether gussets act as continuum shell couplers (with `panel-edge` links) or local rotational stiffening zones. |
| **5** | Should the `52` base anchorage points at `Z = 0.000 m` be modeled as **fully fixed** (`Fixed` 6-DOF) or with **measured rotational/uplift compliance** from Protocol #5 (`base`)? | **Professor / Advisor** + **DASK Team** | `R05_ExtendedModel.json` assumes all 6 DOFs `Fixed`; Protocol #5 (`base`) explicitly targets anchorage rotational flexibility & separation moment. | Base fixity strongly governs fundamental period `f1` and base overturning demands on a `1.24 m` tall lightweight balsa tower. |
| **6** | How does the `bridge-end` connection (`28` joints) transfer axial, shear, and bending forces between Tower A and Tower B, and does the detail satisfy Spec §5.5.a? | **DASK Team** + **Professor / Advisor** | `Arastirma_2026-10-28.md` §6 notes `28` face contacts are NOT proof of rigidity/tension/moment transfer; Protocol #4 (`bridge-end`) tests cyclic `±delta`. | Determines whether bridge acts as a pinned link, shear/axial coupler, or moment-resisting diaphragm link between towers under differential shaking. |
| **7** | Is the `TH-KYH2` excitation axis intended to be **`GlobalX`** (parallel to the `0.108 m` bridge axis per Spec §6.3 `"Sarsma yönü köprü akslarına paralel olacaktır"`) or is an orthogonal `GlobalY` test intentionally modeled? | **DASK Team** (confirm against **Spec §6.3**) | `earthquake-input-audit.json` shows `TH-KYH1` uses `GlobalX`, while `TH-KYH2` uses `GlobalY`. | Directly reverses strong/weak tower axis response and bridge axial vs transverse shear demands. |
| **8** | What are the **actual weighed masses and exact attachment coordinates/nodes** for the `16` physical hardware/ballast items (`A/B-roof-ply`, `A/B-roof-metal`, `12` `weight-rod` bars) plus accelerometer L-plate and unmodeled adhesive/labels? | **DASK Team** | `R05_Model.json` lists `16` hardware boxes (`sizeMm`, `center`) with **no masses**; `R05_ExtendedModel.json` has only `0.1952 kg` nodal mass (`288` panel nodes) vs `~3.5+ kg` competition ballast. | Dominant source of seismic inertial mass; omitting or mislocating roof plates & weight rods invalidates modal frequencies, base shear, and roof accelerations. |

---

## 5. Real Earthquake Records (`KYH1` / `KYH2` / `KYH3`) Dependency & Acquisition Register

- **Current State:** Official DASK competition ground-motion records (`KYH1`, `KYH2`, `KYH3`) are **not present** in the repository. `Orgu_Avlu_R05_ExtendedModel.json` contains only two identical `1.0 s` (`dt = 0.01 s`, `101` samples, `PGA = 0.2213 g`) `Unknown` placeholders (`KYH1_UNMEASURED_PLACEHOLDER`, `KYH2_UNMEASURED_PLACEHOLDER`, identical `waveform_sha256 = 2c7908452748...`) paired with `0.005 s` TH settings (`ratio = 0.500`).
- **Policy:** Synthetic signals must **never** be substituted as official competition records. Official records must be tracked in [`earthquake-acquisition-register.json`](earthquake-acquisition-register.json) with:
  - Official source / URL / release notice (`KYH1`, `KYH2`, `KYH3`).
  - Exact original filename and immutable `SHA-256` checksum.
  - Explicit physical units (`g` vs `m/s²` vs `cm/s²`), sampling interval `dt` (s), and total duration (s).
  - Component direction & Spec §6.3 shake-table alignment (`GlobalX` vs `GlobalY`).
  - Complete scaling, baseline-correction, and filtering history before ingesting via `cemp_dask_calibration_update`.
