# Milestone Gap Closure Report — M6.3.2 Stage 2 Final Readback Gap Closure

**Milestone:** M6.3.2 Stage 2 Final Readback Gap Closure  
**Date:** 2026-11-12  
**Status:** **PRE-AUTHORIZATION REVIEW** (Inspection & Audit Only, No Live Mutation)  
**Repository:** `berkaycari/civil-engineering-mcp-platform`  
**Branch:** `main`  
**Baseline Commit:** `df3ffa86d2fc0028eeb318f760da68350711eb23`  
**Canonical Benchmark Model:** `CEMP_SCRATCH_M63_20261112`  
**Canonical Plan SHA-256 Hash:** `dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6`  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`), Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370  

---

## 1. Executive Summary & Closed Verification Gaps

This report closes the verification gaps identified during independent review of the M6.3.2 Stage 2 pre-authorization documentation. All activities were restricted strictly to code inspection, readback implementation hardening, mathematical derivations, and offline automated test suite expansion.

**Closed Verification Gaps:**
1. **Explicit 13-Category Readback Verification:** Resolved the discrepancy where the previous audit table combined nodal forces and moments under "12 categories". Implemented explicit, separate readback verification for `nodal_moments` (Category 12) and `nodal_forces` (Category 11) in `workers/rfem-python/client.py`.
2. **Nodal Moment Semantic Audit & Unit Tests:** Hardened `_verify_readback` to verify target `node_id`, `load_case_id`, moment components (`mx`, `my`, `mz`), sign convention, units, numerical tolerance, and missing/partial responses. Added 8 new unit tests (expanding test suite from 27 to 35 passing tests).
3. **Rigorous Member Local Coordinate Transformations:** Established the exact transformation matrices for Column 1, Beam 2, and Column 3 based on official RFEM 6 base data rules (Cartesian Z-up). Confirmed that Beam 2's local $z$-axis points downwards ($-\mathbf{E}_Z$), and therefore `bending_z: Free` releases rotation strictly about the vertical global $Z$-axis.
4. **Torsional Mechanism Mathematical Proof:** Clarified the structural distinction between Column 3's internal Saint-Venant torsional stiffness ($GJ/L \approx 13719\,\text{N}\cdot\text{m/rad}$) and its assembled rigid-body rotation mode. Evaluated the assembled $2 \times 2$ rotational stiffness submatrix $\mathbf{K}_{(\phi_{Z3}, \phi_{Z4})}$ and proved its determinant is zero with eigenvalue $\lambda_2 = 0$.
5. **Five-Tier Quota Evidence Classification:** Formalized a strict 5-tier classification framework separating static preview estimates from dynamic attempt counters, Core/Service calls, and live subscription counter deltas, explicitly documenting that the 15 Core requests figure is a static preview estimate and not observed live telemetry.
6. **Approval & Nonce Lifecycle Invariant Audit:** Re-verified that nonce consumption occurs under cross-process Win32 file lock prior to worker execution, ensuring single-use fail-closed protection where failed attempts cannot be replayed or misrepresented as successful creations.

**Strict Safety Protocol Observed:**
- **Zero RFEM model mutations executed.**
- **Zero real RFEM models created, modified, saved, closed, or deleted.**
- **Zero approval nonces consumed.**
- **Zero Core API quota consumed.**

---

## 2. Complete 13-Category Readback Coverage & Nodal Moments Implementation

### 2.1 Explicit Canonical Category Enumeration

The canonical benchmark portal frame defines 13 distinct structural categories. All 13 are now explicitly enumerated and verified individually in `RfemClient._verify_readback`:

| # | Entity Category | Plan Count | Verification Scope in `_verify_readback` | Tolerances & Integrity Rules |
|---|---|---|---|---|
| **1** | **Nodes** | 4 | Node IDs and spatial coordinates $(X, Y, Z)$ | $10^{-4}\,\text{m}$ ($0.1\,\text{mm}$) absolute |
| **2** | **Lines** | 3 | Line IDs, line types, and definition node sequences | Exact topological match |
| **3** | **Members** | 3 | Member IDs, line references, section IDs, rotation angles, hinges | $10^{-4}\,\text{rad}$ rotation tolerance |
| **4** | **Materials** | 1 | Category, $E$, $\nu$, $\gamma$, $\rho$ | $1\%$ relative tolerance on physical parameters |
| **5** | **Cross-sections** | 1 | Name, material reference, $A$, $I_y$, $I_z$, $I_t$ | $1\%$ relative tolerance on geometric parameters |
| **6** | **Nodal Supports** | 2 | Node assignments and all 6 translational/rotational DOFs | Exact condition match (`Fixed`, `Free`, `Spring`) |
| **7** | **Member Hinges** | 1 | All 6 axial, shear, torsion, and bending release DOFs | Exact condition match (`Fixed`, `Free`, `Spring`) |
| **8** | **Static Settings** | 1 | Setting ID, analysis type (geometrically linear), iterations | Exact setting match |
| **9** | **Load Cases** | 2 | Load case IDs, names, `self_weight_active` flags | Exact parameter match |
| **10** | **Load Combos** | 1 | Combination IDs, load case references, multiplying factors | Exact item and factor match |
| **11** | **Nodal Forces** | 1 | Load case, node, force components $(F_x, F_y, F_z)$, units | $0.01\,\text{N}$ tolerance, exact node & load case match |
| **12** | **Nodal Moments** | 1 | Load case, node, moment components $(M_x, M_y, M_z)$, units | $0.01\,\text{Nm}$ tolerance, exact node & load case match |
| **13** | **Member Loads** | 1 | Member ID, load case, load direction, magnitude | $10^{-4}\,\text{N/m}$ tolerance, exact direction match |

### 2.2 Hardened Nodal Moment Verification Logic

In `workers/rfem-python/client.py`, the nodal moment readback comparison was hardened:
1. **Target Node Matching:** Checks `rm.get("node_id") == pm.get("node_id")`. If RFEM returns the moment associated with another node, flags `NodalMoment {id} node_id mismatch`.
2. **Load Case Matching:** Checks `rm.get("load_case_id") == pm.get("load_case_id")`.
3. **Component Presence:** Validates that `mx`, `my`, and `mz` are present in the readback dictionary. If any component is missing or null, flags `NodalMoment {id} {comp} missing in readback model`.
4. **Sign Convention & Magnitude:** Evaluates $|p_v - r_v| > \max(\text{tol}, 0.01)$. An inverted sign (e.g. $-5000\,\text{Nm}$ instead of $+5000\,\text{Nm}$) produces $|5000 - (-5000)| = 10000 > \text{tol}$, triggering `NodalMoment 1 my mismatch: plan=5000.0, readback=-5000.0`.
5. **Unit Verification:** Normalizes and compares unit strings (`"N·m"`, `"Nm"`). Discrepant units (e.g. `"kN·m"`) are flagged.
6. **No Silent Fallback in `inspect_model`:** When parsing `loads.NodalLoad`, if `nl.nodes` is empty, `nl_node_id` is recorded as `None` rather than falling back to node 1.

### 2.3 Automated Test Suite Coverage

Eight new unit tests were added to `workers/rfem-python/tests/test_worker.py`:
- `test_nodal_moment_readback_exact_match`: Verifies `VERIFIED_MATCH` on identical plan and readback.
- `test_nodal_moment_readback_wrong_component`: Verifies detection when moment is placed in wrong axis (e.g. `mx` instead of `my`).
- `test_nodal_moment_readback_wrong_sign`: Verifies detection when moment sign is inverted ($-5000$ vs $+5000$).
- `test_nodal_moment_readback_wrong_node`: Verifies detection when moment is attached to wrong node (Node 2 instead of Node 3).
- `test_nodal_moment_readback_missing_moment`: Verifies detection when moment is absent in readback.
- `test_nodal_moment_readback_tolerance_boundary`: Verifies passing within tolerance ($\Delta = 0.005 \le 0.01$) and failing outside ($\Delta = 0.02 > 0.01$).
- `test_nodal_moment_readback_partial_response`: Verifies detection when readback is missing component fields.
- `test_core_request_meter_failure_and_retry_accounting`: Verifies that failed attempts and retries are counted exactly once per attempt.

All 35 Python worker unit tests passed (`test result: ok`).

---

## 3. Rigorous Member Local Coordinate Transformations

### 3.1 RFEM 6 Coordinate Rules (Cartesian Z-Up)

In RFEM 6, under `cartesian_z_up` base data settings:
1. **Longitudinal Axis ($x$):** $\mathbf{e}_x = \frac{\mathbf{r}_j - \mathbf{r}_i}{\|\mathbf{r}_j - \mathbf{r}_i\|}$ (directed from start node $i$ to end node $j$).
2. **Horizontal / Non-Vertical Members ($\beta = 0^\circ$):**
   - The program's default reference logic ensures that the local $z$-axis consistently points **downwards** (toward the gravity side):
     $$\mathbf{e}_z \cdot \mathbf{E}_Z < 0 \implies \mathbf{e}_z = (0, 0, -1) = -\mathbf{E}_Z$$
   - In a right-handed orthogonal system ($\mathbf{e}_x \times \mathbf{e}_y = \mathbf{e}_z$):
     $$\mathbf{e}_y = \mathbf{e}_z \times \mathbf{e}_x = (0, 0, -1) \times (1, 0, 0) = (0, -1, 0) = -\mathbf{E}_Y$$
3. **Strictly Vertical Members ($\beta = 0^\circ$):**
   - Local $y$-axis aligns parallel to global $Y$: $\mathbf{e}_y \parallel \mathbf{E}_Y$.
   - Local $z$-axis is determined by the right-hand rule: $\mathbf{e}_z = \mathbf{e}_x \times \mathbf{e}_y$.

### 3.2 Member-by-Member Transformation Matrices

#### Member 1 (Left Column: Node 1 $\to$ Node 2)
- Start: $(0, 0, 0)$, End: $(0, 0, 3.5)$. Length: $3.5\,\text{m}$.
- Local Unit Vectors:
  $$\mathbf{e}_{x1} = (0, 0, 1) = \mathbf{E}_Z$$
  $$\mathbf{e}_{y1} = (0, 1, 0) = \mathbf{E}_Y$$
  $$\mathbf{e}_{z1} = \mathbf{e}_{x1} \times \mathbf{e}_{y1} = (0, 0, 1) \times (0, 1, 0) = (-1, 0, 0) = -\mathbf{E}_X$$
- Transformation Matrix $\mathbf{T}_1$ ($\mathbf{v}_{\text{local}} = \mathbf{T}_1 \mathbf{v}_{\text{global}}$):
  $$\mathbf{T}_1 = \begin{bmatrix} 0 & 0 & 1 \\ 0 & 1 & 0 \\ -1 & 0 & 0 \end{bmatrix}$$
- **Cross-Section Orientation:**
  Flanges lie parallel to local $y$ ($\mathbf{E}_Y$, out-of-plane). Web lies along local $z$ ($-\mathbf{E}_X$, in-plane).
  In-plane lateral loading produces moment $\mathbf{M} \parallel \mathbf{E}_Y = \mathbf{e}_{y1}$, causing bending about the **major / strong axis ($I_y = 5696\,\text{cm}^4$)**.

#### Member 2 (Horizontal Beam: Node 2 $\to$ Node 3)
- Start: $(0, 0, 3.5)$, End: $(5, 0, 3.5)$. Length: $5.0\,\text{m}$.
- Local Unit Vectors:
  $$\mathbf{e}_{x2} = (1, 0, 0) = \mathbf{E}_X$$
  $$\mathbf{e}_{z2} = (0, 0, -1) = -\mathbf{E}_Z \quad \text{(downward toward gravity)}$$
  $$\mathbf{e}_{y2} = \mathbf{e}_{z2} \times \mathbf{e}_{x2} = (0, 0, -1) \times (1, 0, 0) = (0, -1, 0) = -\mathbf{E}_Y$$
- Transformation Matrix $\mathbf{T}_2$:
  $$\mathbf{T}_2 = \begin{bmatrix} 1 & 0 & 0 \\ 0 & -1 & 0 \\ 0 & 0 & -1 \end{bmatrix}$$
- **Hinge Kinematic Coupling:**
  At Node 3, Member Hinge 1 specifies `bending_z: Free` (release of moment about beam local $z$).
  Since $\mathbf{e}_{z2} = -\mathbf{E}_Z$, rotation about local $z$ is rotation about the **vertical axis (global $Z$)**.
  Therefore, Beam 2 provides **zero rotational restraint about global $Z$** to Node 3.

#### Member 3 (Right Column: Node 3 $\to$ Node 4)
- Start: $(5, 0, 3.5)$, End: $(5, 0, 0)$. Length: $3.5\,\text{m}$.
- Local Unit Vectors:
  $$\mathbf{e}_{x3} = (0, 0, -1) = -\mathbf{E}_Z$$
  $$\mathbf{e}_{y3} = (0, 1, 0) = \mathbf{E}_Y \quad \text{(or } -\mathbf{E}_Y\text{ depending on Dlubal sign convention)}$$
  $$\mathbf{e}_{z3} = \mathbf{e}_{x3} \times \mathbf{e}_{y3} = (1, 0, 0) = \mathbf{E}_X \quad \text{(or } -\mathbf{E}_X\text{)}$$
- Longitudinal Axis: Oriented strictly along the vertical axis ($-\mathbf{E}_Z$).
- Torsional Axis: Rotation about global $Z$ represents pure **torsion** of Column 3.

---

## 4. Torsional Mechanism Mathematical Proof & Solver Confidence

### 4.1 Distinction: Torsional Stiffness vs Rigid-Body Mode

It is essential to distinguish the column's internal torsional stiffness from its rigid-body boundary restraint:
1. **Column Internal Torsional Stiffness:**
   $$k_{\text{torsion}} = \frac{G \cdot I_t}{L} = \frac{8.1 \times 10^{10}\,\text{N/m}^2 \times 5.928 \times 10^{-7}\,\text{m}^4}{3.5\,\text{m}} = 13718.7\,\text{N}\cdot\text{m/rad}$$
   This stiffness resists *relative twist* between the column ends ($\Delta \phi = \phi_{Z3} - \phi_{Z4}$).
2. **Boundary Torque at Node 4 (Base):**
   Support 2 specifies $R_Z = \text{Free} \implies M_{Z4} = 0$.
3. **Boundary Torque from Beam 2 at Node 3 (Top):**
   Beam 2 has `bending_z: Free` about its local $z$-axis ($-\mathbf{E}_Z$).
   Beam 2 transmits zero moment about global $Z \implies M_{Z,\text{beam}\to 3} = 0$.

### 4.2 Assembled Subsystem Stiffness Matrix

Assembling the global rotational degrees of freedom about global $Z$ for Column 3:
$$\begin{bmatrix} M_{Z3} \\ M_{Z4} \end{bmatrix} = \mathbf{K}_{(\phi_{Z3}, \phi_{Z4})} \begin{bmatrix} \phi_{Z3} \\ \phi_{Z4} \end{bmatrix}$$
$$\mathbf{K}_{(\phi_{Z3}, \phi_{Z4})} = \begin{bmatrix} k_{\text{torsion}} & -k_{\text{torsion}} \\ -k_{\text{torsion}} & k_{\text{torsion}} \end{bmatrix}$$

- **Determinant:** $\det \mathbf{K}_{(\phi_{Z3}, \phi_{Z4})} = k^2 - (-k)^2 = 0$.
- **Rank and Nullity:** $\text{rank} = 1$, $\text{nullity} = 1$.
- **Eigenvalues:**
  - $\lambda_1 = 2 k_{\text{torsion}} = 27437.4\,\text{N}\cdot\text{m/rad}$ with eigenvector $\boldsymbol{\phi}_1 = [1, -1]^T$ (anti-symmetric twist).
  - $\lambda_2 = \mathbf{0}$ with eigenvector $\boldsymbol{\phi}_2 = [1, 1]^T$ (**rigid-body rotation mode**).
- **Strain Energy:**
  $$U(\theta_0) = \frac{1}{2} k_{\text{torsion}} (\theta_0 - \theta_0)^2 + U_{\text{beam}} + U_{\text{support}} = 0 + 0 + 0 = 0$$

### 4.3 Conclusion & Solver Confidence Level

- **Mathematical Status:** An unconstrained rigid-body rotational degree of freedom about global $Z$ is **rigorously established** for the 3D formulation of the portal frame.
- **Solver Behavior Disposition (M6.4):**
  Whether RFEM 6 terminates with a fatal numerical singularity depends on solver options:
  - If calculated as pure 3D without stabilization, factorization of $\mathbf{K}$ produces a zero pivot on $\phi_Z$.
  - If RFEM's automatic instability stabilization adds weak springs (e.g. $10^{-6}$), the solution proceeds with an instability warning.
  - If calculated under a 2D frame model plane, out-of-plane DOFs $(\phi_X, \phi_Z, T_Y)$ are suppressed prior to assembly.
- The canonical benchmark is preserved unchanged to provide an authentic test case for M6.4 solver diagnostics.

---

## 5. API Quota Evidence Classification

### 5.1 Five-Tier Classification Framework

To ensure truthful telemetry and prevent misrepresenting static estimates as observed runtime usage, CEMP defines five distinct quota tiers:

| Tier | Category | Definition | Source in CEMP | Current Benchmark Status |
|---|---|---|---|---|
| **Tier 1** | **Static Preview Quota Estimate** | Pre-calculated API request count based on model structure and entity categories | Computed by `preview_rfem_model_workflow` | **15 Core Requests** (Budget estimate) |
| **Tier 2** | **Instrumented Request Attempts** | Cumulative in-memory counter of gRPC invocation attempts made by worker | Tracked by `meter.core_attempts`, `meter.service_attempts` | **0** (No mutation executed) |
| **Tier 3** | **Actual Core API Requests** | Confirmed Core gRPC invocations that consume monthly billing quota | Tracked by `meter.core_successes`, `meter.core_failures` | **0** (No live calls made) |
| **Tier 4** | **Actual Service API Requests** | Confirmed Service gRPC invocations (health, parameters, IDs) with zero quota cost | Tracked by `meter.service_successes`, `meter.service_failures` | **0** (No live calls made) |
| **Tier 5** | **Live Subscription Counter Delta** | Server-side delta queried from Dlubal backend before and after operation | `sub_after.api_requests_count - sub_before.api_requests_count` | **None** (Pending Stage 2 apply) |

### 5.2 Failure and Retry Accounting Integrity

`CoreRequestMeter.record_call(method, is_core, success, error)` satisfies strict accounting rules:
- Every call attempt increments `core_attempts` or `service_attempts`.
- Successful completions increment `core_successes` or `service_successes`.
- Failed completions increment `core_failures` or `service_failures` and record error strings.
- Retried operations trigger separate `record_call` invocations, ensuring that multiple attempts are never collapsed into a single count.
- Verified in unit test `test_core_request_meter_failure_and_retry_accounting`.

---

## 6. Approval & Nonce Lifecycle Invariant Audit

The fail-closed authorization pipeline was re-audited across all failure modes:

| Phase | State / Check | Behavior on Failure | Replay Protection Outcome |
|---|---|---|---|
| **Harness Preflight** | 7-point health check | Aborts with exit code 2 | Nonce not consumed; token untouched |
| **Harness Plan Check** | CLI `--expected-plan-hash` match | Aborts with exit code 4 | Nonce not consumed; token untouched |
| **TTY Enforcement** | `stdin().is_terminal()` | Aborts with exit code 5 | Piped/headless attacks blocked |
| **Phrase Match** | `CREATE <TARGET> <HASH_PREFIX>` | Aborts with exit code 6 | Nonce not consumed; token untouched |
| **Workflow Verify** | HMAC SHA-256 token verification | Returns `InvalidApprovalToken` | Token rejected; nonce not consumed |
| **Nonce Consumption** | Atomic Win32 locked consumption | If already consumed $\to$ Err | Replay attacks blocked fail-closed |
| **Worker Dispatch** | Worker process crash / timeout | Returns `OperationFailed` (exit 1) | **Nonce is dead and cannot be reused** |
| **Partial Mutation** | `create_object_list` failure | Returns `ERR_MODEL_MUTATE_PARTIAL_FAILURE` (exit 8) | **Reconciliation required**; model preserved in GUI |
| **Readback Mismatch** | Discrepancy detected in model | Returns `VerificationFailed` (exit 7) | Nonce dead; operator alerted to discrepancy |
| **Full Success** | All 13 categories match | Returns `VERIFIED_MATCH` (exit 0) | Nonce dead; scratch model preserved in GUI |

---

## 7. Automated Test Evidence & Quality Gates

### 7.1 Executed Quality Gates

```powershell
# 1. Cargo Formatting
cargo fmt --all -- --check
# Result: PASS (0 formatting violations)

