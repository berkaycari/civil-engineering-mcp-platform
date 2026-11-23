# M6.8 Acceptance Record — Packaging, Compatibility & Reliability Acceptance

**Milestone:** M6.8 — RFEM Packaging, Compatibility and Reliability Acceptance  
**Branch:** `main`  
**Starting Commit:** `a6ca1d0965f92ff120a7fe51f7d5c934a4c010c7`  
**Status:** **COMPLETED (Code, Deterministic Fault-Injection, Packaging & 3-OS CI Verified; Live RFEM 6.16 Session Execution NOT VERIFIED in this pass)**

---

## 1. Implemented Deliverables

### 1.1 Centralized RFEM Version & Compatibility Subsystem
- Added `workers/rfem-python/compatibility.py`:
  - `collect_version_inventory(...)` gathers OS, architecture, Python interpreter version/executable, worker implementation & IPC version, `dlubal.api` package version, Windows PE `FileVersion` from `RFEM6.exe` (`GetFileVersionInfoW`), and live `ApplicationInfo` / add-on statuses.
  - `evaluate_compatibility(...)` classifies environments into `VERIFIED`, `SUPPORTED`, `UNVERIFIED`, `UNSUPPORTED`, `INCOMPATIBLE`, or `UNKNOWN` and evaluates feature-level capabilities (`static_analysis`, `surfaces_and_orthotropic`, `modal_analysis`, `time_history_analysis`, `dynamic_result_extraction`) independently.
  - Wired `enforce_compatibility_for_operation(...)` fail-closed into `workers/rfem-python/client.py` before live `create_and_populate_model`, `_run_analysis_connected`, `_extract_results_connected`, and `_extract_dynamic_results_connected`.

### 1.2 14-Dimension Diagnostic Preflight & Read-Only CLI
- Extended `workers/rfem-python/diagnostics.py`:
  - Enriched `diagnose_health()` with `version_inventory` and `compatibility` while preserving all existing keys and status codes.
  - Added `build_comprehensive_diagnostic_report(host, port, probe_live)` covering OS/arch, Python runtime, worker/IPC identity, `dlubal.api` version, RFEM executable/FileVersion, process state, gRPC reachability, redacted API key source/format, optional live `ApplicationInfo`, license/add-on status, quota/subscription meter status, compatibility report, feature capabilities, and remediations.
- Added `workers/rfem-python/scripts/diagnose_rfem.py` (`--json`, `--live`, `--host`, `--port`, deterministic exit codes `0`/`1`/`2`, zero secret leakage).

### 1.3 Fault-Injection & Reliability Hardening
- Hardened `workers/rfem-python/client.py`:
  - `_classify_grpc_or_api_error(...)` and `_classify_solver_exception(...)` deterministically classify `ERR_RFEM_API_QUOTA_EXHAUSTED`, `ERR_RFEM_LICENSE_EXPIRED`, `ERR_DYNAMIC_ADDON_UNAVAILABLE`, `ERR_API_AUTH_REJECTED`, `ERR_GRPC_TIMEOUT`/`ERR_CALCULATION_TIMED_OUT`, `ERR_GRPC_CANCELLED`, and `ERR_GRPC_UNAVAILABLE`/`ERR_CONNECTION_LOST`.
  - `_retry_idempotent_read(...)` restricts bounded retries strictly to idempotent read-only Service calls (`get_application_info`); model mutations and solver submissions never auto-replay.
  - `_check_subscription_quota_available(...)` fails closed before Core API consumption when server-side `SubscriptionInfo` indicates zero remaining or exhausted quota.

### 1.4 Deterministic Portable Worker Packaging
- Added `workers/rfem-python/scripts/Package-CempRfemWorker.ps1` producing a portable worker bundle (`cemp_rfem_worker.py`, `client.py`, `compatibility.py`, `diagnostics.py`, `protocol.py`, `scripts/diagnose_rfem.py`) with SHA-256 `package-manifest.json` (`cemp.rfem_worker_package.v1`), explicitly excluding Dlubal proprietary binaries, caches, tests, and secrets.
- Updated `.github/workflows/rust-ci.yml` to verify `diagnose_rfem.py --json` on all 3 OSes and run `Package-CempRfemWorker.ps1` on Windows.

---

