# Acceptance Record — Milestone M6.4: Live RFEM Linear Static Analysis Execution & Solver Lifecycle

- **Milestone:** M6.4 — Linear Static Analysis Execution & Solver Lifecycle
- **Date:** 2026-11-12
- **Status:** **PASS / ACCEPTED**
- **Repository:** `berkaycari/civil-engineering-mcp-platform`
- **Branch:** `main`
- **Live Acceptance Base Commits:** `75c5542f01332867aba4280f9c936b7fa0bcc15f` -> `9c3787f152cb0569d72f71bd65f5098c023f09e8`
- **Host Platform:** Windows 11 (x86_64)
- **Target Application:** Dlubal RFEM 6.16 (`6.16.0006`, Trial), `D:\Dlubal\RFEM 6.16\bin\python.exe` (Python 3.12.2, `dlubal.api` 2.16.6.370), gRPC `127.0.0.1:9000`
- **Target Model:** `CEMP_SCRATCH_M63_20261112` (`ModelId` GUID `4f97ca73-98b6-409e-a469-ae86570b3868`)

---

## 1. Executive Summary

Milestone M6.4 is **ACCEPTED** following genuine end-to-end live solver execution against Dlubal RFEM 6.16.

Rather than stopping at mocked or offline preparation, live execution exercised and verified the complete spectrum of real RFEM 6 solver and gRPC session behaviors:

1. **Fail-Closed Target Resolution:** When `CEMP_SCRATCH_M63_20261112` was not open in RFEM 6 (`available: []`), `--preview-analysis` exited `2` with `MODEL_UNRESOLVED_ERR_MODEL_NOT_FOUND` (`0` Core calls, `1` Service call) without falling back to `get_active_model()`.
2. **Read-Only Analysis Preview:** Once open in RFEM 6, `--preview-analysis` resolved exact `ModelId` `4f97ca73-98b6-409e-a469-ae86570b3868`, verified baseline `has_results: false` (`NO_RESULTS_PRESENT`), consumed `0` Core requests (`3` Service requests), and produced canonical analysis plan hash `2c2400edf0aec896cfe69fc8995acee1baece8f15eca173455e38bd22b4d0506`.
3. **gRPC Single-Client Session Teardown Fix (`9c3787f`):** An initial `--analyze-live` attempt exposed RFEM 6.16's single-client lock (`RESOURCE_EXHAUSTED: Another client is already connected to the server.`, `0` Core consumed) caused by worker exit without calling `app.close_connection()`. Wrapping all five `Application(...)` sites in `try ... finally: _close_rfem_application(app)` and adding bounded handshake backoff (`ERR_RFEM_CLIENT_BUSY`) eliminated sequential-call contention.
4. **Truthful Live Calculation Failure (`FAILED`, Exit Code `9`):** Executing `--analyze-live` against the unlinked benchmark combination reported `FAILED` (`succeeded: false`, `has_results_before: false`, `has_results: false`, `execution_mode: "live"`, `is_fake_solver: false`, `1` Core consumed, `4` Service consumed, `elapsed_ms: 1016`) and progressed through `not_started -> preflight -> submitted -> running -> failed`. RFEM GUI Plausibility Check identified the root cause: `Load Combination No. 1` (`CO1 - ULS 1`) had no `Design Situation` (`DS1`) linked. Both automatic `DesignSituation` binding in `create_and_populate_model` and best-effort `ResultTable.ERRORS_AND_WARNINGS_TABLE` retrieval (`_fetch_errors_and_warnings_table`) were added to [`workers/rfem-python/client.py`](../../workers/rfem-python/client.py).
5. **Truthful Live Calculation Completion (`COMPLETED`, Exit Code `0`):** After assigning template `DS1` (`ULS (STR/GEO) - Permanent and transient`) to `CO1` in RFEM 6 GUI, clearing results (`has_results_before: false`), and saving `CEMP_SCRATCH_M63_20261112.rf6`, interactive `--analyze-live` solved cleanly (`elapsed_ms: 7075`), transitioned `not_started -> preflight -> submitted -> running -> completed`, confirmed `has_results: true`, consumed `1` Core / `4` Service calls with `is_fake_solver: false`, and matched RFEM 6 GUI equilibrium (`Deviation: 0.00 %` on X and Z forces, `max |u| = 26.7 mm`).

