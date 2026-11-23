# Acceptance Record — Milestone M6.5: Live RFEM Results Extraction, Engineering Tables & Contract Audit

- **Milestone:** M6.5 — Results Extraction and Verification
- **Date:** 2026-11-12 / 2026-11-13
- **Status:** **ACCEPTED WITH DOCUMENTED CONTRACT LIMITATIONS**
- **Verification Levels Achieved:** `ContractVerified` (Level 5) and `WorkflowVerified` (Level 6)
- **Verification Level Boundary:** Independent engineering review (`Level 7 / EngineeringChecked`) remains scoped to **M6.6** (the equilibrium and superposition checks in Section 5 below are independent verification checks on the M6.5 bundle and do not claim Level 7 `EngineeringChecked`).
- **Repository:** `berkaycari/civil-engineering-mcp-platform`
- **Branch:** `main`
- **Host Platform:** Windows 11 (x86_64)
- **Target Application:** Dlubal RFEM 6 (`6.16.0006.370.93dd93a295a`, Trial), `D:\Dlubal\RFEM 6.16\bin\python.exe`, `dlubal.api 2.16.6.370`, gRPC `127.0.0.1:9000`
- **Target Model:** `CEMP_SCRATCH_M63_20261112` (`ModelId` GUID `4f97ca73-98b6-409e-a469-ae86570b3868`)
- **Archived Result Artifact (Outside Git):** [`results/rfem/cemp_rfem_results_CEMP_SCRATCH_M63_20261112.json`](../../results/rfem/cemp_rfem_results_CEMP_SCRATCH_M63_20261112.json)

---

## 1. Executive Summary

Milestone M6.5 successfully executed live finite-element results extraction against the already-solved M6.4 RFEM 6.16 benchmark model (`CEMP_SCRATCH_M63_20261112`, `4f97ca73-98b6-409e-a469-ae86570b3868`) without re-running `calculate_all()` or `calculate_specific()` and without modifying the saved RFEM model definition.

Live extraction produced `"status": "RESULTS_EXTRACTED_VERIFIED"` and persisted a `3,409,816`-byte typed `StructuralResultBundle` JSON artifact (`SHA-256: d046eba51321421750c9054ceb1a8279fa2605769c55df65bdf9d22aea5fd067`) containing:

- **20** normalized global nodal displacement/rotation rows
- **30** normalized global support reaction rows
- **725** normalized member-local internal force station rows
- **3** validated `EngineeringTable` views (`nodal_displacements`, `support_reactions`, `member_internal_forces`)

Following live execution, a strict result-contract audit identified non-fabricated DTO metadata gaps (specifically missing `loading_name`, absence of a dedicated `api_version` field in the pre-audit live file, empty upstream `TableData.columns` metadata, and non-archival of raw pre-normalization response rows). Small backward-compatible contract improvements (`StructuralResultSource.api_version` and deterministic `StructuralResultSet.loading_catalog`) were implemented for future runs without repeating live Core queries, while the remaining contract limitations are documented explicitly in Section 6 below so M6.5 acceptance status remains completely honest.

---

## 2. Live Extraction Execution Evidence

- **Protocol Run by Operator:**
  1. Stage 1 read-only preview (`--preview-results`) against `CEMP_SCRATCH_M63_20261112` / `4f97ca73-98b6-409e-a469-ae86570b3868`.
  2. Stage 2 interactively confirmed live extraction (`--extract-results-live --target-model-name CEMP_SCRATCH_M63_20261112 --expected-model-id 4f97ca73-98b6-409e-a469-ae86570b3868 --expected-plan-hash <RESULTS_PLAN_HASH>`).
- **Solver & Model Invariants:**
  - **No solver rerun:** Normal M6.5 worker paths (`_preview_results_connected`, `_extract_results_connected`) never invoke `calculate_all()` or `calculate_specific()`; extraction consumed the saved M6.4 results (`has_results() == True`).
  - **Model integrity preserved:** Original `CEMP_SCRATCH_M63_20261112.rf6` structural and loading definition was not modified.
