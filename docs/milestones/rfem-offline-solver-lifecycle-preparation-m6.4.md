# M6.4 — RFEM Solver Lifecycle Offline Foundation & Analysis Preparation

- **Repository:** `berkaycari/civil-engineering-mcp-platform`
- **Milestone:** M6.4 (Linear Static Analysis Execution & Solver Lifecycle)
- **Status:** **OFFLINE PREPARATION COMPLETE / M6.4 LIVE EXECUTION ACCEPTED** ([Live Solver Acceptance Record](rfem-live-solver-acceptance-m6.4.md))
- **Prerequisite Gate Status (Updated Post-M6.4 Acceptance):**
  - M6.3.1.2: **ACCEPTED**
  - M6.3.2 Stage 1 (Read-Only Preflight & Preview): **ACCEPTED**
  - M6.3.2 Stage 2 (Live Model Creation & Readback Verification): **ACCEPTED** ([Stage 2 Acceptance Record](rfem-stage-2-live-acceptance-m6.3.2.md))
  - M6.3.2 Overall: **ACCEPTED** (`b9351ca751d90918786ab31724556bede019fea8`)
  - M6.4: **ACCEPTED** (See [M6.4 Live Solver Execution Plan](rfem-live-solver-execution-plan-m6.4.md) and [M6.4 Live Solver Acceptance Record](rfem-live-solver-acceptance-m6.4.md))

---

## 1. Executive Summary

This milestone deliverable executes the offline architectural, domain, and contract preparation for **M6.4 — RFEM Solver Lifecycle**.

### Strict Scope & Safety Boundaries
1. **No Live Mutation or Calculation Executed:**
   No real RFEM models were created, modified, calculated, closed, or deleted during this work. No approval nonces were consumed.
2. **Milestone Gating Maintained:**
   M6.3.2 remains strictly unaccepted. M6.4 remains marked as BLOCKED pending live M6.3.2 acceptance.
3. **Truthful Fake Solver Identification:**
   All mock/simulated solver implementations explicitly and unmistakably set `is_fake_solver = true` in their result payloads. Live solvers set `is_fake_solver = false`.
4. **Complete Offline Test Verification:**
   All lifecycle state transitions, diagnostics, mock solver paths, timeout reconciliations, and platform security boundaries are thoroughly verified via automated unit and integration tests.

---

## 2. Solver Lifecycle State Machine & Diagnostics

