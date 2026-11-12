# Execution Plan & Acceptance Specification — M6.3.2 Stage 2 Live Acceptance

**Repository:** `berkaycari/civil-engineering-mcp-platform`  
**Branch:** `main`  
**Baseline Git Reference:** `61a0e4e7e60086f6d8c0ba0e75a6c0ebfdcfbfdf` (audited baseline) / `5049336` (current HEAD with M6.4 offline preparation)  
**Milestone:** M6.3.2 Stage 2 — Live Scratch Model Creation & Closed-Loop Verification  
**Current Status:** **AWAITING SEPARATE OPERATOR AUTHORIZATION** (Strictly Blocked from Autonomous Execution)  
**Target Model Name:** `CEMP_SCRATCH_M63_20261112`  
**Canonical Plan SHA-256 Hash:** `dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6`  

---

## 1. Objective & Strict Safety Boundaries

The objective of M6.3.2 Stage 2 is the live creation and closed-loop verification of the canonical 2D portal frame scratch model in the running Dlubal RFEM 6.16 instance on the operator's Windows host.

### Strict Scope & Authorization Boundaries
1. **Explicit Human Authorization Mandatory:**
   The agent MUST NOT autonomously execute `--apply-live`. The live mutation command must be initiated or explicitly authorized by the operator with interactive confirmation.
2. **No Conflation with M6.4 Solver Execution:**
   M6.3.2 Stage 2 acceptance is strictly scoped to model creation, entity population, and 13-category readback verification. It does NOT execute finite-element calculations (`calculate_all` / `calculate_specific`). Solver execution is governed separately by M6.4.
3. **No Automatic Model Deletion or Closure:**
   The created model must remain open in the RFEM 6 GUI (`PRESERVED_IN_GUI`) for visual engineering audit. The harness must never delete, close, or discard the model.
4. **No Premature Acceptance:**
   M6.3.2 Stage 2 and M6.3.2 Overall must remain **NOT ACCEPTED** until real live execution outputs with `VERIFIED_MATCH` evidence are provided by the operator.

---

## 2. Nine Mandatory Acceptance Criteria for M6.3.2 Stage 2

To achieve `ACCEPTED` status for M6.3.2 Stage 2 and close M6.3.2 overall, the live execution must satisfy all nine criteria:

### Criterion 1: Preflight & Canonical Plan Hash Re-Verification
Before any mutation attempt, the harness must:
- Verify that live preflight checks pass (`status == "PREFLIGHT_PASSED"`, RFEM 6.16 active, gRPC `127.0.0.1:9000` reachable, API key and signing key available).
- Compute the canonical SHA-256 plan hash from the in-memory benchmark model.
- Verify that the computed hash strictly equals `dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6`. If mismatched, fail closed with exit code 4.

### Criterion 2: Exact Target Model Identity
- The new RFEM model must be created using the exact authorized model name: `CEMP_SCRATCH_M63_20261112`.
- The returned RFEM `ModelId` must be captured and used for all subsequent batched operations and targeted readbacks.

### Criterion 3: Complete 13-Category Closed-Loop Readback Verification
The harness must query all 13 entity categories from the live model via targeted `get_object_list` calls and verify them against the benchmark plan in `RfemClient._verify_readback`:
1. **Nodes (4):** Coordinates $(X, Y, Z)$ within $10^{-4}\,\text{m}$ ($0.1\,\text{mm}$).
2. **Lines (3):** Line IDs, types, and node topology sequence exact match.
3. **Members (3):** Member IDs, line references, section references, orientation, and hinges.
4. **Materials (1):** S235 steel properties ($E$, $\nu$, $\gamma$, $\rho$) within $1\%$ tolerance.
5. **Cross-sections (1):** HEB 200 section properties ($A$, $I_y$, $I_z$, $I_t$) within $1\%$ tolerance.
6. **Nodal Supports (2):** Support 1 (Fixed) at Node 1, Support 2 (Pinned) at Node 4 with exact 6-DOF boundary conditions.
7. **Member Hinges (1):** Hinge 1 on Beam 2 with `bending_z: Free` release.
8. **Static Analysis Settings (1):** Setting 1 (Geometrically Linear, 100 max iterations).
9. **Load Cases (2):** LC1 (Self-weight active, factor $[0, 0, -1]$), LC2 (Imposed horizontal force & moment).
10. **Load Combinations (1):** CO1 (ULS: $1.35 \times \text{LC1} + 1.50 \times \text{LC2}$).
11. **Nodal Forces (1):** Force on Node 2 in LC2 ($F_x = 10,000\,\text{N}$, $F_y = 0$, $F_z = 0$).
12. **Nodal Moments (1):** Moment on Node 3 in LC2 ($M_x = 0$, $M_y = 5,000\,\text{Nm}$, $M_z = 0$).
13. **Member Loads (1):** Uniform vertical load on Beam 2 in LC2 ($q_Z = -5,000\,\text{N/m}$).

