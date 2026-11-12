# Acceptance Record — Milestone M6.3.1.2: Staged Approval & Truthful Live Acceptance Harness

**Milestone:** M6.3.1.2 — Staged Approval & Truthful Live Acceptance Harness  
**Date:** 2026-11-12  
**Status:** Accepted  
**Commit:** `0e82b2a4df77319debbff301b2b51773fd28edff` (`fix(rfem): stage live approval and verification gates`)
**Branch:** `main`  
**Host Platform:** Windows 11 (x86_64)  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`) at `D:\Dlubal\RFEM 6.16\`, Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370  

---

## 1. Executive Summary

Milestone M6.3.1.2 establishes a genuine, plan-specific two-stage safety gate for the CEMP RFEM acceptance harness (`cemp-rfem-harness`), replacing the single-step `--approve-live-creation` flag.

The previous harness design executed preflight, preview, and apply consecutively under a single `--approve-live-creation` flag. This created a safety vulnerability where an operator could inadvertently authorize model mutations before inspecting the generated plan, target model name, cross-section/boundary properties, and estimated Core API quota.

Under M6.3.1.2, model creation is strictly decoupled into distinct, sequential operational stages:
1. **Stage 1 (Preflight & Non-Mutating Preview):**
   The operator runs `--preview-only --target-model-name <NAME>` (or `--preflight-only`). The harness executes preflight checks, builds the canonical benchmark model, computes the deterministic SHA-256 plan hash, and outputs a complete non-secret JSON report. It never invokes apply, never starts a mutation worker, and never consumes approval tokens or ledger nonces.
2. **Stage 2 (Separate Plan-Specific Live Apply):**
   The operator runs `--apply-live --target-model-name <NAME> --expected-plan-hash <HASH>`. The harness re-validates preflight, regenerates the plan, strictly verifies that the expected plan hash matches the regenerated plan hash (fail-closed exit 4 on mismatch), verifies interactive terminal execution (`std::io::stdin().is_terminal()`, exit 5 if piped/non-interactive), prompts for an exact confirmation phrase (`CREATE <NAME> <HASH_PREFIX>`, exit 6 on mismatch), and applies the mutation with honest exit code classification.

---

## 2. Technical Implementation Details

### 2.1 Staged Harness CLI Modes & Exit Codes

The harness binary at `apps/cemp-mcp/src/workers/rfem_harness_bin.rs` implements mutually exclusive modes:

| Mode / Argument | Description | Exit Code | Outcome / Status |
|---|---|---|---|
| `--preflight-only` | Validates host environment, RFEM GUI process, loopback gRPC, API key, signing key, and Python runtime. | `0` or `2` | `0` (`PREFLIGHT_PASSED`), `2` (`BLOCKED`) |
| `--preview-only --target-model-name <NAME>` | Runs preflight and generates non-mutating preview JSON with SHA-256 plan hash and model summary. | `0`, `2`, or `3` | `0` (`PREVIEW_READY`), `2` (`BLOCKED`), `3` (Missing `--target-model-name`) |
| `--apply-live --target-model-name <NAME> --expected-plan-hash <HASH>` | Verifies plan hash, checks interactive TTY, demands typed confirmation, and applies model mutation. | `0`, `1`, `4`, `5`, `6`, `7`, `8` | See truthful outcome mapping below |
| `--approve-live-creation` | **DEPRECATED.** Rejected immediately with migration instructions. | `3` | `BLOCKED — DEPRECATED FLAG` |

### 2.2 Truthful Apply Outcome Classification

When `--apply-live` is executed, results are mapped without optimistic assumptions:
- **Exit Code 0 (`VERIFIED_MATCH`):** Readback inspection matches approved plan across all structural entities within tolerance.
- **Exit Code 4 (`BLOCKED — PLAN HASH MISMATCH`):** Supplied `--expected-plan-hash` does not match the regenerated model hash.
- **Exit Code 5 (`BLOCKED — INTERACTIVE TERMINAL REQUIRED`):** Standard input is not an interactive terminal (`!std::io::stdin().is_terminal()`).
- **Exit Code 6 (`BLOCKED — CONFIRMATION MISMATCH`):** Operator input does not match `CREATE <NAME> <HASH_PREFIX>`.
- **Exit Code 7 (`DISCREPANCY_DETECTED`):** Readback verification detected property or topological discrepancies. Never reported as success.
- **Exit Code 8 (`RECONCILIATION_REQUIRED`):** Batch object creation failed after model was created (`ERR_MODEL_MUTATE_PARTIAL_FAILURE`).
- **Exit Code 1 (`WORKFLOW_FAILED` / `OPERATION_FAILED`):** General workflow or network failure.

### 2.3 Shared Helper Library (`cemp-mcp::workflows::rfem`)

Exported pure functions in `apps/cemp-mcp/src/workflows/rfem.rs`:
- `build_harness_preview_details`: Constructs preview JSON without leaking secret keys, HMAC signatures, or token secrets.
- `validate_harness_plan_hash`: Case-insensitive, trimmed comparison between expected and actual plan SHA-256 hashes.
- `build_confirmation_phrase`: Formats `CREATE <TARGET_MODEL_NAME> <HASH_PREFIX>` using the first 8 characters of the plan hash.
- `verify_confirmation_phrase`: Verifies trimmed operator input matches canonical confirmation phrase.
- `classify_apply_outcome`: Pure mapper converting `Result<RfemModelApplyReport, RfemWorkflowError>` to `(&'static str, i32)`.

### 2.4 Audit Metadata Semantics

Docstrings on `RfemModelApplyParams.client_authorization_reference` and `RfemModelApplyParams.approved` were updated to explicitly document the trust boundary:
`client_authorization_reference` is audit metadata providing provenance (ticket ID, session ID) and does not independently authenticate the human operator. In CLI mode, interactive terminal confirmation is the authority; in MCP server mode, the client host approval + cryptographic HMAC token + persistent nonce ledger enforce authorization.

### 2.5 Python Wrapper Update (`verify_live_scratch_model.py`)

[`workers/rfem-python/scripts/verify_live_scratch_model.py`](../../workers/rfem-python/scripts/verify_live_scratch_model.py) was updated:
- Accepts `--preflight-only`, `--preview-only`, and `--apply-live` (with `--target-model-name` and `--expected-plan-hash`).
- Rejects `--approve-live-creation` with exit code 3 and migration instructions.
- Forwards execution directly to `cargo run -p cemp-mcp --bin cemp-rfem-harness -- ...`.

---

## 3. Verification & Quality Gates

### 3.1 Cargo Test Suite
```powershell
cargo test -p cemp-mcp --test rfem_worker_test
```
Output:
```text
running 34 tests
test test_harness_confirmation_phrase_verification ... ok
test test_harness_classify_apply_outcome ... ok
test test_harness_plan_hash_validation ... ok
test test_approval_token_tampering_and_clock_skew ... ok
test test_locate_python_and_worker_script ... ok
test test_parse_python_operation_response ... ok
test test_rfc4231_hmac_sha256_vector_1 ... ok
test test_approval_ledger_rejects_empty_or_malformed_nonces ... ok
test test_approval_ledger_fails_closed_on_corrupt_json ... ok
test test_approval_token_replay_attack_prevention ... ok
test test_approval_ledger_persistence_across_restart ... ok
test test_approval_ledger_concurrent_consumption ... ok
test test_approval_ledger_fails_closed_on_unsupported_version_or_id ... ok
test test_harness_plan_hash_deterministic_across_previews ... ok
test test_rfem_model_preview_workflow_rejects_empty_target_or_invalid_model ... ok
test test_rfem_workflows_reject_non_loopback_endpoints ... ok
test test_harness_preview_details_structure_and_no_secrets ... ok
test test_rfem_worker_spec_validation ... ok
test test_validate_rfem_endpoint ... ok
test test_untrusted_approved_boolean_alone_cannot_authorize_mutation ... ok
test test_harness_cli_flags_and_deprecated_approval ... ok
test test_independent_rfem_model_property_verification ... ok
test test_preview_only_never_consumes_approval_nonce ... ok
test test_rfem_application_info_mock_execution ... ok
test test_rfem_application_info_unreachable_when_not_running ... ok
test test_rfem_health_workflow_execution ... ok
test test_rfem_inspect_model_mock_workflow ... ok
test test_rfem_inspect_model_unreachable_when_not_running ... ok
test test_rfem_model_apply_enforces_approval_and_token_integrity ... ok
test test_rfem_model_apply_mock_workflow_execution ... ok
test test_rfem_model_preview_workflow_generates_token ... ok
test test_signing_key_fails_closed_when_invalid ... ok
test test_signing_key_fails_closed_without_configuration ... ok
test test_rfem_secret_redaction_in_health_report ... ok

test result: ok. 34 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.28s
```

### 3.2 Python Worker Test Suite
```powershell
& "D:\Dlubal\RFEM 6.16\bin\python.exe" -m unittest discover -s workers/rfem-python/tests
```
Output:
```text
Ran 27 tests in 1.221s
OK
```

### 3.3 Workspace Verification
- `cargo fmt --check`: Passed (clean formatting).
- `cargo check --workspace --all-targets`: Passed (0 errors).
- `cargo clippy --workspace --all-targets -- -D warnings`: Passed (0 warnings).
- `cargo test --workspace --all-targets`: Passed (all crates).
- `cargo test --workspace --release`: Passed (all crates in optimized release profile).
- `git diff --check`: Passed (0 trailing whitespace or merge marker issues).

---

## 4. Actual Tool-Generated Diagnostic Evidence

### 4.1 Fresh Read-Only Preflight (`--preflight-only`)
```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preflight-only
```
Output:
```json
{
  "blockers": [
    "Approval signing key not configured: Production approval signing key is unavailable. Configure CEMP_RFEM_APPROVAL_KEY in the environment or secret store. Mutation cannot proceed without an authenticated key.",
    "Dlubal API key is not configured",
    "RFEM health status is not READY (status: API_KEY_MISSING, details: RFEM 6 gRPC server is reachable, but no Dlubal API key is configured. Set DLUBAL_API_KEY or configure %LOCALAPPDATA%\\Dlubal\\api\\config.ini.)"
  ],
  "health": {
    "api_key_configured": false,
    "details": "RFEM 6 gRPC server is reachable, but no Dlubal API key is configured. Set DLUBAL_API_KEY or configure %LOCALAPPDATA%\\Dlubal\\api\\config.ini.",
    "grpc_endpoint": "127.0.0.1:9000",
    "grpc_port_reachable": true,
    "installed": true,
    "key_source": "NONE",
    "process_running": true,
    "rfem_executable": "D:\\Dlubal\\RFEM 6.16\\bin\\RFEM6.exe",
    "status": "API_KEY_MISSING"
  },
  "preflight_passed": false,
  "python_exe": "D:\\Dlubal\\RFEM 6.16\\bin\\python.exe",
  "signing_key_configured": false,
  "status": "BLOCKED",
  "worker_script": "C:\\Users\\Berkay\\Desktop\\civil-engineering-mcp-platform\\workers/rfem-python/cemp_rfem_worker.py"
}
# Exit code: 2
```
*Observation:* RFEM 6.16 is installed and currently running with port 9000 reachable. However, mutation cannot proceed because `DLUBAL_API_KEY` and `CEMP_RFEM_APPROVAL_KEY` are not configured in the host environment. The harness fails closed with exit code 2.

### 4.2 Rejection of Deprecated Flag (`--approve-live-creation`)
```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --approve-live-creation
```
Output:
```json
{
  "status": "BLOCKED — DEPRECATED FLAG",
  "message": "The `--approve-live-creation` flag has been deprecated and replaced with a staged approval workflow.",
  "migration": {
    "step_1_preview": "cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preview-only --target-model-name <NAME>",
    "step_2_apply": "cargo run -p cemp-mcp --bin cemp-rfem-harness -- --apply-live --target-model-name <NAME> --expected-plan-hash <HASH>"
  }
}
# Exit code: 3
```

### 4.3 Preflight Enforcement on Preview (`--preview-only`)
```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --preview-only --target-model-name CEMP_SCRATCH_TEST
```
Output:
```json
{
  "status": "BLOCKED",
  "message": "Preflight checks failed; preview cannot be safely performed.",
  "preflight_passed": false,
  "blockers": [
    "Approval signing key not configured: Production approval signing key is unavailable. Configure CEMP_RFEM_APPROVAL_KEY in the environment or secret store. Mutation cannot proceed without an authenticated key.",
    "Dlubal API key is not configured",
    "RFEM health status is not READY (status: API_KEY_MISSING, details: RFEM 6 gRPC server is reachable, but no Dlubal API key is configured. Set DLUBAL_API_KEY or configure %LOCALAPPDATA%\\Dlubal\\api\\config.ini.)"
  ],
  "health": {
    "api_key_configured": false,
    "details": "RFEM 6 gRPC server is reachable, but no Dlubal API key is configured. Set DLUBAL_API_KEY or configure %LOCALAPPDATA%\\Dlubal\\api\\config.ini.",
    "grpc_endpoint": "127.0.0.1:9000",
    "grpc_port_reachable": true,
    "installed": true,
    "key_source": "NONE",
    "process_running": true,
    "rfem_executable": "D:\\Dlubal\\RFEM 6.16\\bin\\RFEM6.exe",
    "status": "API_KEY_MISSING"
  },
  "python_exe": "D:\\Dlubal\\RFEM 6.16\\bin\\python.exe",
  "signing_key_configured": false,
  "worker_script": "C:\\Users\\Berkay\\Desktop\\civil-engineering-mcp-platform\\workers/rfem-python/cemp_rfem_worker.py"
}
# Exit code: 2
```

---

## 5. Milestone Gate Decision

- **M6.3.1.2 (Staged Live Acceptance Safety Gate):** **ACCEPTED**.
- **M6.3.2 (Live RFEM Scratch Model Acceptance):** **BLOCKED** (Pending Dlubal API key and CEMP approval signing key configuration on host).
- **M6.4 (Linear Static Analysis Execution & Solver Lifecycle):** **PLANNED** (Halted at M6.3.2 gate).