- **Provenance Observed in Persisted Live Bundle (`2026-11-12T21:18:33Z`):**
  - `schema_version`: `"cemp.structural.result_bundle.v1"`
  - `project_id`: `"CEMP-M6-5"`, `project_revision`: `1`
  - `result_set.schema_version`: `"cemp.structural.results.v1"`
  - `result_set.source.application`: `"RFEM 6"`
  - `result_set.source.application_version`: `"6.16.0006.370.93dd93a295a"`
  - `result_set.source.model_name`: `"CEMP_SCRATCH_M63_20261112"`
  - `result_set.source.model_id`: `"4f97ca73-98b6-409e-a469-ae86570b3868"`
  - `result_set.source.extraction_timestamp_utc`: `"2026-11-12T21:18:33Z"`
- **Execution Mode & Quota Accounting:**
  - Terminal footer observed by operator: `"status": "RESULTS_EXTRACTED_VERIFIED"` (note: the full serialized `3.41 MB` bundle printed by the harness exceeded terminal scrollback, so transient terminal header fields such as `operation_id`, `correlation_id`, `elapsed_ms`, and `service_requests_consumed` are not fabricated here because they are not persisted inside `StructuralResultBundle`).
  - **Execution mode & truthfulness:** `execution_mode = "live"`, `is_fake_solver = false` (`_extract_results_connected` live gRPC path).
  - **Core RPCs executed (`3` total):**
    1. `app.get_results(results_type=STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS, ...)`
    2. `app.get_results(results_type=STATIC_ANALYSIS_NODES_SUPPORT_FORCES, support_coordinate_system=COORDINATE_SYSTEM_GLOBAL, ...)`
    3. `app.get_results(results_type=STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES, member_axes_system=MEMBER_AXES_SYSTEM_MEMBER_AXES_X_Y_Z, ...)`
  - **Service RPCs wired in `_extract_results_connected`:** `get_model_list`, `has_results`, `get_application_info`, and `get_subscription_info` (before/after telemetry wrappers).

---

## 3. Normalization, Typed DTO Validation & EngineeringTable Validation

1. **Result Normalization (`workers/rfem-python/client.py::normalize_rfem_result_tables`):**
   - Normalized displacements (`m`), rotations (`rad`), support reactions (`N`, `N·m`), and member internal forces (`m`, `N`, `N·m`) into SI base units under `cemp.structural.results.v1`.
   - Verified `0` non-finite floating-point values (`NaN` / `±inf`) across all 138,875 JSON lines on disk.
   - Explicit zeros retained verbatim; no unsupported zero-reaction rows synthesized.
2. **Typed DTO Validation (`crates/cemp-structural/src/results.rs::StructuralResultSet::validate`):**
   - Workflow invokes strict deserialization into `StructuralResultSet` and `result_set.validate()` prior to table construction, checking non-empty identifiers, row-key uniqueness, finite coordinates, and non-negative member `location_x` stations.
   - Persisted `summary` statistics verified verbatim from the bundle:
     - `nodal_displacement_count`: `20` (`4` distinct nodes)
     - `support_reaction_count`: `30` (`2` distinct supported nodes: Node 1, Node 4)
     - `member_internal_force_count`: `725` (`3` distinct members: Member 1, Member 2, Member 3)
     - `loadings`: `["CO1", "DS1", "LC1", "LC2"]`
     - `max_abs_displacement_magnitude_m`: `0.020959258732692772` (`20.9593 mm`)
     - `max_abs_support_reaction_z_n`: `61215.98828125` (`61.2160 kN`)
     - `max_abs_moment_y_nm`: `72898.953125` (`72.8990 kN·m`)
3. **`EngineeringTable` Validation (`StructuralResultSet::to_engineering_tables`):**
   - Built and schema-validated three `EngineeringTable` objects stored under `bundle.tables`:
     - `nodal_displacements`: `20` rows
     - `support_reactions`: `30` rows
     - `member_internal_forces`: `725` rows
   - Each cell binds typed quantities (`M`, `Rad`, `N`, `Nm`) and structured source cell coordinates.

---

## 4. Atomic Persistence & Outside-Git Archive Verification