## 2. Verification Matrix

| Check | Scope | Status | Notes |
| :--- | :--- | :--- | :--- |
| Python Unit & Fault-Injection Suite (`test_worker.py`) | 69 tests covering compatibility policy, fail-closed version/API/runtime/capability gates, 14-dimension secret-safe diagnostics, 4-stage solver crash + reconciliation, gRPC pipe loss & no-replay, quota exhaustion, license/add-on revocation, and worker IPC malformed/mismatch | **PASS** | Executed offline with deterministic mocks & real `cemp_rfem_worker.py` stdio subprocess |
| Rust RFEM Worker Suite (`cargo test -p cemp-mcp --test rfem_worker_test`) | 48 Rust + Python worker integration tests | **PASS** | Mocked/offline worker & approval token gates |
| Diagnostic CLI (`diagnose_rfem.py --json`) | Real host inspection (`D:\Dlubal\RFEM 6.16\bin\RFEM6.exe` FileVersion `6.16.6.370` detected; `RFEM6.exe` not running) | **PASS** | Exit code `1` (`PROCESS_NOT_RUNNING`), secret redacted |
| Portable Packager (`Package-CempRfemWorker.ps1`) | Portable 6-file bundle + `package-manifest.json` SHA-256 generation | **PASS** | Verified in temp directory & Windows CI |
| Rust Full Workspace Gates (`fmt`, `check`, `clippy`, `test`, `test --release`) | Entire Rust workspace | **PASS** | Verified after final edits |
| AutoCAD .NET 10 Build & Tests | Windows C# solution & tests | **PASS** | Verified in CI & locally |
| Live RFEM 6.16 Session Execution | Live `RFEM6.exe` + `dlubal.api` gRPC session during M6.8 pass | **NOT VERIFIED** | `RFEM6.exe` was not running on host during M6.8 automated pass (`dlubal.api` not installed in system Python `3.12.10`) |

---

## 3. Compatibility & Known Limitations

- See `docs/architecture/rfem-6-compatibility-matrix.md` for the full version & capability matrix.
- Live RFEM 6.16 execution requires Dlubal's RFEM 6.16 `python.exe` (with `dlubal.api` `2.16.6.370`) and a running `RFEM6.exe` gRPC server on `127.0.0.1:9000`.

---

## 4. M6.8.1 Addendum — Live `ApplicationInfo` Language Normalization & Read-Only Live Probe

### 4.1 Root Cause
- In `workers/rfem-python/client.py::RfemClient.get_application_info()`, CEMP called `int(getattr(app_info, "language_id", 0))`.
- Live `dlubal.api.common.common_messages_pb2.ApplicationInfo` defines `language_id` as `TYPE_STRING` and returns `"en"`, causing `ValueError: invalid literal for int() with base 10: 'en'`.
- `ApplicationInfo.type` is also a protobuf enum (`APPLICATION_RFEM`), and `RfemApplicationInfoReport` in `apps/cemp-mcp/src/workers/rfem.rs` previously typed `language_id` as `i32`.
- Additionally, `diagnostics.py::build_comprehensive_diagnostic_report()` referenced a non-existent `client.meter.snapshot()` during `--live` probing.

### 4.2 Code Changes
- `workers/rfem-python/client.py`:
  - Added `_normalize_application_info_language(...)` and `_normalize_application_type(...)`: preserves integer / numeric-string IDs as `int`, maps string language codes (`"en"`, `"tr"`, etc.) to `language_code` with `language_id = None` (never fabricating numeric IDs), derives `language_name` only from explicit value or known ISO-639-1 map, and safely ignores `None` / empty / `bool` / unexpected types.
  - Added read-only `RfemClient.get_subscription_info()` (0 Core quota calls) to query Dlubal `SubscriptionInfo`.
- `apps/cemp-mcp/src/workers/rfem.rs`:
  - Updated `RfemApplicationInfoReport` (`language_id: Option<i32>`, `language_code: Option<String>`).
- `workers/rfem-python/diagnostics.py`:
  - Fixed `build_comprehensive_diagnostic_report()` to probe `client.get_subscription_info()` cleanly without referencing `client.meter`.