The overall verification status must report `VERIFIED_MATCH` with `discrepancies: []`.

### Criterion 4: Strict Nodal Force & Moment Semantic Verification
- Force components $(F_x, F_y, F_z)$, moment components $(M_x, M_y, M_z)$, signs, units, and node bindings must be verified individually.
- Inverted signs, mismatched axes, or attached-node shifts must trigger explicit readback discrepancies.

### Criterion 5: Instrumented Core API Request & Retry Accounting
- The live client `CoreRequestMeter` must record:
  - `core_requests_attempted`
  - `core_requests_succeeded`
  - `core_requests_failed`
  - `service_requests_attempted`
  - `service_requests_succeeded`
  - `service_requests_failed`
- Batch entity creation must consume exactly 1 Core request. Targeted category queries must consume exactly 1 Core request per non-empty category.
- Any network retries or transient gRPC errors must be recorded.

### Criterion 6: Live Subscription Counter Delta vs. Static Estimate
- The report must capture Dlubal account subscription counters if accessible:
  - `dlubal_subscription_requests_before`
  - `dlubal_subscription_requests_after`
  - `dlubal_subscription_counter_delta`
- Live telemetry must be explicitly distinguished from the static pre-flight estimate of 15 Core requests.

### Criterion 7: GUI Preservation for Visual Audit
- The target model must remain open in the RFEM 6 GUI (`PRESERVED_IN_GUI`, `close_model=False`).
- The operator must be able to visually inspect the frame, support symbols, hinge icons, and load arrows on screen.

### Criterion 8: Fail-Closed Reconciliation on Partial Failure
- If an unhandled network drop or error occurs after model creation but before readback completion, the harness must report `RECONCILIATION_REQUIRED` (exit code 8).
- The partially created model identity must be preserved in the audit log for manual operator reconciliation.

### Criterion 9: Prohibition of Automatic Deletion
- Under no circumstances shall the harness issue `delete_model` or `close_model` calls.
- Preserving user data and audit artifacts takes precedence over workspace cleanliness.

---

## 3. Operator Execution Protocol & Required Commands

### 3.1 Operator Prerequisites
1. RFEM 6.16 running on host (`127.0.0.1:9000`).
2. Interactive PowerShell terminal (TTY active).
3. Environment variables configured in PowerShell session:
   - `$env:DLUBAL_API_KEY = "..."`
   - `$env:CEMP_RFEM_APPROVAL_KEY = "..."`

### 3.2 Exact Live Execution Command
The operator executes in PowerShell:

```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --apply-live --target-model-name CEMP_SCRATCH_M63_20261112 --expected-plan-hash dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6
```

### 3.3 Interactive Confirmation Phrase
The harness will prompt:
```
Type exact phrase to authorize live creation:
> 
```
The operator must type:
```
CREATE CEMP_SCRATCH_M63_20261112 dad99b72
```

### 3.4 Expected Success Output
- Exit code: `0`
- `status: VERIFIED_MATCH`
- `execution_mode: live`
- `created_counts`: 4 nodes, 3 lines, 3 members, 1 material, 1 section, 2 supports, 1 hinge, 1 analysis setting, 2 load cases, 1 combo, 1 nodal force, 1 nodal moment, 1 member load.
- `verification.discrepancies`: `[]`
- Model preserved open in RFEM GUI.

---

## 4. Current Milestone Status Baseline

- **M6.3.1.2:** **ACCEPTED**
- **M6.3.2 Stage 1:** **ACCEPTED**
- **M6.3.2 Stage 2:** **AWAITING SEPARATE OPERATOR AUTHORIZATION**
- **M6.3.2 Overall:** **NOT ACCEPTED**
- **M6.4:** **PLANNED / BLOCKED — OFFLINE PREPARATION COMPLETE**
