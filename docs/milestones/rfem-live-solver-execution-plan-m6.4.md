# M6.4 — Live RFEM Solver Execution Plan & Hardening Summary

**Milestone:** M6.4 — Linear Static Analysis Execution & Solver Lifecycle  
- **Target Application:** Dlubal RFEM 6.16 (`dlubal.api` 2.16.6.370)
- **Target Model:** `CEMP_SCRATCH_M63_20261112`
- **Verified Live ModelId GUIDs:** `85b552ab-1309-424e-add8-3b5a71fe3be9` (initial M6.3.2), `4f97ca73-98b6-409e-a469-ae86570b3868` (M6.4 live execution)
- **Status:** **ACCEPTED** ([Live Solver Acceptance Record](rfem-live-solver-acceptance-m6.4.md))

---

## 1. Objective & Safety Guarantees

M6.3.2 created and verified `CEMP_SCRATCH_M63_20261112` (`85b552ab-1309-424e-add8-3b5a71fe3be9`) in live RFEM 6.16 (`PRESERVED_IN_GUI`).  
This document defines the hardened solver workflow and operator authorization procedure for running the first live finite-element calculation (`rfem.analysis.run`) against that exact model without silently altering geometry, falling back to an unrelated active model, misreporting failure telemetry, or issuing automatic calculation retries.

---

## 2. Hardening Fixes Implemented Before Live Execution

### 2.1 Exact Target Model Resolution (`ModelList.model_info[].name` / `.guid`)
Inspected installed `dlubal.api.common.common_messages_pb2.ModelList` and `dlubal.api.common.model_id_pb2.ModelId`:
- Real `ModelList` exposes `.model_info` (where each `ModelInfo` carries `.name`, `.guid`, `.path`).
- Real `ModelId` uses `.guid` (not `.value`).
- Previous `client.py` code checked nonexistent `model_information` / `model_name` / `model_id` / `.value`, causing silent fallback to `app.get_active_model()`.
- `workers/rfem-python/client.py` now resolves `target_model_name` / `expected_model_id` via `_resolve_target_model(...)`, constructs `rfem.ModelId(guid=...)`, cross-checks `app.get_model_main_parameters(target_model)`, and **fails closed** with `ERR_MODEL_NOT_FOUND`, `ERR_MODEL_ID_MISMATCH`, `ERR_AMBIGUOUS_TARGET_MODEL`, `ERR_MODEL_LIST_FAILED`, or `ERR_TARGET_MODEL_REQUIRED` without ever touching `get_active_model()` when explicit identity is provided.

### 2.2 Truthful `is_fake_solver` & Error/Timeout Telemetry
- `run_rfem_analysis_workflow` captures execution mode up front (`CEMP_TEST_MOCK_SOLVER=1` -> `"mock"`, otherwise `"live"`) and reads `execution_mode` + `is_fake_solver` from both Python success reports and `RfemClientError.details`.
- Live failures, timeouts, and preflight rejections always report `"execution_mode": "live"` and `is_fake_solver: false` (eliminating the previous hardcoded `is_fake_solver: true` error branch).
- `run_analysis` instruments every Dlubal gRPC call with `CoreRequestMeter`, recording Core vs Service attempts/successes/failures and `SubscriptionInfo.api_requests_count` before/after/delta across both success and failure paths.
- Pre-solve baseline `has_results_before` is recorded before calculation and distinguished from post-solve `has_results`.

### 2.3 `dlubal.api` RPC Behavior & Quota / Subscription Accounting Notes
Direct inspection of `dlubal.api.rfem.Application` shows:
- `calculate_all(*, skip_warnings: bool, model_id: ModelId | None = None) -> OperationResult` (`succeeded`, `data`, `message`) is a **blocking synchronous RPC** with no intermediate progress streaming callbacks. `SolverLifecycleState::Submitted -> Running` wraps execution of this synchronous RPC and is documented in `RfemAnalysisRunReport.synchronous_rpc_observation_note`.
- `calculate_specific(*, loadings: Iterable[ObjectId] | None = None, skip_warnings: bool, model_id: ModelId | None = None) -> OperationResult`.
- `has_results(*, loading: ObjectId | None = None, model_id: ModelId | None = None) -> BoolValue` (`value`).
- `get_subscription_info() -> SubscriptionInfo` (`api_requests_count`, `api_requests_limit`, `subscription_plan`).
  - **Observed M6.3.2 Note:** During live M6.3.2 Stage 2, CEMP's local `CoreRequestMeter` recorded `18` Core calls attempted/consumed (`0` failed) and `3` Service calls attempted/consumed (`0` failed), whereas `SubscriptionInfo.api_requests_count` remained `46 -> 46` (`delta = 0`). Therefore CEMP treats `CoreRequestMeter` as the authoritative client-side call counter and reports `dlubal_subscription_requests_before/after/delta` transparently as observed without assuming synchronous counter increments.