- `workers/rfem-python/tests/test_worker.py`:
  - Added `M681ApplicationInfoLanguageTests` covering `"en"`, `"tr"`, numeric `int`, numeric string, `None`, empty/missing, unexpected types, enum-like objects, and mocked live `get_application_info()` with `language_id="en"`.

### 4.3 Live Read-Only Diagnostic Evidence (`D:\Dlubal\RFEM 6.16\bin\python.exe`)
Command:
```powershell
& "D:\Dlubal\RFEM 6.16\bin\python.exe" ".\workers\rfem-python\scripts\diagnose_rfem.py" --json --live
```
Observed result (`EXIT:0`, 0 Core API calls, no model mutation, no solver run):
- `overall_status`: `"READY"`
- `ready_for_live_rfem`: `true`
- `live_application_info.probed`: `true`, `live_application_info.error`: `null`
- `live_application_info.app_info`: `name = "RFEM 6.16.0006"`, `type = "APPLICATION_RFEM"`, `version = "6.16.0006"`, `full_version = "6.16.0006.370.93dd93a295a"`, `language_code = "en"`, `language_id = null`, `language_name = "English"`
- `quota_and_subscription`: `probed = true`, `status = "AVAILABLE"`, `subscription = {"api_requests_count": 187, "api_requests_limit": 500}`
- `compatibility`: `dlubal_api = "VERIFIED"` (`2.16.6.370`), `runtime = "VERIFIED"` (`3.12.2`), `rfem = "SUPPORTED"` (`6.16.0006.370.93dd93a295a`), `error_code = null`
- `license_and_addons`: `probed = false`, `addon_statuses = "NOT_PROBED"` (`modal_analysis`, `time_history_analysis`, `dynamic_result_extraction` remain `CONDITIONAL_UNKNOWN` — not assumed enabled).

### 4.4 Remaining Unverified Live Capabilities
- Live `get_application_info()` and `get_subscription_info()` connectivity are **PASS** in M6.8.1.
- Live RFEM model creation/mutation, static/modal/time-history solver execution, and live add-on entitlement probing were intentionally **NOT EXECUTED** in M6.8.1 (read-only diagnostic scope).

---

## 5. M6.8.2 Addendum — License, Add-on Discovery & Independent Capability Verification

### 5.1 Read-Only Discovery Scope & API Findings
- Inspected `dlubal.api.rfem.Application` and `dlubal.api.common.common_messages_pb2.SubscriptionInfo` against live RFEM `6.16.0006.370.93dd93a295a` (`0` Core API calls, no model mutations, no solver runs).
- `get_subscription_info()` directly returned:
  - `subscription_plan = "Free"`
  - `api_requests_count = 187`, `api_requests_limit = 500` (`remaining_requests = 313`, `quota_exhausted = false`)
- `get_application_info().options` returned `[]` (empty) on this RFEM `6.16.0006` session, and `dlubal.api.rfem.Application` exposes no global license-entitlement RPC beyond `get_subscription_info()` and `get_application_info()`.
- Therefore, `modal_analysis`, `time_history_analysis`, and `dynamic_result_extraction` remain strictly `UNKNOWN` (`entitlement_verified = false`, `evidence_kind = "UNVERIFIED"`) rather than being assumed enabled.

### 5.2 Code Changes
- `workers/rfem-python/compatibility.py`:
  - Standardized unverified dynamic add-on capability status to `"UNKNOWN"` (removing `"CONDITIONAL_UNKNOWN"`), added `entitlement_verified` and `evidence_kind` (`"DIRECT_API"` vs `"UNVERIFIED"`), and evaluated `modal_analysis`, `time_history_analysis`, and `dynamic_result_extraction` independently.
- `workers/rfem-python/client.py`:
  - Extended `RfemClient.get_subscription_info()` to extract `subscription_plan`, derive `remaining_requests` / `quota_exhausted`, and tag `source = "DIRECT_API_SUBSCRIPTION_INFO"`.
  - Added read-only `RfemClient.discover_license_and_addons(...)` separating `verified_facts` from `unverified_or_unknown`.
- `workers/rfem-python/diagnostics.py` & `apps/cemp-mcp/src/workers/rfem.rs`:
  - Integrated `license_and_addons` into `build_comprehensive_diagnostic_report()` and added optional `compatibility` and `capabilities` fields to `diagnose_health()` / `RfemHealthReport`.
