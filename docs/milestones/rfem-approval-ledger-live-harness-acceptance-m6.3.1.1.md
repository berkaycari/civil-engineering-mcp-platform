# Acceptance Record — Milestone M6.3.1.1: Approval Ledger & Live Acceptance Harness Hardening

**Milestone:** M6.3.1.1 — Approval Ledger & Live Acceptance Harness Hardening  
**Date:** 2026-11-12  
**Status:** Accepted  
**Commit:** `ca4bc74e332bdfefb763ade7149db598b435ba59` (`fix(rfem): harden approval persistence and live test harness`)
**Branch:** `main`  
**Host Platform:** Windows 11 (x86_64)  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`) at `D:\Dlubal\RFEM 6.16\`, Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370  

---

## 1. Executive Summary

Milestone M6.3.1.1 is a dedicated corrective and hardening milestone addressing the remaining security, authorization, cross-process persistence, request accounting, and test harness gaps identified following the initial M6.3.1 implementation.

### Key Hardening Deliverables:

1. **Fail-Closed Persistent Approval Ledger:**
   - Replaced fragile non-atomic file writes with a structured schema (`ApprovalLedgerSchema`, version 1, ledger ID `cemp.rfem.approval_ledger`).
   - Integrated kernel-enforced cross-process file locking via native Windows `OpenOptionsExt::share_mode(0)` (`dwShareMode = 0` preventing concurrent write/read access by any other process) with a 5-second retry loop and backoff.
   - Crash-safe atomic persistence: writes new state to `.cemp/rfem_approval_ledger.json.tmp.<uuid>`, flushes, executes `sync_all()`, drops file handle, and renames atomically to target.
   - Strict fail-closed error handling: reading corrupt JSON, unsupported schema versions, or mismatched ledger identities immediately rejects mutation operations and preserves the corrupt file on disk without wiping or resetting replay history.
   - Nonce format validation: rejects empty, whitespace, short (< 16 chars), excessively long (> 128 chars), control characters, and path-traversal tokens (`../`).

2. **Signing Key Isolation & Release Guard:**
   - Eliminated `CEMP_TEST_APPROVAL_KEY` environment variable bypass from production paths.
   - In release builds (`#[cfg(not(debug_assertions))]`), test key overrides fail closed.
   - Removed hardcoded debug fallback material; all production and test signing keys require a minimum of 32 bytes.
   - If `CEMP_RFEM_APPROVAL_KEY` is unavailable in production, `get_approval_signing_key()` strictly fails closed before initiating preview or mutation workflows.

3. **Human Approval Trust Boundary Clarification:**
   - Formalized the trust boundary between the MCP client host and CEMP server: in stdio architecture, the client (IDE/UI) is the approval authority; the server cannot independently display native dialogs.
   - Isolated and enforced three independent gating mechanisms:
     1. Client authorization gate (`approved: true` + optional `client_authorization_reference`).
     2. Cryptographic HMAC-SHA256 signature verification over canonical model hash and mutation parameters.
     3. Persistent single-use nonce ledger consumption.
   - Verified that no single control (e.g. `approved: true` alone) can bypass cryptographic verification or nonce consumption.

4. **Accurate Request Accounting & Partial Failure Capture:**
   - Enhanced `CoreRequestMeter` to track method attempts, successes, and failures separately for both Core and Service API calls.
   - Wrapped `create_model`, `set_base_data`, `get_model_main_parameters`, `get_object_id_list`, and batch fetches in error-handling blocks recording failed calls prior to re-raising exceptions.
   - Exposed attempted, succeeded, and failed request counts in `RfemModelApplyReport` along with `dlubal_subscription_counter_delta` (reported as `None` when counters are unavailable, never misleadingly as `0`).

5. **Standalone Rust Diagnostic & Acceptance Harness (`cemp-rfem-harness`):**
   - Implemented `cemp-rfem-harness` binary in `apps/cemp-mcp/src/workers/rfem_harness_bin.rs`.
   - Executes preflight diagnostics verifying Python interpreter, worker script, signing key, and RFEM gRPC health. Exits code 2 if blocked.
   - Enforces `--approve-live-creation` gate; exits code 3 if unapproved.
   - When approved, generates the canonical portal frame benchmark, runs `preview_rfem_model_workflow`, logs quota estimations, and applies mutation via `apply_rfem_model_workflow`.
   - Updated `workers/rfem-python/scripts/verify_live_scratch_model.py` to delegate directly to `cemp-rfem-harness`, eliminating duplicate/bypass Python creation logic.

6. **Preserved Scratch Model Lifecycle Policy (`PRESERVED_IN_GUI`):**
   - Removed misleading automatic cleanup claims.
   - Established the strict policy that live scratch models are left open in the RFEM GUI for structural engineers to visually inspect and audit geometry, boundary conditions, cross-sections, and loads.