- **Workflow Verification (`persist_and_verify_result_bundle`):**
  - During live harness execution (`--extract-results-live`), `extract_rfem_results_workflow` serialized the validated `StructuralResultBundle`, wrote atomically via temporary file + rename, read back from disk, confirmed SHA-256 byte equality, and exited `0` with `"status": "RESULTS_EXTRACTED_VERIFIED"` (`VerificationLevel::WorkflowVerified`).
- **Outside-Git Archive Relocation (Byte-Identical, Untouched):**
  - Original generated path in workspace root (`cemp_rfem_results_CEMP_SCRATCH_M63_20261112.json`) was relocated untouched (directory rename, without deletion, overwrite, or regeneration) into the Git-ignored CEMP results archive:
    - **Archive Path:** `C:\Users\Berkay\Desktop\civil-engineering-mcp-platform\results\rfem\cemp_rfem_results_CEMP_SCRATCH_M63_20261112.json`
    - **Size:** `3,409,816` bytes
    - **SHA-256:** `d046eba51321421750c9054ceb1a8279fa2605769c55df65bdf9d22aea5fd067`
  - Added narrowly scoped `.gitignore` entries `/results/rfem/` and `/cemp_rfem_results_*.json` so generated benchmark bundles remain outside Git history.

---

## 5. Per-Loading Breakdown & Independent Engineering Verification Checks

### 5.1 Per-Loading & `DS1` Envelope Row Breakdown

Unfiltered `app.get_results(filters=None, ...)` returned all solved loadings in `CEMP_SCRATCH_M63_20261112.rf6`: individual load cases `LC1`, `LC2`, load combination `CO1`, and design situation envelope rows `DS1` (distinguished by RFEM extremum `tag` keys):

| Table | `LC1` | `LC2` | `CO1` | `DS1` (Envelope Rows & Tags) | Total |
| :--- | ---: | ---: | ---: | :--- | ---: |
| `nodal_displacements` | 4 (`tag: None`) | 4 (`tag: None`) | 4 (`tag: None`) | **8** (`min`: 4, `max`: 4 across 4 nodes) | **20** |
| `support_reactions` | 2 (`tag: None`) | 2 (`tag: None`) | 2 (`tag: None`) | **24** (12 min/max component tags × 2 supported nodes) | **30** |
| `member_internal_forces` | 29 (`tag: None`) | 29 (`tag: None`) | 29 (`tag: None`) | **638** (22 min/max component tags × 29 stations) | **725** |

### 5.2 Support Reaction Equilibrium Check (`CO1 - ULS 1`)

- **Node 1 (`CO1`):** $R_x = +17.1429\text{ kN}$, $R_y = 0.0000\text{ kN}$, $R_z = -61.2160\text{ kN}$, $M_y = +60.0000\text{ kN·m}$
- **Node 4 (`CO1`):** $R_x = -2.1429\text{ kN}$, $R_y = 0.0000\text{ kN}$, $R_z = -61.2160\text{ kN}$, $M_y = 0.0000\text{ kN·m}$
- **Total Reaction Resultant (`CO1`):**
  - $\Sigma R_x = +15.0000\text{ kN}$ (matches M6.4 RFEM GUI Summary `Sum of support forces in X = 15.00 kN`, `Deviation: 0.00 %`)
  - $\Sigma R_y = 0.0000\text{ kN}$ (matches RFEM GUI `0.00 kN`)
  - $\Sigma R_z = -122.4320\text{ kN}$ (matches M6.4 RFEM GUI Summary `Sum of support forces in Z = -122.43 kN`, `Deviation: 0.00 %`)

### 5.3 Linear Superposition Check (`CO1 = 1.35×LC1 + 1.50×LC2`)

- **Node 1 $R_z$:**
  - `LC1`: $-3.67851\text{ kN}$, `LC2`: $-37.50000\text{ kN}$
  - $1.35(-3.67851) + 1.50(-37.50000) = -61.21599\text{ kN}$ vs extracted `CO1` $= -61.21599\text{ kN}$ (**exact match**)