- `workers/rfem-python/tests/test_worker.py`:
  - Added `M682LicenseAddonDiscoveryTests` covering independent Modal-only, Time-History-only, empty-options `UNKNOWN` preservation, and secret-redacted subscription error classification.

### 5.3 Verification & Remaining Limitations
- Python unit tests: **73/73 PASS**.
- Live read-only diagnostic (`D:\Dlubal\RFEM 6.16\bin\python.exe .\workers\rfem-python\scripts\diagnose_rfem.py --json --live`): **PASS** (`EXIT:0`, `static_analysis = SUPPORTED (DIRECT_API)`, `surfaces_and_orthotropic = SUPPORTED (DIRECT_API)`, `modal_analysis = UNKNOWN (UNVERIFIED)`, `time_history_analysis = UNKNOWN (UNVERIFIED)`, `dynamic_result_extraction = UNKNOWN (UNVERIFIED)`).
- Remaining unverified: Live add-on entitlement on a paid/licensed RFEM plan where `ApplicationInfo.options` is populated, and live model mutation / solver execution (intentionally excluded from M6.8.2).

---

## 6. M6.8.3 Update — Live Model Lifecycle & Synthetic Structural Model Acceptance

- Added `workers/rfem-python/lifecycle_acceptance.py` and `workers/rfem-python/scripts/verify_m683_live_lifecycle.py` to verify an end-to-end isolated CEMP-owned synthetic 3D portal frame lifecycle (`CEMP_M683_SYNTH_*`) with zero solver execution (`solver_executed=False`) and zero impact on pre-existing user/DASK models.
- Preflight gate verifies live connection, RFEM/API compatibility (`6.16.0006.370.93dd93a295a` / `dlubal.api` `2.16.6.370`), `static_analysis` capability, and remaining API quota (`313/500`), aborting before any model creation if preconditions fail (`ERR_M683_PREFLIGHT_FAILED`).
- Collision guard snapshots open models before creation and rejects name collisions (`ERR_MODEL_NAME_COLLISION`).
- Readback verification evaluates 7 tolerance-controlled checks (`closed_loop_readback_status`, `entity_counts`, `node_coordinates`, `member_connectivity`, `materials_and_sections`, `support_conditions`, `units_and_coordinate_system`).
- Ownership-gated cleanup refuses non-CEMP model names or missing GUIDs (`ERR_OWNERSHIP_VIOLATION`), calls `close_model(save_changes=False)` strictly on the CEMP-created model GUID, re-queries `get_model_list()`, and honestly reports `CLEANUP_FAILED` if closing raises or the model remains open.
- Live RFEM 6.16 evidence (`verify_m683_live_lifecycle.py --live`):
  - Pre-existing model `CEMP_SCRATCH_M63_20261112` (`4f97ca73-98b6-409e-a469-ae86570b3868`) preserved untouched.
  - Created & verified synthetic model `CEMP_M683_SYNTH_20261114_085750_C5802987` (`0d9de37f-b725-42b8-aad6-1df5050f143e`): 4 nodes, 3 lines, 3 members, 1 material (`S235`), 1 cross-section (`IPE 200`), 1 fixed nodal support (`cartesian_z_up`, Metric SI).
  - All 7 readback checks `PASS` (`VERIFIED_MATCH`, `max_abs_error_m = 0.0 <= 1e-6`).
  - Cleanup status: `CLEANED` (`model_still_open = false`).
  - API usage: `core_requests_consumed = 14`, `service_requests_consumed = 3`, `dlubal_subscription` before/after `187 -> 187`.
- Offline & fault-injection unit tests (`M683SyntheticLifecycleTests`, 6 tests in `workers/rfem-python/tests/test_worker.py`) verified passing alongside the existing Python suite (`79/79` tests passing).

---

## 7. M6.8.4 Update — Live Linear Static Solver Execution & Analytical Result Verification