---

## 2. Live Execution Evidence

### 2.1 Stage A — Read-Only Analysis Preview (`0` Core Quota)

Command:

```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preview-analysis --target-model-name CEMP_SCRATCH_M63_20261112
```

Observed output highlights:

- `status`: `"ANALYSIS_PREVIEW_READY"` (exit code `0`)
- `expected_model_id`: `"4f97ca73-98b6-409e-a469-ae86570b3868"`
- `analysis_plan_hash`: `"2c2400edf0aec896cfe69fc8995acee1baece8f15eca173455e38bd22b4d0506"`
- `confirmation_phrase`: `"ANALYZE CEMP_SCRATCH_M63_20261112 4f97ca73 2c2400ed"`
- `observation.model_found`: `true`
- `observation.has_results`: `false` (`"NO_RESULTS_PRESENT"`)
- `observation.core_requests_attempted / consumed / failed`: `0 / 0 / 0`
- `observation.service_requests_attempted / consumed / failed`: `3 / 3 / 0`
- `observation.dlubal_subscription_requests_before / after / delta`: `130 / 130 / 0`

### 2.2 Stage B — Live Solver Plausibility Failure (`FAILED`, Exit Code `9`)

Command & operator confirmation:

```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --analyze-live --target-model-name CEMP_SCRATCH_M63_20261112 --expected-model-id 4f97ca73-98b6-409e-a469-ae86570b3868 --expected-plan-hash 2c2400edf0aec896cfe69fc8995acee1baece8f15eca173455e38bd22b4d0506
# Confirmed with: ANALYZE CEMP_SCRATCH_M63_20261112 4f97ca73 2c2400ed
```

Observed output highlights:

- `operation_id`: `"op-rfem-analysis-d4cba2ce-8411-4994-ba00-249b97431f13"`
- `correlation_id`: `"corr-rfem-analysis-e14a90d2-e7d5-45e4-b989-8f5614ed6957"`
- `status`: `"FAILED"` (`lifecycle_state`: `"failed"`, exit code `9`)
- `succeeded`: `false`, `has_results_before`: `false`, `has_results`: `false`
- `execution_mode`: `"live"`, `is_fake_solver`: `false`
- `elapsed_ms`: `1016`
- `core_requests_attempted / consumed / failed`: `1 / 1 / 0`
- `service_requests_attempted / consumed / failed`: `4 / 4 / 0`
- `dlubal_subscription_requests_before / after / delta`: `130 / 130 / 0`
- `lifecycle_history`: `not_started -> preflight -> submitted -> running -> failed`
- RFEM GUI Plausibility Check inspection (0 API quota): `Load Combination No. 1` (`CO1 - ULS 1`), `Design Situation = ??`, `"Please enter an object."`

### 2.3 Stage C — Live Solver Completion (`COMPLETED`, Exit Code `0`)

After assigning template `DS1` (`ULS (STR/GEO) - Permanent and transient`) to `CO1` in RFEM 6 GUI, clearing results via `Results -> Delete All Results`, and saving `CEMP_SCRATCH_M63_20261112.rf6`:

Command & operator confirmation:

```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --analyze-live --target-model-name CEMP_SCRATCH_M63_20261112 --expected-model-id 4f97ca73-98b6-409e-a469-ae86570b3868 --expected-plan-hash 2c2400edf0aec896cfe69fc8995acee1baece8f15eca173455e38bd22b4d0506
# Confirmed with: ANALYZE CEMP_SCRATCH_M63_20261112 4f97ca73 2c2400ed
```

Observed output highlights:

- `operation_id`: `"op-rfem-analysis-e9eea839-d285-42ff-841e-58251af2e7ea"`
- `correlation_id`: `"corr-rfem-analysis-f80afd50-4bb4-4ff3-9386-df305b526970"`
- `status`: `"COMPLETED"` (`lifecycle_state`: `"completed"`, exit code `0`)
- `succeeded`: `true`, `has_results_before`: `false`, `has_results`: `true`
- `execution_mode`: `"live"`, `is_fake_solver`: `false`
- `elapsed_ms`: `7075`
- `core_requests_attempted / consumed / failed`: `1 / 1 / 0`
- `service_requests_attempted / consumed / failed`: `4 / 4 / 0`
- `dlubal_subscription_requests_before / after / delta`: `144 / 144 / 0`
- `lifecycle_history`: `not_started -> preflight -> submitted -> running -> completed`
- RFEM 6 GUI Summary visual cross-check (`CO1 - ULS 1`): `max |u| = 26.7 mm`, `min |u| = 0.0 mm`, `Sum of loads in X = 15.00 kN` vs `Sum of support forces in X = 15.00 kN` (`Deviation: 0.00 %`), `Sum of loads in Z = -122.43 kN` vs `Sum of support forces in Z = -122.43 kN` (`Deviation: 0.00 %`).

---

## 3. Verified Implementation & Quality Gates

- **Worker & Workflow Components:**
  - `crates/cemp-structural/src/solver.rs`: 11-state `SolverLifecycleState` machine and structured diagnostics.
  - `workers/rfem-python/client.py`, `protocol.py`, `cemp_rfem_worker.py`: Exact `ModelList.model_info[].name`/`.guid` resolution -> `ModelId(guid=...)`, deterministic session teardown (`_close_rfem_application`), `CoreRequestMeter` telemetry, `has_results_before` / `has_results` verification, read-only `rfem.analysis.reconcile`, `DesignSituation` auto-binding in `create_and_populate_model`, and best-effort `ResultTable.ERRORS_AND_WARNINGS_TABLE` reading on calculation failure.
  - `apps/cemp-mcp/src/workers/rfem.rs`, `workflows/rfem.rs`, `workers/rfem_harness_bin.rs`, `tools.rs`, `lib.rs`: Plan-bound HMAC `RfemAnalysisApprovalToken`, isolated `analysis-<uuid>` nonces in `ApprovalLedger`, `AnalysisOperationLedger` duplicate-retry guard, MCP tools (`cemp_rfem_analysis_preview`, `cemp_rfem_analysis_run`, `cemp_rfem_analysis_reconcile`), and interactive `--preview-analysis` / `--analyze-live` / `--reconcile-analysis` CLI gates.
- **Automated Verification Suites (Re-run after final edits):**
  - `cargo fmt --all -- --check`: PASS
  - `cargo clippy --workspace --all-targets -- -D warnings`: PASS
  - `cargo check --workspace --all-targets`: PASS
  - `cargo test --workspace --all-targets`: PASS (`0` failed)
  - `cargo test --workspace --release`: PASS (`0` failed)
  - `D:\Dlubal\RFEM 6.16\bin\python.exe -m unittest discover -s workers/rfem-python/tests -v`: PASS (`52` tests)
  - `git diff --check`: PASS

---

## 4. Known Scope & Next Milestone Handoff (M6.5)

- **Synchronous RPC Behavior:** `dlubal.api.rfem.Application.calculate_all()` / `calculate_specific()` are synchronous blocking RPCs without intermediate progress callbacks (`Submitted -> Running` spans the RPC call).
- **Subscription Counter Observation:** As also noted in M6.3.2, `SubscriptionInfo.api_requests_count` did not increment synchronously during individual calls (`delta: 0`), so client-side `CoreRequestMeter` remains the authoritative per-operation Core/Service counter.
- **M6.5 Readiness:** The solved `CEMP_SCRATCH_M63_20261112.rf6` model is saved with live results and verified GUI equilibrium (`Sum X = 15.00 kN`, `Sum Z = -122.43 kN`), unblocking **M6.5 — Results Extraction and Verification**.
