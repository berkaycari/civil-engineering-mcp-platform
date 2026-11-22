# DASK `KYH1` / `KYH2` / `KYH3` Earthquake Record Validation Report (Workstream C)

- **Competition Specification Audited:** `2026-DDBTY-Teknik-Sartname.pdf` (SHA-256 `86ead387c383bebad2ff8cd39ea9065dd8d5aaa30473d63cd92c7ac225ebae30`, read-only)
- **Model Audited:** `Orgu_Avlu_R05_ExtendedModel.json` (`11-orgu_avlu-N20-RELOCATED-CORES-nominal-unanalysed`)
- **Machine-Readable Artifact:** [`earthquake-input-audit.json`](earthquake-input-audit.json)
- **Gate C Verdict:** **`BLOCKED`** — Real competition time-history & response analysis cannot pass `EngineeringChecked`.

---

## 1. Official Record Availability (`2026-DDBTY-Teknik-Sartname.pdf`)

1. **Specification §6.1 (p. 18):**
   - `KYH2` and `KYH3` strong-motion records are distributed via the official DASK competition website.
   - `KYH1` is distributed **on Day 1 of the competition final**.
2. **Specification EK C (Table C.1, p. 34):**
   - Contains TBDY-2019 horizontal elastic design spectrum parameters (`DD-1`..`DD-4`) only, NOT ground-motion time-series accelerograms.
3. **Desktop Workspace Search (`C:\Users\Berkay\Desktop\dask yarışma`):**
   - Zero official DASK `KYH1`, `KYH2`, or `KYH3` time-history record files (`.txt`, `.csv`, `.at2`, `.dat`) are present in the project directory.
   - `R05/M8_KYH_Spektrum_Analizi.json` contains a clearly labeled synthetic check record `KYH1-SYN-R05-CHECK` (`dt = 0.005 s`, `2.995 s`, `PGA = 0.2929 g`).

---

## 2. Audit of Ground-Motion Inputs Inside `Orgu_Avlu_R05_ExtendedModel.json`

| Record ID & Name | Record Class | `source_kind` / `provenance` | Source Unit | Samples | `dt_s` (Uniform?) | Duration | Min / Max (`m/s²`) | PGA (`g`) | Record SHA-256 | Competition Validity |
|---:|---|---|---|---:|---:|---:|---:|---:|---|---|
| `1` — `KYH1_UNMEASURED_PLACEHOLDER` | `placeholder_or_unmeasured` | `unknown` / `unknown` | `standard_gravity_g` | `101` | `0.010 s` (`true`) | `1.0 s` | `-1.6850` / `2.1701` | `0.2213 g` | `00a28fd49e87af298b3b374ee10492f7736d8f339d2d312842ef78f4145e9a1f` | **BLOCKED (`false`)** |
| `2` — `KYH2_UNMEASURED_PLACEHOLDER` | `placeholder_or_unmeasured` | `unknown` / `unknown` | `standard_gravity_g` | `101` | `0.010 s` (`true`) | `1.0 s` | `-1.6850` / `2.1701` | `0.2213 g` | `7a22c68ebd356e6f467a689745cc25195dc12538ccf09fdb9722d4951a8a8d85` | **BLOCKED (`false`)** |

### Specific Input Defects Detected
1. **Identical Placeholder Waveforms Across Both Records:** Canonical waveform digest (`waveform_sha256 = 2c7908452748...`) proves `KYH1_UNMEASURED_PLACEHOLDER` and `KYH2_UNMEASURED_PLACEHOLDER` carry bit-for-bit identical sample arrays.
2. **Time-Step Ratio Mismatch (`case_dt / record_dt = 0.500`):** Both `TH-KYH1` and `TH-KYH2` configure `time_step = 0.005 s`, while the placeholder records are sampled at `dt = 0.010 s`. Linear interpolation is implicitly invoked at sub-steps without verification of original signal Nyquist/sampling specification.
3. **Unmeasured Provenance & Missing Reference:** Both records declare `source_kind = Unknown`, `provenance = Unknown`, zero baseline-correction/filtering metadata, and no download archive/SHA-256 reference.

---

## 3. Shake-Table Excitation Direction Audit (DASK Spec §6.3)

- **DASK Spec §6.3 Requirement (p. 18):** *"Sarsma yönü köprü akslarına paralel olacaktır"* (Shake-table motion must act parallel to the bridge axes).
- **Bridge Axis Determination (`cemp_dask::cross_check_dask_source_vs_extended`):**
  - Across `59` bridge parts (`KP*` in `Orgu_Avlu_R05_Model.json`), Tower A occupies `X ∈ [-0.184, -0.054] m`, Tower B occupies `X ∈ [0.054, 0.184] m`, and connecting bridges span `X ∈ [-0.054, +0.054] m` (`dx = 0.1080 m`, `dy = 0.0740 m` outer footprint).
  - Thus the longitudinal bridge axis in R05 is **`ExcitationAxis::GlobalX`**.
- **Defect in `TH-KYH2` Configuration:**

| TH Case ID & Name | Target Accelerogram | Configured Axis | Expected Spec §6.3 Axis | Axis Match | Case `dt` vs Record `dt` | Scale Factor |
|---:|---|---|---|---|---|---:|
| `1` — `TH-KYH1` | `1` (`KYH1_UNMEASURED_PLACEHOLDER`) | `GlobalX` | `GlobalX` | `true` | `0.005 s` vs `0.010 s` (`0.500`) | `1.0` |
| `2` — `TH-KYH2` | `2` (`KYH2_UNMEASURED_PLACEHOLDER`) | **`GlobalY`** | **`GlobalX`** | **`false` (DEFECT)** | `0.005 s` vs `0.010 s` (`0.500`) | `1.0` |

**Action Required:** `TH-KYH2` must either be re-bound to `GlobalX` (if DASK evaluates single-axis bridge-parallel shaking for each record) or explicitly documented if an orthogonal sensitivity check is intended; it must never be presented as Spec §6.3 competition compliance while aligned to `GlobalY`.

---

## 4. SAP2000 Time-History Transfer & Hardening Verification

Reviewed and hardened across:
- `crates/cemp-structural/src/sap2000_extensions.rs` (`build_sap2000_model_build_spec`): Enforces `>= 2` samples, finite strictly increasing timestamps, positive finite `time_step`/`duration`/`scale_factor`, and rejects non-axis oblique `ExcitationAxis::ArbitraryVector` instead of silently substituting `"U1"`.
- `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ModelBuilder.cs` (`ValidateBuildSpec` + `cFunctionTH.SetUser` + `ModHistLinear` + `DirHistLinear`): Rejects invalid/non-monotonic/NaN time histories before any COM call.
- `crates/cemp-structural/src/verification.rs` (`CHK-11`, `CHK-15`) & `cemp_structural::engineering_readiness` (`audit_earthquake_inputs`): Strictly isolates `SyntheticTest` software verification records (allowed only when `allow_synthetic_for_software_test = true`) from `OfficialRecord`/`Measured` competition evidence, keeping **Gate C = `BLOCKED`** until official `KYH1`/`KYH2`/`KYH3` records with provenance metadata are imported.