- Added `build_cantilever_benchmark_plan`, `compute_cantilever_analytical_solution`, `verify_m684_engineering_results`, and `run_m684_static_solver_acceptance` in `workers/rfem-python/lifecycle_acceptance.py` plus CLI `workers/rfem-python/scripts/verify_m684_live_solver.py`.
- Benchmark model: Statically determinate 3D cantilever (`L = 4.0 m`, `IPE 200`, `S235`, `E = 210 GPa`, `A = 2.85e-3 m²`, `Iy = 1.943e-5 m⁴`, fixed at Node 1, `LC1` tip point load `Fx = +10,000 N`, `Fz = -5,000 N`, `self_weight_active = False`, `LINEAR_STATIC_ONLY`).
- Live RFEM 6.16 evidence (`verify_m684_live_solver.py --live`):
  - Synthetic model `CEMP_M684_CANTILEVER_20261114_155237_CC556B2F` (`e11ee8e1-9efc-4234-9e62-4a0ab779aebc`); pre-existing models (`CEMP_SCRATCH_M63_20261112`, `x`) preserved untouched.
  - Solver status: `COMPLETED`, `has_results = true`, `elapsed_ms = 5885`.
  - Analytical comparison (`10/10` quantities `PASS`, `5/5` engineering checks `PASS`):
    - Tip `ux`: RFEM `6.683400e-5 m` vs analytical `6.683375e-5 m` (`rel_err = 3.72e-6`).
    - Tip `uz`: RFEM `-0.02638279 m` vs analytical `-0.02614187 m` (`rel_err = 0.00922 < 0.02`, Timoshenko shear deflection in RFEM beam).
    - Tip `|phiy|`: RFEM `0.009803206 rad` vs analytical `0.009803201 rad` (`rel_err = 5.08e-7`).
    - Support reactions (`action_on_support` RFEM `P = +F` convention, consistent across all 3 axes): `Rx = +10,000.0 N`, `Ry = 0.0 N`, `Rz = -5,000.0 N`, `|My| = 20,000.0 N·m` (`abs_err = 0.0`).
    - Member 1 internal forces: `N = +10,000.0 N`, `|Vz| = 5,000.0 N`, `max|My| = 20,000.0 N·m` (`abs_err = 0.0`).
  - Cleanup: `CLEANED` (`model_still_open = false`).
  - API usage: `core_requests_consumed = 19`, `service_requests_consumed = 11`, `dlubal_subscription` before/after `187 -> 187`.
- Offline & fault-injection unit tests (`M684StaticSolverAcceptanceTests`, 5 tests in `workers/rfem-python/tests/test_worker.py`) verified passing (`84/84` total Python tests passing).

---

## 8. M6.8.5 Update — Load Combination Readback, Verification & Multi-Load Static Analysis

- **Root Cause & Fix (`workers/rfem-python/client.py`):**
  1. `create_and_populate_model` previously assigned `lcb_obj.combination_rule_str = " + ".join(rule_parts)` alongside `lcb_obj.items.rows.add()`, which caused RFEM 6.16 to drop `items` and return an empty `combination_rule_str`. Stopped overwriting `combination_rule_str` at creation time so RFEM 6.16 preserves `items.rows` and generates `combination_rule_str` cleanly.
  2. RFEM 6.16 returns `items.rows: []` on `LoadCombination` readback while populating `combination_rule_str` (e.g. `'1.35 * LC1 + 1.50 * LC2'`, omitting `1.00 *` on unit factors like `'LC1 + 0.50 * LC2 - 0.75 * LC3'`). Updated `_read_back_model` to parse signed factors and implicit unit factors from `combination_rule_str` and preserve `static_analysis_setting_id` and `design_situation_id` (leaving `items` empty if `combination_rule_str` is empty so missing data still fails closed).