### 2.1 State Space (`SolverLifecycleState`)
Finite-element solver executions follow an audited state machine defined in [`crates/cemp-structural/src/solver.rs`](file:///crates/cemp-structural/src/solver.rs):

```
       [NotStarted]
            │
            ▼
       [Preflight] ──────────► [Failed]
            │
            ▼
       [Submitted] ──────────► [Failed] / [Cancelled] / [ConnectionLost] / [TimedOut]
            │
            ▼
        [Running]  ──────────► [Failed] / [Cancelled] / [ConnectionLost] / [TimedOut]
            │                  / [ResultsUnavailable]
            ▼
       [Completed]
```

The 11 formal lifecycle states:
- `NotStarted`: Initial unstarted state before submission.
- `Preflight`: Preflight validation of model identity, licenses, and solver readiness.
- `Submitted`: Solver run submitted to backend worker or application process.
- `Running`: Solver actively executing finite-element calculation.
- `Completed`: Solver completed successfully with results confirmed available.
- `Failed`: Solver failed with numerical singularity, instability, or configuration error.
- `TimedOut`: Solver calculation exceeded time budget; state is uncertain.
- `Cancelled`: Calculation cancelled by operator or supervisory process.
- `ConnectionLost`: IPC/gRPC connection dropped during calculation.
- `ResultsUnavailable`: Solver reported success, but results were missing or empty.
- `ReconciliationRequired`: Post-failure or timeout state requiring reconciliation before subsequent actions.

### 2.2 Terminal & Reconciliation Invariants
- **Terminal States:** `Completed`, `Failed`, `Cancelled`, `ResultsUnavailable`. Execution has terminated; cannot transition further without a new analysis request.
- **Reconciliation Required:** `TimedOut`, `ConnectionLost`, `ReconciliationRequired`. When a calculation times out or connection drops, the solver might still be calculating in the background. State reconciliation (`has_results` check or process query) is mandatory before starting any new operation.

### 2.3 Structured Diagnostics (`SolverDiagnostic`)
Solver errors are classified into typed codes with severity and entity/DOF attribution:
- `NumericalSingularity`: Zero pivot or singularity encountered during stiffness matrix factorization.
- `GeometricInstability`: Mechanism or unconstrained rigid-body motion detected.
- `NonConvergence`: Non-linear analysis reached maximum iterations without convergence.
- `InvalidBoundaryCondition`: Boundary conditions or support constraints invalid or conflicting.
- `MeshGenerationFailed`: FE mesh generation failed or produced invalid element geometries.
- `LicenseOrQuotaExhausted`: License or API quota depleted.
- `ModelNotFound`: Target structural model not found on solver host.
- `TimeoutExceeded`: Calculation exceeded allotted time budget.
- `ResultsNotAvailable`: Calculation claimed success, but results were missing or incomplete.
- `InternalSolverError`: Unspecified internal solver crash or exception.

---

## 3. Analytical Investigation: Column 3 Torsional Mode

### 3.1 Structural Benchmark Geometry & Boundary Conditions
The M6.3 benchmark portal frame comprises:
- **Node 1:** $(0, 0, 0)\,\text{m}$ (Support 1: Fixed $X, Y, Z, R_X, R_Y, R_Z$)
- **Node 2:** $(0, 0, 3.5)\,\text{m}$ (Column 1 top / Beam 2 start)
- **Node 3:** $(5.0, 0, 3.5)\,\text{m}$ (Beam 2 end / Column 3 top)
- **Node 4:** $(5.0, 0, 0)\,\text{m}$ (Support 2: Pinned $X, Y, Z$ Fixed; $R_X, R_Y, R_Z$ Free)
- **Column 3 (Member 3):** Spans Node 3 to Node 4 along $-Z$ ($L = 3.5\,\text{m}$, HEB 200).
- **Beam 2 (Member 2):** Spans Node 2 to Node 3 along $+X$. At Node 3, Hinge 1 releases `bending_z: Free`.

### 3.2 Global vs. Local Coordinate Alignment
In RFEM 6 standard orientation with global $Z$ pointing downward or upward:
- Beam 2 local $x$ is along global $+X$.
- Beam 2 local $z$ is along global $-Z$ (or $-\mathbf{E}_Z$).
- Therefore, rotation about Beam 2 local $z$ is coaxial with global rotation $\phi_Z$.
- Hinge 1 releases rotation about Beam 2 local $z$ (`bending_z: Free`).
- Consequently, Beam 2 provides **zero** resistance against rotation about global $Z$ at Node 3 ($M_{Z,\text{beam}} = 0$).

### 3.3 Assembled Torsional Stiffness Matrix
Consider Column 3's torsional degree of freedom about its longitudinal axis (global $Z$):
- Column 3 length: $L = 3.5\,\text{m}$.
- Shear modulus: $G = 8.1 \times 10^{10}\,\text{N/m}^2$.
- Torsional constant: $I_T = 5.928 \times 10^{-7}\,\text{m}^4$.
- Element torsional stiffness: $k_T = \frac{G I_T}{L} = \frac{8.1 \times 10^{10} \times 5.928 \times 10^{-7}}{3.5} \approx 13,719\,\text{N}\cdot\text{m/rad}$.

The global $Z$-rotation degrees of freedom for Column 3 are $\phi_{Z3}$ (at Node 3) and $\phi_{Z4}$ (at Node 4):
$$\mathbf{K}_{(\phi_{Z3}, \phi_{Z4})} = k_T \begin{bmatrix} 1 & -1 \\ -1 & 1 \end{bmatrix}$$

Boundary conditions on these degrees of freedom:
1. **At Node 4 (Support 2):** $R_Z = \text{Free}$. No boundary spring or constraint exists ($K_{\text{support}} = 0$).
2. **At Node 3:** Beam 2 is released about local $z$ coaxial with global $Z$. No other elements attach to Node 3. Therefore, $K_{\text{external}} = 0$.

The assembled stiffness sub-matrix for $(\phi_{Z3}, \phi_{Z4})$ is:
$$\mathbf{K}_{\text{assembled}} = \begin{bmatrix} k_T & -k_T \\ -k_T & k_T \end{bmatrix}$$

### 3.4 Eigenvalue & Nullity Proof
The determinant of this block is:
$$\det \mathbf{K}_{\text{assembled}} = k_T \cdot k_T - (-k_T)(-k_T) = 0$$

Eigenvalues and eigenvectors:
- $\lambda_1 = 2 k_T \approx 27,438\,\text{N}\cdot\text{m/rad}$ with eigenvector $\mathbf{v}_1 = \frac{1}{\sqrt{2}} [1, -1]^T$ (internal twist mode).
- $\lambda_2 = 0$ with eigenvector $\mathbf{v}_2 = \frac{1}{\sqrt{2}} [1, 1]^T$ (rigid-body rotation mode).

The nullspace has dimension 1 ($\text{nullity} = 1$). Strain energy under rigid-body rotation $\phi_{Z3} = \phi_{Z4} = \theta_0$:
$$U = \frac{1}{2} \mathbf{v}_2^T \mathbf{K} \mathbf{v}_2 = \frac{1}{2} k_T (\theta_0 - \theta_0)^2 = 0$$

### 3.5 Four-Tier Scientific Classification
1. **Tier 1 (Verified from API / Documentation):**
   Confirmed that RFEM 6 coordinates define Beam 2 local $z$ along $-\mathbf{E}_Z$, Hinge 1 releases rotation about local $z$, and Support 2 at Node 4 has $R_Z = \text{Free}$.
2. **Tier 2 (Derived Analytically):**
   Assembled linear 3D frame stiffness matrix has a zero pivot ($\det \mathbf{K} = 0$, nullity 1) corresponding to unconstrained rigid-body rotation of Column 3 about its axis.
3. **Tier 3 (Plausible / Non-Linear Theory):**
   In 2nd-order non-linear geometric analysis ($P\text{-}\Delta$), axial load introduces geometric stiffness $K_G$. However, for pure torsion, $K_G$ does not eliminate a rigid-body rotation unless warping restraint or second-order transverse coupling is active.
4. **Tier 4 (Requires Live RFEM Solver Test):**
   Whether RFEM 6.16:
   - Emits an explicit singularity warning / calculation failure (`NumericalSingularity`).
   - Automatically injects numerical stabilization springs ($10^{-6}\,\text{kNm/rad}$) to enable factorization.
   - Restricts calculation plane to 2D ($X\text{-}Z$) when model type is set to 2D frame.

---

## 4. Official Dlubal API Calculation Methods & Quota Accounting

### 4.1 Verified Method Signatures (`dlubal.api.rfem.Application`)
Inspected directly from `D:\Dlubal\RFEM 6.16\bin\Lib\site-packages\dlubal\api\rfem\application.py`:

```python
# 1. Calculate all load cases and combinations
def calculate_all(
    self,
    *,
    skip_warnings: bool = False,
    model_id: ModelId | None = None
) -> common_messages_pb2.OperationResult: ...

# 2. Calculate specific loadings
def calculate_specific(
    self,
    *,
    loadings: Iterable[ObjectId] | None = None,
    skip_warnings: bool = False,
    model_id: ModelId | None = None
) -> common_messages_pb2.OperationResult: ...

# 3. Check results availability
def has_results(
    self,
    *,
    loading: ObjectId | None = None,
    model_id: ModelId | None = None
) -> google.protobuf.BoolValue: ...
```

### 4.2 Return Type Contracts
- `OperationResult`:
  - `succeeded: bool` — Whether calculation converged and completed without fatal error.
  - `message: str` — Status string or solver exit code.
  - `data: str` — Additional result metadata.
- `BoolValue`:
  - `value: bool` — Whether calculated results are currently cached in the model.

### 4.3 Five-Tier Quota Evidence Classification
1. **Tier 1 — Static Preview Estimate:**  
   $15$ Core requests for M6.3 creation/readback. $1$ Core request for M6.4 `calculate_all`.
2. **Tier 2 — Instrumented Attempt Counters:**  
   Client-side instrumentation measuring attempts, retries, and network errors.
3. **Tier 3 — Actual Core Requests Consumed:**  
   Measured Core gRPC calls (`calculate_all` consumes exactly $1$ Core request).
4. **Tier 4 — Actual Service Requests Consumed:**  
   Service queries (`has_results` consumes $1$ Service query, $0$ Core quota).
5. **Tier 5 — Live Dlubal Subscription Delta:**  
   Account-level subscription counter delta before and after live execution.

> [!IMPORTANT]
> The canonical estimate of $15$ Core requests for M6.3 and $1$ Core request for M6.4 are pre-flight mathematical estimates, NOT live telemetry. Live telemetry is only recorded during actual authorized executions.

---

## 5. Implementation Summary

### 5.1 Crates & Modules Updated
- **`crates/cemp-structural/src/solver.rs` (NEW):**
  Solver lifecycle state machine, transition validator, structured diagnostics, and event audit history.
- **`crates/cemp-structural/src/lib.rs`:**
  Re-exports all solver lifecycle types and diagnostics.
- **`apps/cemp-mcp/src/workers/rfem.rs`:**
  - Registered capability `CAP_RFEM_ANALYSIS_RUN = "rfem.analysis.run"`.
  - Added typed DTOs: `RfemAnalysisRunParams`, `RfemAnalysisRunReport`.
  - Added mock environment variable allowlisting: `CEMP_TEST_MOCK_SOLVER`, `CEMP_TEST_MOCK_SOLVER_SINGULARITY`, `CEMP_TEST_MOCK_SOLVER_TIMEOUT`.
- **`apps/cemp-mcp/src/workflows/rfem.rs`:**
  - Implemented `run_rfem_analysis_workflow` with strict human authorization enforcement and lifecycle tracking.
- **`workers/rfem-python/protocol.py`:**
  - Added `rfem.analysis.run` capability contract.
- **`workers/rfem-python/cemp_rfem_worker.py`:**
  - Added handler for `rfem.analysis.run`.
- **`workers/rfem-python/client.py`:**
  - Implemented `run_analysis` and `_mock_run_analysis`.

### 5.2 Fake Solver Flag Enforcement
In `RfemAnalysisRunReport`:
- When executed in mock/offline mode (`CEMP_TEST_MOCK_SOLVER=1`):  
  `report.is_fake_solver = true` (Mandatory, verified by tests).
- When executed against live RFEM:  
  `report.is_fake_solver = false`.

---

## 6. Verification & Quality Gates

### 6.1 Automated Test Results
- **`cargo test -p cemp-structural`:**
  4 solver lifecycle tests passed, 17 structural tests passed (Total: 21 tests, 100% pass).
- **`cargo test -p cemp-mcp --test rfem_worker_test`:**
  38 integration tests passed, including:
  - `test_analysis_run_requires_approval` (Pass)
  - `test_analysis_run_mock_success_and_lifecycle` (Pass)
  - `test_analysis_run_mock_singularity_diagnostic` (Pass)
  - `test_analysis_run_mock_timeout_transition` (Pass)
- **`python -m unittest discover -s workers/rfem-python/tests`:**
  38 Python tests passed, including:
  - `test_analysis_run_mock_success` (Pass)
  - `test_analysis_run_mock_singularity` (Pass)
  - `test_analysis_run_mock_timeout` (Pass)
- **Quality Gates:**
  - `cargo fmt --all -- --check`: Clean (0 errors).
  - `cargo check --workspace --all-targets`: Clean (0 errors).
  - `cargo clippy --workspace --all-targets -- -D warnings`: Clean (0 warnings).
  - `cargo test --workspace --all-targets`: Clean (all workspace test binaries passed).
  - `git diff --check`: Clean (0 whitespace/conflict errors).

---

## 7. Operational Status & Gate Resolution Update

1. **Historical Note (Pre-M6.3.2 Live Run):** Sections 1–6 above document the initial offline preparation baseline recorded before M6.3.2 Stage 2 executed live.
2. **Resolution Update (Post-M6.3.2 Acceptance):**
   - M6.3.2 Stage 1: **ACCEPTED**
   - M6.3.2 Stage 2: **ACCEPTED** (`CEMP_SCRATCH_M63_20261112`, RFEM `ModelId` GUID `85b552ab-1309-424e-add8-3b5a71fe3be9`)
   - M6.3.2 Overall: **ACCEPTED**
   - M6.4 Live Hardening: **COMPLETE** (see [`rfem-live-solver-execution-plan-m6.4.md`](rfem-live-solver-execution-plan-m6.4.md))
   - M6.4 Live Acceptance: **PENDING OPERATOR AUTHORIZATION**
3. **Next Action:**
   - Operator runs `--preview-analysis` (read-only, 0 Core quota) followed by interactive `--analyze-live` against `CEMP_SCRATCH_M63_20261112` (`85b552ab-1309-424e-add8-3b5a71fe3be9`).
   - Observe the genuine structural outcome (`COMPLETED` vs numerical singularity/mechanism on Column 3) and record live telemetry before closing M6.4 acceptance.