7. **Strict Milestone Gate Enforcement:**
   - M6.3.2 remains **BLOCKED** due to live RFEM GUI process and API key unavailability.
   - M6.4 remains **Planned** and will not start until M6.3.2 is unblocked and completed in a future live session.

---

## 2. Test & Verification Evidence

### 2.1 Rust Quality Gates

#### Formatting Check:
```powershell
cargo fmt --check
# Status: PASSED (clean, 0 diffs)
```

#### Clippy Workspace Gate:
```powershell
cargo clippy --workspace --all-targets -- -D warnings
# Status: PASSED (0 warnings, 0 errors)
```

#### Integration Test Suite (`apps/cemp-mcp/tests/rfem_worker_test.rs`):
```text
running 27 tests
test test_rfc4231_hmac_sha256_vector_1 ... ok
test test_approval_token_tampering_and_clock_skew ... ok
test test_parse_python_operation_response ... ok
test test_locate_python_and_worker_script ... ok
test test_approval_ledger_rejects_empty_or_malformed_nonces ... ok
test test_rfem_model_preview_workflow_rejects_empty_target_or_invalid_model ... ok
test test_rfem_model_preview_workflow_generates_token ... ok
test test_rfem_model_apply_enforces_approval_and_token_integrity ... ok
test test_rfem_worker_spec_validation ... ok
test test_rfem_workflows_reject_non_loopback_endpoints ... ok
test test_untrusted_approved_boolean_alone_cannot_authorize_mutation ... ok
test test_validate_rfem_endpoint ... ok
test test_approval_ledger_fails_closed_on_corrupt_json ... ok
test test_approval_token_replay_attack_prevention ... ok
test test_approval_ledger_fails_closed_on_unsupported_version_or_id ... ok
test test_approval_ledger_concurrent_consumption ... ok
test test_approval_ledger_persistence_across_restart ... ok
test test_independent_rfem_model_property_verification ... ok
test test_rfem_application_info_mock_execution ... ok
test test_rfem_application_info_unreachable_when_not_running ... ok
test test_rfem_health_workflow_execution ... ok
test test_rfem_inspect_model_mock_workflow ... ok
test test_rfem_inspect_model_unreachable_when_not_running ... ok
test test_rfem_model_apply_mock_workflow_execution ... ok
test test_signing_key_fails_closed_when_invalid ... ok
test test_signing_key_fails_closed_without_configuration ... ok
test test_rfem_secret_redaction_in_health_report ... ok

test result: ok. 27 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.68s
```

### 2.2 Python Worker Unit Test Suite
```text
Ran 27 tests in 0.237s
OK
```

### 2.3 Standalone Harness Preflight Diagnostics (`cemp-rfem-harness`) (Historical Run: 2026-11-12T17:35:48+03:00)
```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preflight-only
```
Output:
```json
{
  "approved": false,
  "blockers": [
    "Approval signing key not configured: Production approval signing key is unavailable. Configure CEMP_RFEM_APPROVAL_KEY in the environment or secret store. Mutation cannot proceed without an authenticated key.",
    "RFEM 6 process (RFEM6.exe) is not running",
    "gRPC port 9000 is not reachable on host 127.0.0.1",
    "Dlubal API key is not configured",
    "RFEM health status is not READY (status: PROCESS_NOT_RUNNING, details: RFEM 6 is installed, but the RFEM6.exe process is not currently running. Please launch RFEM 6.)"
  ],
  "health": {
    "api_key_configured": false,
    "details": "RFEM 6 is installed, but the RFEM6.exe process is not currently running. Please launch RFEM 6.",
    "grpc_endpoint": "127.0.0.1:9000",
    "grpc_port_reachable": false,
    "installed": true,
    "key_source": "NONE",
    "process_running": false,
    "rfem_executable": "D:\\Dlubal\\RFEM 6.16\\bin\\RFEM6.exe",
    "status": "PROCESS_NOT_RUNNING"
  },
  "preflight_passed": false,
  "python_exe": "D:\\Dlubal\\RFEM 6.16\\bin\\python.exe",
  "signing_key_configured": false,
  "status": "BLOCKED",
  "worker_script": "C:\\Users\\Berkay\\Desktop\\civil-engineering-mcp-platform\\workers/rfem-python/cemp_rfem_worker.py"
}
# Exit code: 2 (Fail-closed)
```

---

## 3. Milestone Gate Status

- **M6.3.1.1 (Approval Ledger & Live Acceptance Harness Hardening):** ACCEPTED.
- **M6.3.2 (Live RFEM Scratch Model Acceptance):** BLOCKED (RFEM GUI process and API key unavailable on host).
- **M6.4 (Linear Static Analysis Execution & Solver Lifecycle):** PLANNED (Halted at M6.3.2 gate).