- **Multi-Load Acceptance (`workers/rfem-python/lifecycle_acceptance.py`, `scripts/verify_m685_live_multiload.py`):**
  - Benchmark model: 3 Load Cases (`LC1`: `Fz = -4,000 N`, `LC2`: `Fx = +8,000 N`, `LC3`: `Fz = -6,000 N`, self-weight off) + 2 Load Combinations (`CO1 = 1.35*LC1 + 1.50*LC2`, `CO2 = 1.20*LC1 + 0.90*LC2 + 1.40*LC3`).
  - Live RFEM 6.16 evidence (`verify_m685_live_multiload.py --live`):
    - Synthetic model `CEMP_M685_MULTILOAD_20261114_162100_24D1BABA` (`fa59eed2-c80e-4016-a54d-4abac8c1ff38`).
    - Pre-solver readback gate `PASS`: `CO1` (`"1.35 * LC1 + 1.50 * LC2"`, `{1: 1.35, 2: 1.5}`), `CO2` (`"1.20 * LC1 + 0.90 * LC2 + 1.40 * LC3"`, `{1: 1.2, 2: 0.9, 3: 1.4}`), all 3 Load Cases, and all 3 Nodal Forces matched.
    - Solver: `COMPLETED`, `LINEAR_STATIC_ONLY`, `elapsed_ms = 6053`.
    - Analytical + Equilibrium verification `PASS` across all 5 loadings (`LC1`, `LC2`, `LC3`, `CO1`, `CO2`).
    - Linear superposition `RFEM(CO_k) == sum(factor_i * RFEM(LC_i))` `PASS` for both `CO1` and `CO2` (`max |Δuz| <= 5.96e-9 m`, `ΔN = 0.0 N`, `ΔRx = 0.0 N`, `ΔRz = 0.0 N`, `ΔMy = 0.0 N·m`).
    - Cleanup: `CLEANED` (`model_still_open = false`).
    - API usage: `core_requests_consumed = 20`, `service_requests_consumed = 11`, `dlubal_subscription` before/after `187 -> 187`.
- **Unit & Fault-Injection Tests:** `M685MultiLoadCombinationTests` (5 tests in `workers/rfem-python/tests/test_worker.py`) passing (`89/89` total Python tests passing).

---

## 9. M6.8.6 Update — Static Analysis Result Provenance & Engineering Verification Integration