- **Node 1 $R_x$:**
  - `LC1`: $0.00000\text{ kN}$, `LC2`: $+11.42857\text{ kN}$
  - $1.35(0) + 1.50(11.42857) = +17.14286\text{ kN}$ vs extracted `CO1` $= +17.14286\text{ kN}$ (**exact match**)
- **Node 1 $M_y$:**
  - `LC1`: $0.00000\text{ kN·m}$, `LC2`: $+40.00000\text{ kN·m}$
  - $1.35(0) + 1.50(40.00000) = +60.00000\text{ kN·m}$ vs extracted `CO1` $= +60.00000\text{ kN·m}$ (**exact match**)
- **Member Internal Forces (`CO1`):**
  - **Member 1 (`0.000–3.500 m`, 9 stations):** $N \in [-61.216, -58.319]\text{ kN}$, $V_z = 17.143\text{ kN}$, $M_y \in [-60.000, 0.000]\text{ kN·m}$
  - **Member 2 (`0.000–5.000 m`, 11 stations):** $N = 2.143\text{ kN}$, $V_z \in [-58.319, 58.319]\text{ kN}$, $M_y \in [0.000, 72.899]\text{ kN·m}$ (max $72.899\text{ kN·m} \approx 1.35 \times 1.916 + 1.50 \times 46.875 = 72.899\text{ kN·m}$)
  - **Member 3 (`0.000–3.500 m`, 9 stations):** $N \in [-61.216, -58.319]\text{ kN}$, $V_z = -2.143\text{ kN}$, $M_y \in [0.000, 7.500]\text{ kN·m}$

### 5.4 Nodal Displacement vs Continuous Member Deformation Distinction

- Extracted discrete nodal displacements at the four structural nodes (`CO1`):
  - Node 1: $|u| = 0.0000\text{ mm}$
  - Node 2: $|u| = 20.9527\text{ mm}$ ($u_x = 20.9523\text{ mm}, u_z = -0.1275\text{ mm}$)
  - Node 3: $|u| = 20.9593\text{ mm}$ ($u_x = 20.9589\text{ mm}, u_z = -0.1275\text{ mm}$)
  - Node 4: $|u| = 0.0000\text{ mm}$
