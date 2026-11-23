# Acceptance Record — Milestone M6.3.2: Live RFEM Scratch Model Acceptance

**Milestone:** M6.3.2 — Live RFEM Scratch Model Acceptance  
**Date:** 2026-11-12  
**Status:** **ACCEPTED** (Stage 1 Preview Accepted; Stage 2 Live Creation & 13-Category Readback `VERIFIED_MATCH`)
**Commit:** `b9351ca751d90918786ab31724556bede019fea8` (live execution verified)
**Branch:** `main`  
**Host Platform:** Windows 11 (x86_64)  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`) at `D:\Dlubal\RFEM 6.16\`, Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370  

---

## 1. Executive Summary

Milestone M6.3.2 represents the live application acceptance gate for RFEM 6 model creation, requiring real execution within an active RFEM 6 instance, exact-ModelId targeting, live closed-loop readback comparison, and measured Dlubal Core API request accounting.

Both stages of M6.3.2 have now been **ACCEPTED** with genuine live runtime evidence on the target RFEM 6.16 host:
- **Stage 1 (Read-Only Preview & Preflight):** **PASS / ACCEPTED** — documented in [`rfem-stage-1-preview-acceptance-m6.3.2.md`](rfem-stage-1-preview-acceptance-m6.3.2.md) (plan hash `dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6`, zero mutations, zero nonces consumed).
- **Stage 2 (Live Scratch Model Creation & Closed-Loop Readback Verification):** **PASS / ACCEPTED** — documented in [`rfem-stage-2-live-acceptance-m6.3.2.md`](rfem-stage-2-live-acceptance-m6.3.2.md). Model `CEMP_SCRATCH_M63_20261112` (`rfem_model_id: guid: "85b552ab-1309-424e-add8-3b5a71fe3be9"`) was created interactively via `cemp-rfem-harness --apply-live`, populated across all 13 structural categories, and closed-loop readback returned `VERIFIED_MATCH` (exit code `0`, `18` Core requests consumed, `3` Service requests consumed, `dlubal_subscription_counter_delta: 0`, preserved open in GUI via `PRESERVED_IN_GUI`).

Section 2 below preserves the initial pre-configuration audit snapshot from earlier on 2026-11-12 for full audit traceability.

---

## 2. Initial Pre-Configuration Preflight Snapshot (Historical, 2026-11-12)

The 7-point preflight verification was executed via `cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preflight-only` on 2026-11-12:

| # | Preflight Check | Expected Condition | Audit Result | Status |
|---|---|---|---|---|
| 1 | RFEM 6 Executable | Exists at `D:\Dlubal\RFEM 6.16\bin\RFEM6.exe` | Verified on disk (`installed: true`) | **PASS** |
| 2 | Python Environment | Bundled Python 3.12.2 at `D:\Dlubal\RFEM 6.16\bin\python.exe` | Verified functional | **PASS** |
| 3 | Dlubal API Package | `dlubal.api` importable | Verified available in bundled Python | **PASS** |
| 4 | RFEM Process State | `RFEM6.exe` active in process table | Process active (`process_running: true`) | **PASS** |
| 5 | gRPC Endpoint | Port 9000 reachable on loopback (`127.0.0.1`) | Port open and accepting connections (`grpc_port_reachable: true`) | **PASS** |
| 6 | API Key Configuration | `DLUBAL_API_KEY` present in execution environment | Not configured (`api_key_configured: false`) | **FAIL (BLOCKER)** |
| 7 | Approval Signing Key | `CEMP_RFEM_APPROVAL_KEY` present in execution environment | Not configured (`signing_key_configured: false`) | **FAIL (BLOCKER)** |

### Structured Preflight Output
```json
{
  "status": "BLOCKED",
  "preflight_passed": false,
  "blockers": [
    "Approval signing key not configured: Production approval signing key is unavailable. Configure CEMP_RFEM_APPROVAL_KEY in the environment or secret store. Mutation cannot proceed without an authenticated key.",
    "Dlubal API key is not configured",
    "RFEM health status is not READY (status: API_KEY_MISSING, details: RFEM 6 gRPC server is reachable, but no Dlubal API key is configured. Set DLUBAL_API_KEY or configure %LOCALAPPDATA%\\Dlubal\\api\\config.ini.)"
  ],
  "health": {
    "status": "API_KEY_MISSING",
    "installed": true,
    "rfem_executable": "D:\\Dlubal\\RFEM 6.16\\bin\\RFEM6.exe",
    "process_running": true,
    "grpc_port_reachable": true,
    "grpc_endpoint": "127.0.0.1:9000",
    "api_key_configured": false,
    "key_source": "NONE",
    "details": "RFEM 6 gRPC server is reachable, but no Dlubal API key is configured. Set DLUBAL_API_KEY or configure %LOCALAPPDATA%\\Dlubal\\api\\config.ini."
  },
  "python_exe": "D:\\Dlubal\\RFEM 6.16\\bin\\python.exe",
  "worker_script": "C:\\Users\\Berkay\\Desktop\\civil-engineering-mcp-platform\\workers/rfem-python/cemp_rfem_worker.py",
  "signing_key_configured": false
}
```
# Exit code: 2 (Fail-closed)

---

## 3. Implemented Test Harness

To ensure instant readiness once the operator starts RFEM and configures credentials, a dedicated, deterministic live verification harness was authored at:
[`workers/rfem-python/scripts/verify_live_scratch_model.py`](../../workers/rfem-python/scripts/verify_live_scratch_model.py)

Capabilities:
- **Benchmark Structural Plan:** Constructs a 2D steel portal frame ($6\,\text{m} \times 4\,\text{m}$, S235, IPE 200, 4 nodes, 3 lines, 3 members, 2 fixed supports, 1 member hinge, linear static analysis settings, permanent dead load, variable imposed load, ULS combination $1.35G + 1.50Q$, nodal horizontal force $15\,\text{kN}$, nodal moment $3.5\,\text{kN}\cdot\text{m}$, member distributed load $12\,\text{kN/m}$).
- **Preflight Enforcement:** Automatically checks all preflight criteria via `cemp-rfem-harness` / `verify_live_scratch_model.py` and exits with code 2 if blocked.
- **Explicit Authorization Gating:** Replaced deprecated single-step approval with a genuine two-stage safety gate (`--preview-only` followed by `--apply-live` requiring matching `--expected-plan-hash` and interactive confirmation).
- **Workflow Security & Replay Protection:** Orchestrated through genuine CEMP Rust workflows (`preview_rfem_model_workflow` -> `apply_rfem_model_workflow`) with HMAC-SHA256 token verification and atomic `ApprovalLedger` persistence.
- **Exact ModelId Readback:** Inspects the exact `ModelId` created by `Application.create_model`, avoiding active GUI model races.
- **Request Metering:** Measures Core and Service method calls and queries server-side subscription counters before and after mutation.
- **Model Lifecycle Inspection Policy (`PRESERVED_IN_GUI`):** Scratch models created during live verification are intentionally preserved open in the RFEM GUI for manual inspection and audit by the structural engineer, rather than automatically closed or deleted.

---

## 4. Acceptance Resolution Summary (2026-11-12)

All remediation preconditions were satisfied by the operator and verified end-to-end:
1. RFEM 6.16 Web Service / API enabled on `127.0.0.1:9000` with `DLUBAL_API_KEY` and `CEMP_RFEM_APPROVAL_KEY` configured in the operator environment.
2. Stage 1 executed cleanly via `cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preview-only --target-model-name CEMP_SCRATCH_M63_20261112` (`PREVIEW_READY`, plan hash `dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6`). See [`rfem-stage-1-preview-acceptance-m6.3.2.md`](rfem-stage-1-preview-acceptance-m6.3.2.md).
3. Stage 2 executed live via `cargo run -p cemp-mcp --bin cemp-rfem-harness -- --apply-live --target-model-name CEMP_SCRATCH_M63_20261112 --expected-plan-hash dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6` with operator confirmation phrase `CREATE CEMP_SCRATCH_M63_20261112 dad99b72`.
4. Closed-loop readback returned `VERIFIED_MATCH` (exit code `0`) across all 13 categories (`rfem_model_id: guid: "85b552ab-1309-424e-add8-3b5a71fe3be9"`), with model preserved open in GUI (`PRESERVED_IN_GUI`). See [`rfem-stage-2-live-acceptance-m6.3.2.md`](rfem-stage-2-live-acceptance-m6.3.2.md).

---

## 5. Gate Decision

**Gate Decision:** **M6.3.2 ACCEPTED — M6.4 UNBLOCKED.**
Milestone M6.3.2 live acceptance criteria are fully satisfied with tool-generated evidence on RFEM 6.16. Milestone M6.4 (Linear Static Analysis Execution & Solver Lifecycle) is now unblocked to proceed to live RFEM verification under separate operator authorization.