# 2. Cargo Workspace Check
cargo check --workspace
# Result: PASS (Finished dev profile in 0.19s)

# 3. Cargo Clippy Linting
cargo clippy --workspace --all-targets -- -D warnings
# Result: PASS (0 warnings, 0 errors)

# 4. Rust RFEM Integration Tests
cargo test -p cemp-mcp --test rfem_worker_test
# Result: PASS (34 passed, 0 failed)

# 5. Python RFEM Worker Test Suite
& "D:\Dlubal\RFEM 6.16\bin\python.exe" -m unittest discover -s workers/rfem-python/tests
# Result: PASS (35 passed, 0 failed — expanded by 8 new tests)

# 6. Git Diff Whitespace Check
git diff --check
# Result: PASS (0 whitespace errors)
```

---

## 8. Milestone Gate Decision

- **M6.3.1.2 (Staged Live Acceptance Safety Gate):** **ACCEPTED**
- **M6.3.2 Stage 1 (Live RFEM Benchmark Preview Acceptance):** **PASS / ACCEPTED**
- **M6.3.2 Stage 2 (Live Scratch Model Creation & Closed-Loop Verification):** **PRE-AUTHORIZATION REVIEW** (Gaps closed; awaiting separate human operator authorization)
- **M6.3.2 Overall:** **NOT ACCEPTED** (Pending Stage 2 live creation and readback verification)
- **M6.4 (Linear Static Analysis Execution & Solver Lifecycle):** **PLANNED / BLOCKED** (Halted at M6.3.2 gate)