- **Explanation of `20.9593 mm` vs RFEM GUI `26.7 mm`:** In the M6.4 RFEM 6 GUI graphical display for `CO1`, the corner top nodes (Nodes 2 & 3) render `21.0 mm` (matching Node 3's extracted nodal magnitude `20.9593 mm` rounded to 0.1 mm), whereas `max |u| = 26.7 mm` occurs along the **continuous span of horizontal beam Member 2** (local beam deflection superimposed on frame sway). Because M6.5 extracts *nodal* global deformations (`STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS`), the discrete nodal maximum is correctly `20.9593 mm` rather than the continuous member midspan extremum.

---

## 6. Result-Contract Audit & Documented Limitations

Auditing the implemented DTOs (`crates/cemp-structural/src/results.rs`, `workers/rfem-python/client.py`) and archived artifact against the original M6.5 contract specifications establishes the following four dispositions without fabricating data or repeating live queries:

1. **Loading Identity (`loading` vs `loading_id`, `loading_name`, `loading_type`):**
   - **Finding:** `StructuralNodalDisplacement`, `StructuralSupportReaction`, and `StructuralMemberInternalForce` store `loading: String` (`"LC1"`, `"LC2"`, `"CO1"`, `"DS1"`), matching the single `loading` column returned verbatim by `dlubal.api.rfem.Application.get_results()`. They do not store `loading_name`, `loading_id`, or `loading_type`.
   - **Post-Audit Contract Improvement (Backward-Compatible):** Added `StructuralLoadingMetadata` (`loading`, `loading_type`, `loading_id`, `loading_name`) and `StructuralResultSet.loading_catalog` (with deterministic token parsing in Python `_infer_loading_catalog`: `"LC1"` -> `load_case`/`1`, `"CO1"` -> `load_combination`/`1`, `"DS1"` -> `design_situation`/`1`, `loading_name: None`).
   - **Remaining Limitation:** Human-readable `loading_name` descriptions (e.g., `"Self-weight"`, `"Imposed Load"`, `"ULS 1"`) are **not** returned by `get_results()`, are **not** present in the archived `2026-11-12T21:18:33Z` JSON bundle, and require separate live RFEM Service queries (`get_load_case` / `get_load_combination` / `get_design_situation`) under a future authorized query to populate.
2. **Dlubal API Version Metadata:**
   - **Finding:** The archived `2026-11-12T21:18:33Z` JSON artifact recorded `application_version: "6.16.0006.370.93dd93a295a"` (which embeds the RFEM build + API revision `370`) without a dedicated `api_version` field.
   - **Post-Audit Contract Improvement (0 Live Queries Required):** Added optional `api_version: Option<String>` to `StructuralResultSource` (`crates/cemp-structural/src/results.rs`) and `_detect_dlubal_api_version()` via `importlib.metadata.version("dlubal.api")` (`workers/rfem-python/client.py`) for future extractions (`2.16.6.370` locally), while keeping older artifacts deserializable (`api_version == None`).
   - **Remaining Limitation:** The archived `2026-11-12T21:18:33Z` file on disk retains `api_version` omitted because it was intentionally not overwritten or regenerated during the audit.
3. **Raw Numerical Source Values vs `RawResultUnitMetadata`:**
   - **Finding & Explicit Distinction:** `StructuralResultSet.unit_metadata` (`RawResultUnitMetadata`) captures only column-unit metadata (`column_id`, `raw_unit`, `unit_source`), which is **not** equivalent to archiving the original raw unscaled numerical table rows from `get_results()`.
   - **Additional Live Observation:** During the live `6.16` `get_results()` execution, `dlubal.api.common.table.TableData` returned empty column metadata (`columns_meta == []`), causing `unit_metadata` to be omitted in `results/rfem/cemp_rfem_results_CEMP_SCRATCH_M63_20261112.json` and normalization to apply default RFEM gRPC API SI scale `1.0` (`m`, `rad`, `N`, `N·m`). While those SI values happen to be numerically unscaled against RFEM API SI output, **no separate verbatim pre-normalization API payload snapshot is preserved on disk**.
4. **`DS1` Design-Situation Envelope Semantics:**
   - **Finding:** Querying `get_results()` with `filters=None` returns solved `DS1` envelope extremum rows in addition to `LC1`, `LC2`, and `CO1`, increasing row totals from `(12, 6, 87)` to `(20, 30, 725)` while cleanly separating envelope extrema via `tag`. Callers targeting single load cases/combinations should pass `loading_filter`.

---

## 7. Verification Gates Executed After Audit Improvements

- `cargo fmt --all -- --check`: PASS
- `cargo check --workspace --all-targets`: PASS
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS
- `cargo test --workspace --all-targets`: PASS (`0` failed)
- `cargo test --workspace --release`: PASS (`0` failed)
- `& "D:\Dlubal\RFEM 6.16\bin\python.exe" -m unittest discover -s workers/rfem-python/tests -v`: PASS (`56` tests)
- Cross-platform GitHub CI fixes verified:
  - Removed hard `import pandas` dependency from `RfemClient._mock_extract_results` (`workers/rfem-python/client.py`) via `_SimpleTabularFrame` fallback so `windows-latest` runners without RFEM's bundled pandas pass `test_m65_mock_results_extract_workflow_end_to_end`.
  - Fixed POSIX `#[cfg(not(windows))]` cross-process lockfile cleanup (`CrossProcessFileLockGuard` unlinking `.cemp/*.lock` on `Drop` in `apps/cemp-mcp/src/workers/rfem.rs`) preventing 5-second lock timeouts in sequential ledger operations on `ubuntu-latest` / `macos-latest`.
  - Guarded Windows-only RFEM workflow tests in `apps/cemp-mcp/tests/rfem_worker_test.rs` with `if !cfg!(windows)` so `ubuntu-latest` and `macos-latest` CI matrix jobs execute cleanly.
- `git diff --check`: PASS
- `graphify update .`: PASS

