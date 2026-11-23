# Acceptance Record — Milestone M6.3.1: Security, Engineering Fidelity & Mutation Reliability Hardening

**Milestone:** M6.3.1 — Security, Engineering Fidelity & Mutation Reliability Hardening  
**Date:** 2026-11-12  
**Status:** Accepted  
**Commit:** Pending M6.3.1 commit (`fix(rfem): harden mutation security and engineering fidelity`)  
**Branch:** `main`  
**Host Platform:** Windows 11 (x86_64)  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`) at `D:\Dlubal\RFEM 6.16\`, Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370  

---

## 1. Executive Summary

Milestone M6.3.1 resolves critical security, quota accounting, and engineering fidelity gaps identified following the initial M6.3 preview/apply implementation.

Key deliverables and hardening achievements:

1. **RFC 2104 HMAC-SHA256 Token Security:** Replaced the insecure fixed-salt SHA-256 digest with genuine RFC 2104 HMAC-SHA256 with constant-time signature comparison (`constant_time_eq`), cryptographically secure random nonces, strict TTL limits ($\le 86,400\,\text{s}$), and clock-skew tolerance (5 seconds). Verified against RFC 4231 Test Case 1.
2. **Production Key Management & Fail-Closed Boundary:** Key retrieval via `get_approval_signing_key()` strictly fails closed if `CEMP_RFEM_APPROVAL_KEY` is unavailable in production (`cfg!(not(debug_assertions))`), enforcing a 32-byte minimum key length. Isolated test keys are restricted strictly to test harnesses (`TEST_SIGNING_KEY_OVERRIDE` and debug builds).
3. **Replay Protection Ledger:** Implemented host-controlled, persistent one-time token consumption via `ApprovalLedger` (atomic memory lock + `.cemp/rfem_approval_ledger.json`). Nonces are permanently marked consumed *prior* to worker mutation dispatch, eliminating replay vulnerability.
4. **Real Core API Request Accounting:** Eliminated the hardcoded `7` Core request claim. Introduced `CoreRequestMeter` in `client.py` instrumenting all Dlubal method invocations (attempts vs successes, Core vs Service classification). Integrated server-side subscription counter queries (`get_subscription_info()`) before and after mutation.
5. **Dynamic Quota Guard:** Replaced fixed estimates with dynamic calculation based on entity categories to read back ($3 + \text{categories}$). Applied a hard budget limit (25 Core requests) rejecting excessive plans during preview and pre-flight before any API call.
6. **Engineering Fidelity:**
   - **Custom Materials:** Populates `StandardParametersTreeTableRow` parameter rows ($E, \nu, \gamma, \rho, G, f_y, f_u$) and maps standard `material_type` enums (concrete, steel, timber, aluminum, masonry, glass).
   - **Custom Cross-Sections:** Generates parametric massive I-sections (`TYPE_PARAMETRIC_MASSIVE_I`) with explicit area and second moments of area ($A, I_y, I_z, I_t$).
   - **Boundary Conditions & DOF Safety:** Pre-flight and mutation layers strictly reject missing, partial, or unsupported DOFs (`ERR_INVALID_DOF`, `ERR_UNSUPPORTED_DOF`); no silent fallback to `fixed`.
   - **Load Direction Safety:** Rejects invalid or unspecified load directions (`ERR_UNSUPPORTED_LOAD_DIRECTION`); no silent fallback to `global_z`.
   - **Real Load Combinations:** Generates actual `LoadCombination` objects with factored load case rows (`items.rows.add(no, load_case, factor)`).
   - **Collision-Free Numbering:** Manages sequential RFEM load numbering for mixed forces and moments via `rfem_load_mapping`.
7. **Exact ModelId Targeting & Partial Failure Tracking:** All mutations and readbacks target the explicit `ModelId` rather than the active GUI model. Any partial batch creation failure preserves the created `rfem_model_id` in `ERR_MODEL_MUTATE_PARTIAL_FAILURE` with `reconciliation_required: True`.
8. **Evidence Classification:** Distinguishes mock execution (`status: "MOCK_VERIFIED"`, `execution_mode: "mock"`, `core_requests_consumed: 0`) from live RFEM execution (`status: "MUTATION_APPLIED"`, `execution_mode: "live"`), ensuring mock runs are never reported as live verification.

---

## 2. Security Threat Model & Approval Design

### 2.1 Canonical Payload Binding
The approval token cryptographically binds all 10 consequential mutation parameters into a canonical payload:
$$\text{Payload} = \text{version} : \text{plan\_hash} : \text{target\_name} : \text{project\_id} : \text{revision} : \text{endpoint} : \text{est\_requests} : \text{issued\_at} : \text{expires\_at} : \text{nonce}$$

Modifying any parameter (including target name, endpoint, estimated requests, plan content, or timestamp) invalidates the HMAC signature.

### 2.2 Replay Protection Lifecycle
```
[Client]                [CEMP MCP]                     [ApprovalLedger]              [RFEM Worker]
   |                         |                                |                            |
   |-- cemp_model_apply ---->|                                |                            |
   |   (token, approved:true)|                                |                            |
   |                         |-- verify(token, plan_hash) --->|                            |
   |                         |-- consume_nonce(nonce) ------->|                            |
   |                         |   [ATOMIC CHECK & WRITE]       |                            |
   |                         |   (if duplicate -> REPLAY ERR) |                            |
   |                         |<-- nonce consumed OK ----------|                            |
   |                         |                                                             |
   |                         |-- dispatch rfem.model.mutate ------------------------------>|
   |                         |   (model_id, batch entities)                                |
   |                         |<-- mutation result + exact model readback ------------------|
   |<-- apply report --------|