- **Immutable Analysis Provenance (`crates/cemp-project/src/manifest.rs`):**
  - Added `AnalysisProvenanceRecord` (`cemp.analysis.provenance.v1`) and `LoadingFactorEntry`, capturing `project_id`, `manifest_sha256`, `rfem_model_name`, `rfem_model_guid`, `model_revision`, `model_sha256`, `rfem_version`, `dlubal_api_version`, `analysis_id`, `executed_at`, `load_case_ids`, `load_combination_ids`, `loading_factors`, `analysis_type`, `solver_status`, `result_units`, `result_bundle_sha256`, `source`, `created_at`, and canonical `record_sha256`. Missing fields remain explicitly `"UNKNOWN"` (never fabricated).
  - Backward-compatible `ArtifactManifest::analysis_records` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`) with deterministic `canonical_manifest_sha256()`, `register_analysis_record()` (rejecting tampered `record_sha256`, duplicate `analysis_id`, and stale `model_revision`), `detect_stale_analysis_records()`, and `verify_analysis_record()`.
- **Level 7 Engineering Verification Gate (`crates/cemp-structural/src/verification.rs`):**
  - Added `AnalysisProvenanceEvidence` + `AnalysisLoadingFactor` to `VerificationEvidenceContext` and mandatory Level 7 check `CHK-16-ANALYSIS-PROVENANCE-INTEGRITY`.
  - Verifies `record_sha256`, `project_id`, `model_revision`, `model_sha256`, `result_bundle_sha256`, `manifest_sha256`, `solver_status` (`COMPLETED`/`MOCK_COMPLETED`), non-empty `load_case_ids` and combination `loading_factors`, non-`UNKNOWN` `rfem_version`/`rfem_model_guid`, and canonical SI `result_units`.
  - Enforces `requires_human_review = true`: hash matches alone never grant `EngineeringChecked` (Level 7) without passing engineering checks and valid `HumanEngineeringReview`.
- **MCP & Python Integration (`apps/cemp-mcp`, `workers/rfem-python/lifecycle_acceptance.py`):**
  - Registered `cemp_rfem_analysis_provenance` (`create`, `verify`, `attach_to_manifest`, `detect_stale`).
  - Updated `cemp_structural_verify` (`run_structural_verification_workflow`) to auto-bind `expected_manifest_sha256` from `manifest.canonical_manifest_sha256()` when `manifest_file` is supplied.
  - Added `build_analysis_provenance_payload` and `compute_analysis_provenance_sha256` in `workers/rfem-python/lifecycle_acceptance.py` matching Rust canonical SHA-256.
- **Verification Evidence:**
  - `crates/cemp-project/src/manifest.rs` unit tests (`13 passed`), `crates/cemp-structural/tests/analysis_provenance_tests.rs` (`9 passed`), `apps/cemp-mcp/tests/structural_verification_test.rs` (`test_mcp_m686_analysis_provenance_roundtrip_and_auto_manifest_binding`), and `workers/rfem-python/tests/test_worker.py` (`91/91` Python tests passing).

---

## 10. M6.8.7 Update — End-to-End Regression, Reliability & Final Acceptance

- **Critical Audit 1 (`MOCK_COMPLETED` vs Production `EngineeringChecked`):**
  - Hardened `CHK-16-ANALYSIS-PROVENANCE-INTEGRITY` (`crates/cemp-structural/src/verification.rs`): `MOCK_COMPLETED`, `"UNKNOWN"`, `"FAILED"`, missing `SolverExecutionEvidence`, and `is_fake_solver = true` are all strictly rejected for production Level 7 `EngineeringChecked` promotion. Only `solver_status == "COMPLETED"` with `SolverLifecycleState::Completed` and `is_fake_solver == false` is accepted.
- **Critical Audit 2 (Manifest Hash Determinism & Non-Circular Hashing):**
  - Audited `ArtifactManifest::canonical_manifest_sha256()`: hashes `(manifest_version, project_id, project_revision, artifacts)` while excluding `created_at` and `analysis_records`, eliminating circular self-reference.
  - Verified in `crates/cemp-project/tests/manifest_test.rs` (`test_m687_manifest_hash_determinism_no_circular_ref_and_legacy_compat`): registering `analysis_records` leaves `canonical_manifest_sha256()` unchanged, tampering one record fails only that record without corrupting the manifest or sibling records, and legacy v1.0.0 manifests without `analysis_records` deserialize cleanly.
- **Critical Audit 3 (Load Case Only vs Load Combinations):**
  - Verified Load Case Only (`require_load_combinations = false`, `load_combination_ids = []`) promotes cleanly when valid (`CHK-07` + `CHK-16` Pass).
  - Hardened `CHK-16` to reject missing combination entries in `loading_factors`, empty factor lists, non-finite factors, non-existent `load_case_id` references, and inconsistent `loading_factors` when `load_combination_ids` is empty (`crates/cemp-structural/tests/engineering_acceptance_regression_tests.rs`).
- **Cross-Language Canonical Serialization:**
  - Verified Rust (`AnalysisProvenanceEvidence::compute_record_sha256`) and Python (`compute_analysis_provenance_sha256`) produce identical SHA-256 (`ae629082690cfa15a290a935f269b7bdffc5808db460124e3d58e66390948124`) on the shared Unicode/out-of-order-keys golden fixture `workers/rfem-python/tests/fixtures/analysis_provenance_golden.json`.
- **Live RFEM 6.16 + MCP Stdio End-to-End Acceptance:**
  - Environment: `RFEM 6.16.0006` (`6.16.0006.370.93dd93a295a`), `dlubal.api` `2.16.6.370`, Python `3.12.2`, `cemp-mcp` (30 tools).
  - Isolated synthetic model `CEMP_M685_MULTILOAD_20261114_170210_D92DCE74` (`d0004ab8-b4e5-4b5c-967f-78b9c0ceff15`): 10/10 readback checks, `COMPLETED` (`elapsed_ms = 6354`), 3/3 analytical/equilibrium checks, 2/2 linear superposition checks, `CLEANED` (`model_still_open = false`), `core_requests_consumed = 20`, `service_requests_consumed = 11`, `dlubal_subscription` `187 -> 187`.
  - Real `cemp-mcp` stdio session sealed `AnalysisProvenanceRecord` (`record_sha256 = 19f4ee4750c3135dda6db9af29771cba18da9e8a8d6814b564a9a4f4e4ad4729`, `manifest_sha256 = f880c947e710a891fb2b083d9426daf0bb4c2fb5b94163a98f995c90be10758f`), attached & verified against manifest, and detected stale record after revision bump.
- **Known Limitations:**
  - Modal Analysis and Time History add-ons remain `UNKNOWN` on this RFEM 6.16 environment because the API does not expose add-on entitlement flags; dynamic solver execution on live RFEM remains out of scope for M6.8.
  - M7 (Primavera P6), SAP2000, and ETABS remain future milestones.