### 2.4 Outcome Mapping, Timeout/Connection-Loss & Read-Only Reconciliation
- High-level status and formal `SolverLifecycleState` are aligned:
  - `succeeded && has_results` -> `COMPLETED` / `Completed`
  - `succeeded && !has_results` -> `RESULTS_UNAVAILABLE` / `ResultsUnavailable` (with `results_not_available` diagnostic)
  - `!succeeded` -> `FAILED` / `Failed` (with structured diagnostics parsed from RFEM message & warnings)
  - Pre-calculation worker preflight errors -> `Submitted -> Failed`
  - Timeout or connection loss -> `Running -> TimedOut`/`ConnectionLost -> ReconciliationRequired`
- `rfem.analysis.reconcile` (`reconcile_analysis` / `reconcile_rfem_analysis_workflow`) executes **0 Core calls**, querying only model identity reachability and `has_results()`, and never retries `calculate_all` or `calculate_specific`.
- `AnalysisOperationLedger` (`.cemp/rfem_analysis_ledger.json`) blocks duplicate calculation submissions with `ERR_UNRESOLVED_ANALYSIS_OPERATION` whenever an operation remains in-flight or unresolved (`ReconciliationRequired` / `TimedOut` / `ConnectionLost`) until explicitly reconciled.

### 2.5 Plan-Bound HMAC Approval & Interactive Operator Gate
- `preview_rfem_analysis_workflow` generates a canonical SHA-256 `analysis_plan_hash` and `RfemAnalysisApprovalToken` (`cemp-rfem-analysis-approval-v1`) with an isolated `analysis-<uuid>` nonce domain distinct from M6.3.2 model-creation nonces.
- `run_rfem_analysis_workflow` rejects `approved: true` without a valid plan-bound token and consumes single-use nonces atomically in `ApprovalLedger`.
- `cemp-rfem-harness` provides `--preview-analysis`, `--analyze-live`, and `--reconcile-analysis` with non-interactive TTY blocking (exit 5), plan-hash verification (exit 4), and explicit interactive confirmation phrase:
  `ANALYZE <MODEL_NAME> <GUID_PREFIX> <HASH_PREFIX>`

---

## 3. Authorized Live Execution Procedure (Operator Only)

> [!IMPORTANT]
> CEMP does **not** run live solver calculations autonomously. The operator executes the preview first (read-only, 0 Core calls) and then interactively confirms `--analyze-live`.

### Step 1 — Read-Only Analysis Preview (0 Core Quota)
Verify RFEM 6.16 is open on `127.0.0.1:9000` with `CEMP_SCRATCH_M63_20261112` loaded and both `DLUBAL_API_KEY` and `CEMP_RFEM_APPROVAL_KEY` set in the terminal:

```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preview-analysis --target-model-name CEMP_SCRATCH_M63_20261112 --expected-model-id 85b552ab-1309-424e-add8-3b5a71fe3be9
```

Inspect the printed JSON:
- `observation.reachable == true`, `observation.model_found == true`, `observation.rfem_model_id == "85b552ab-1309-424e-add8-3b5a71fe3be9"`
- Copy `analysis_plan_hash`, `confirmation_phrase`, and `analyze_command`.

### Step 2 — Interactive Live Solver Execution (1 Core Quota)
Run the printed `--analyze-live` command and type the exact `ANALYZE CEMP_SCRATCH_M63_20261112 85b552ab <HASH_PREFIX>` confirmation phrase when prompted:

```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --analyze-live --target-model-name CEMP_SCRATCH_M63_20261112 --expected-model-id 85b552ab-1309-424e-add8-3b5a71fe3be9 --expected-plan-hash <ANALYSIS_PLAN_HASH>
```

### Step 3 — Anticipated Physical Outcome (Benchmark Portal Frame Geometry)
Notice the benchmark portal frame (`CEMP_SCRATCH_M63_20261112`) includes a hinged top on Column 3 (`node_3` pin + member hinge `my=free, mz=free`), which is documented in [`rfem-offline-solver-lifecycle-preparation-m6.4.md`](rfem-offline-solver-lifecycle-preparation-m6.4.md) for possible local torsional zero-pivot singularity ($\det \mathbf{K} = 0$, Column 3 $\phi_Z$) under 1st-order 3D linear static theory.
- **Both outcomes are valid engineering truths:** whether RFEM 6 returns `COMPLETED` (`has_results=true`) or `FAILED` (`NumericalSingularity` / `GeometricInstability`), CEMP reports the exact solver output, `has_results_before`/`has_results`, diagnostics, `is_fake_solver: false`, and Core/Service telemetry faithfully without modifying the benchmark model.
- If a timeout or connection drop occurs, inspect read-only via:
  ```powershell
  cargo run -p cemp-mcp --bin cemp-rfem-harness -- --reconcile-analysis --target-model-name CEMP_SCRATCH_M63_20261112 --expected-model-id 85b552ab-1309-424e-add8-3b5a71fe3be9
  ```