```

---

## 3. Core API Accounting & Quota Verification

| Operation Step | Dlubal API Method | Quota Classification | Measured Core Requests |
|---|---|---|---|
| Model Creation | `Application.create_model(name)` | Core Method | 1 |
| Base Data Config | `Application.set_base_data(...)` | Core Method | 1 |
| Batch Entity Creation | `Application.create_object_list(...)` | Core Method | 1 |
| Model ID Discovery | `Application.get_object_id_list(...)` | Service Method | 0 |
| Category Readback (per populated type) | `Application.get_object_list(...)` | Core Method | 1 per category (up to 12) |
| Subscription Query | `Application.get_subscription_info()` | Service Method | 0 |
| **Complete Workflow** | — | — | **$3 + N_{\text{categories}}$ (max 15)** |

Dynamic quota guard rejects any workflow exceeding 25 Core requests prior to mutation.

---

## 4. Test Evidence & Quality Gates

### 4.1 Python Unit & Worker Tests
Executed with bundled RFEM 6.16 Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`):
- 27 unit tests executed in 0.197s.
- `test_rfc4231_hmac_sha256_vector_1`: Verified against standard RFC 4231 test vectors.
- `test_rfem_model_mutate_rejects_invalid_load_direction`: Verified explicit direction checking.
- `test_rfem_model_mutate_rejects_unsupported_dof`: Verified refusal of invalid boundary conditions.
- `test_core_request_meter_accounting`: Verified exact separation of Core and Service attempts and successes.
- `test_rfem_model_mutate_mock_execution`: Verified `status: "MOCK_VERIFIED"`, `execution_mode: "mock"`, `core_requests_consumed: 0`.

### 4.2 Rust Integration & Workspace Tests
- `apps/cemp-mcp/tests/rfem_worker_test.rs`: 20 tests executed, all 20 passed (100%):
  - `test_rfc4231_hmac_sha256_vector_1`: Passed.
  - `test_approval_token_tampering_and_clock_skew`: Passed (tampering detection across all fields).
  - `test_approval_token_replay_attack_prevention`: Passed (immediate rejection on second nonce use).
  - `test_signing_key_fails_closed_when_invalid`: Passed (fails closed on keys under 32 bytes).
  - `test_rfem_model_preview_workflow_generates_token`: Passed (dynamic request estimation = 15).
  - `test_rfem_model_apply_enforces_approval_and_token_integrity`: Passed.
  - `test_rfem_model_apply_mock_workflow_execution`: Passed.
- Workspace unit and integration tests (`cargo test --workspace --all-targets`): All crates passed 100%.
- Release workspace tests (`cargo test --workspace --release`): All crates passed 100%.
- Code format: `cargo fmt --check` clean.
- Code lint: `cargo clippy --workspace --all-targets -- -D warnings` clean (0 warnings).
- Git diff: `git diff --check` clean.
- Knowledge graph: `graphify update .` completed (3940 nodes, 8319 edges, 206 communities).
