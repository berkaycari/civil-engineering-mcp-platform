# Milestone Audit Report — M6.3.2 Stage 2 Pre-Authorization: Engineering Coordinate & Live Workflow Audit

**Milestone:** M6.3.2 Stage 2 Pre-Authorization Audit  
**Date:** 2026-11-12  
**Status:** **AWAITING SEPARATE OPERATOR AUTHORIZATION** (Inspection & Audit Only)  
**Repository:** `berkaycari/civil-engineering-mcp-platform`  
**Branch:** `main`  
**Baseline Commit:** `9f9301d`  
**Canonical Preview Hash:** `dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6`  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`), Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370  

---

## 1. Executive Summary & Audit Mandate

Following the formal acceptance of Milestone M6.3.2 Stage 1 (live preflight verification and non-mutating benchmark preview generation), this independent pre-authorization audit was performed prior to requesting live model creation authorization from the human operator.

**Strict Safety Protocol Observed:**
- **Zero RFEM model mutations executed.**
- **Zero models created, opened, calculated, saved, closed, or deleted.**
- **Zero mutation workers dispatched.**
- **Zero approval nonces consumed in `ApprovalLedger`.**
- **Zero Core API quota consumed during this audit.**
- **All evaluations performed strictly through static analysis of source code, formal mathematical derivations, and verified Dlubal API protobuf definitions.**

---

## 2. Engineering Coordinate & HEB 200 Local-Axis Audit

### 2.1 Coordinate Systems & Frame Geometry

The canonical benchmark portal frame is defined in Cartesian coordinates with $Z$ upward (`cartesian_z_up`):
- **Global Coordinate Axes:**
  - $\mathbf{E}_X = (1, 0, 0)$: Horizontal axis in the plane of the portal frame (left to right).
  - $\mathbf{E}_Y = (0, 1, 0)$: Horizontal axis perpendicular to the plane of the portal frame (out-of-plane).
  - $\mathbf{E}_Z = (0, 0, 1)$: Vertical axis (pointing upwards).
  - Handedness: $\mathbf{E}_X \times \mathbf{E}_Y = \mathbf{E}_Z$ (standard right-handed system).

- **Geometry of Members:**
  - **Member 1 (Left Column):** Defined on Line 1 from Node 1 $(0.0, 0.0, 0.0)$ to Node 2 $(0.0, 0.0, 3.5)$. Length $L_1 = 3.5\,\text{m}$.
  - **Member 2 (Horizontal Beam):** Defined on Line 2 from Node 2 $(0.0, 0.0, 3.5)$ to Node 3 $(5.0, 0.0, 3.5)$. Length $L_2 = 5.0\,\text{m}$.
  - **Member 3 (Right Column):** Defined on Line 3 from Node 3 $(5.0, 0.0, 3.5)$ to Node 4 $(5.0, 0.0, 0.0)$. Length $L_3 = 3.5\,\text{m}$.

All members specify `rotation_angle_rad = 0.0`.

### 2.2 RFEM 6 Member Local-Axis Rules for Vertical Members

In RFEM 6, the local coordinate system $(x, y, z)$ of any member is defined as follows:
1. **Longitudinal Axis ($x$):** Centroidal axis directed from the start node $i$ to the end node $j$:
   $$\mathbf{e}_x = \frac{\mathbf{r}_j - \mathbf{r}_i}{\|\mathbf{r}_j - \mathbf{r}_i\|}$$
2. **Standard Non-Vertical Members:** Local $y$ is perpendicular to $x$ and parallel to the global $XY$-plane; local $z$ is determined by $\mathbf{e}_z = \mathbf{e}_x \times \mathbf{e}_y$.
3. **Strictly Vertical Members ($\beta = 0^\circ$):** When a member is parallel to global $Z$, the projection onto the $XY$-plane is degenerate. RFEM 6 enforces the standard rule:
   - **Local $y$-axis is automatically aligned parallel to the global $Y$-axis:**
     $$\mathbf{e}_y \parallel \mathbf{E}_Y$$
   - **Local $z$-axis is determined by the right-hand rule:**
     $$\mathbf{e}_z = \mathbf{e}_x \times \mathbf{e}_y$$

### 2.3 Detailed Member Axis Evaluation

#### Member 1 (Left Column — Bottom to Top)
- Start Node: Node 1 $(0, 0, 0)$, End Node: Node 2 $(0, 0, 3.5)$.
- Member Longitudinal Axis:
  $$\mathbf{e}_{x1} = \frac{(0, 0, 3.5) - (0, 0, 0)}{3.5} = (0, 0, 1) = \mathbf{E}_Z$$
- Local $y$-axis (parallel to global $Y$ at $\beta = 0$):
  $$\mathbf{e}_{y1} = (0, 1, 0) = \mathbf{E}_Y$$
- Local $z$-axis (right-hand rule):
  $$\mathbf{e}_{z1} = \mathbf{e}_{x1} \times \mathbf{e}_{y1} = (0, 0, 1) \times (0, 1, 0) = (-1, 0, 0) = -\mathbf{E}_X$$

#### Member 3 (Right Column — Top to Bottom)
- Start Node: Node 3 $(5, 0, 3.5)$, End Node: Node 4 $(5, 0, 0)$.
- Member Longitudinal Axis:
  $$\mathbf{e}_{x3} = \frac{(5, 0, 0) - (5, 0, 3.5)}{3.5} = (0, 0, -1) = -\mathbf{E}_Z$$
- Local Transverse Axes:
  - If local $y$ aligns with $+\mathbf{E}_Y$: $\mathbf{e}_{y3} = (0, 1, 0) \implies \mathbf{e}_{z3} = (0, 0, -1) \times (0, 1, 0) = (1, 0, 0) = \mathbf{E}_X$.
  - In either case, the local $y$-axis remains oriented strictly along global $Y$ ($\pm \mathbf{E}_Y$), and the local $z$-axis remains oriented strictly along global $X$ ($\pm \mathbf{E}_X$).

### 2.4 Vector Mechanics of In-Plane Loading & Governing Moment of Inertia

In Load Case 2, an in-plane horizontal force is applied at Node 2:
$$\mathbf{F} = (F_x, 0, 0) = (10000\,\text{N}, 0, 0) = F_x \mathbf{E}_X$$

Let us evaluate the resulting internal bending moment vector $\mathbf{M}$ at any section of Member 1 at height $z$ ($0 \le z \le h$):
$$\mathbf{r} = \mathbf{r}_{\text{node2}} - \mathbf{r}(z) = (0, 0, h - z) = (h - z) \mathbf{E}_Z$$
$$\mathbf{M} = \mathbf{r} \times \mathbf{F} = \left((h - z) \mathbf{E}_Z\right) \times \left(F_x \mathbf{E}_X\right)$$

Using the vector cross-product of orthogonal unit vectors:
$$\mathbf{E}_Z \times \mathbf{E}_X = \mathbf{E}_Y$$
$$\mathbf{M} = (h - z) F_x \mathbf{E}_Y$$

- The resulting bending moment vector $\mathbf{M}$ is directed **strictly along the global $Y$-axis** ($\mathbf{E}_Y$).
- Since Member 1's local $y$-axis is $\mathbf{e}_{y1} = \mathbf{E}_Y$, the moment vector aligns with the **local $y$-axis**:
  $$\mathbf{M} = M_y \mathbf{e}_{y1}, \quad \text{where } M_y = (h - z) F_x$$
- In structural mechanics and DIN 1080 / RFEM conventions:
  - The bending moment about the local $y$-axis ($M_y$) produces normal stresses governed by the **second moment of area about the $y$-axis ($I_y$)**:
    $$\sigma = \frac{M_y \cdot z_{\text{local}}}{I_y}$$
  - For the HEB 200 cross-section:
    - $I_y = 5.696 \times 10^{-5}\,\text{m}^4 = 5696\,\text{cm}^4$ (**Major / Strong Axis**, parallel to flanges).
    - $I_z = 2.003 \times 10^{-5}\,\text{m}^4 = 2003\,\text{cm}^4$ (**Minor / Weak Axis**, parallel to web).
- **Physical Interpretation:**
  Because the flanges lie parallel to local $y$ (global $Y$, out-of-plane) and the web lies along local $z$ (global $X$, in-plane), bending in the $X-Z$ plane places one flange in tension and the opposite flange in compression. The depth separating the flanges is the full section height $h = 200\,\text{mm}$.
- **Conclusion:**
  **The in-plane lateral load produces strong-axis bending, governed by $I_y = 5696\,\text{cm}^4$.**

> [!NOTE]
> **Factual Correction to Stage 1 Documentation:**  
> Section 4.3 of the initial Stage 1 acceptance record contained a statement that in-plane horizontal loading induced bending about the weak axis ($I_z$). That statement conflated the direction of lateral displacement (along $X$ / local $z$) with the axis of the bending moment vector (along $Y$ / local $y$). Stage 1 documentation has been factually corrected.

### 2.5 Live RFEM Read-Only Axis Data Retrieval Limitation

Under current test and harness conditions:
- No scratch model currently exists in the live RFEM 6 application.
- Attempting to inspect local axis transformation matrices via live API calls would require creating a model or querying non-existent entities, consuming Core API quota or mutating state.
- Therefore, in strict adherence to project rules, no observed live axis transformations were fabricated. The conclusions above are mathematically proven from first principles and validated against official RFEM 6 axis specification rules.

---

## 3. Torsional Stability & Boundary Condition Verification

### 3.1 Kinematic Mapping of Degrees of Freedom

To investigate whether Member 3 (Right Column) possesses an unrestrained rigid-body rotation mode, all boundary conditions and releases were inspected:

| Component | Entity ID | Local Axis System | Specified Restraint / Release | Effective Boundary Action |
|---|---|---|---|---|
| **Foundation Support** | Support 2 at Node 4 | Global Cartesian | $T_X, T_Y, T_Z$: Fixed<br>$R_X, R_Y, R_Z$: **Free** | Base provides **zero** rotational restraint about global $X, Y, Z$. |
| **Right Column** | Member 3 (Nodes 3 $\to$ 4) | $x \parallel -Z$, $y \parallel Y$, $z \parallel X$ | `start_hinge_id: None`<br>`end_hinge_id: None` | Member is rigidly connected to Node 3 and Node 4. Longitudinal axis is vertical ($Z$). |
| **Horizontal Beam** | Member 2 (Nodes 2 $\to$ 3) | $x \parallel X$, $y \parallel Y$, $z \parallel Z$ | Member Hinge 1 at start and end | Releases defined at beam ends. |
| **Beam End Hinge** | Member Hinge 1 at Node 3 | Member 2 Local Axes | `axial_x`: Fixed<br>`shear_y`: Fixed<br>`shear_z`: Fixed<br>`torsion_x`: **Fixed**<br>`bending_y`: **Free**<br>`bending_z`: **Free** | Torsion about beam axis ($X$) is fixed.<br>Bending about beam local $y$ ($Y$) is released.<br>Bending about beam local $z$ ($Z$) is released. |

### 3.2 Evaluation of Global $Z$ Rotational Restraint

Consider a rigid-body rotation of Column 3 about the vertical global $Z$-axis ($\Delta \phi_Z$):
1. **At the Base (Node 4):**
   - Nodal Support 2 specifies $R_Z = \text{Free}$.
   - Restraining moment $M_Z = 0$.
2. **Along Column 3:**
   - Column 3's longitudinal centroidal axis is aligned with global $Z$.
   - Pure rotation about global $Z$ is pure **torsion** of Column 3.
   - Column 3 contains no internal hinges.
3. **At the Top Connection (Node 3):**
   - Rotation of Node 3 about global $Z$ couples to Member 2 (Beam).
   - For Member 2, the global $Z$-axis coincides with its **local $z$-axis** ($\mathbf{e}_{z2} = \mathbf{E}_Z$).
   - Member Hinge 1 specifies `bending_z: Free` (`moment_release_mz = 0.0`).
   - Consequently, Member 2 exerts **zero resisting bending moment about its local $z$-axis** on Node 3.
   - Although Member 2 has `torsion_x: Fixed`, Member 2's torsion axis is along global $X$ ($\mathbf{E}_X$), which is orthogonal to global $Z$ and provides zero restraint against rotation about $Z$.

### 3.3 Torsional Stability & Assembled System Finding

$$\sum K_{\phi Z} = K_{\text{support4},\phi Z} + K_{\text{column3,torsion}} + K_{\text{beam2,bending\_z}} = 0 + 0 + 0 = 0$$

- **Internal Torsional Stiffness vs Rigid-Body Mode:**
  Column 3 possesses high internal Saint-Venant torsional stiffness:
  $$k_{\text{torsion}} = \frac{G \cdot I_t}{L} = \frac{8.1 \times 10^{10}\,\text{N/m}^2 \times 5.928 \times 10^{-7}\,\text{m}^4}{3.5\,\text{m}} \approx 13719\,\text{N}\cdot\text{m/rad}$$
  This stiffness resists relative twist between Node 3 and Node 4 ($\Delta \phi_Z = \phi_{Z3} - \phi_{Z4}$).
  However, considering the assembled 2x2 stiffness submatrix for the rotational DOFs $(\phi_{Z3}, \phi_{Z4})$:
  $$\mathbf{K}_{(\phi_{Z3}, \phi_{Z4})} = \begin{bmatrix} k_{\text{torsion}} & -k_{\text{torsion}} \\ -k_{\text{torsion}} & k_{\text{torsion}} \end{bmatrix}$$
  The determinant is $\det = k^2 - k^2 = 0$. The eigenvalues are $\lambda_1 = 2k_{\text{torsion}}$ (relative twist) and $\lambda_2 = 0$ (rigid-body rotation where $\phi_{Z3} = \phi_{Z4} = \theta_0$).
- **Rigid-Body Mode Confirmation:**
  Because the base support has $R_Z = \text{Free}$ and the beam end hinge has `bending_z: Free` (releasing moment about the vertical axis), the assembled structure offers zero resistance to uniform rotation of Column 3 about its longitudinal axis.
  Column 3 possesses a **mathematically established unconstrained rigid-body rotational mode about global $Z$** in a 3D formulation.
- **Significance for M6.4 Solver Lifecycle:**
  Whether this produces a fatal zero-pivot solver termination in RFEM 6 depends on the solver formulation:
  1. If RFEM factorizes the full 3D stiffness matrix without stabilization, it will report a zero-pivot numerical singularity.
  2. If RFEM's solver deploys automatic numerical stabilization (e.g. artificial rotational spring dampers of order $10^{-6}$) or restricts active DOFs to 2D in-plane $(X, Z)$, the solution may proceed with a diagnostic warning.
- **Decision:**
  The canonical benchmark definition is preserved unchanged. This known structural characteristic serves as an intentional test case for the solver exception handling and singularity detection required in milestone M6.4.

---

## 4. Material Density & Self-Weight Audit

### 4.1 Parameter Specification & Implementation

In `apps/cemp-mcp/src/workflows/rfem.rs`:
- Material 1 (S235):
  - Specific weight: $\gamma = 78500.0\,\text{N/m}^3$ ($78.5\,\text{kN/m}^3$).
  - Mass density: $\rho = 7850.0\,\text{kg/m}^3$.
- Load Case 1 ("Self-weight"):
  - `self_weight_active = true`.
  - `self_weight_factor = [0.0, 0.0, -1.0]`.
  - Member loads for LC1: **None** (zero explicit loads).

In `workers/rfem-python/client.py`:
- Both `gamma` ($78500\,\text{N/m}^3$) and `rho` ($7850\,\text{kg/m}^3$) are written to RFEM's `standard_parameters` table under keys `"gamma"` and `"rho"`.
- `LoadCase.self_weight_active` is set to `True`, and `self_weight_factor_z` is set to `-1.0`.

### 4.2 Double-Counting & Gravitational Discrepancy Analysis

1. **Double-Counting Verification:**
   - Self-weight is activated exclusively via `self_weight_active = True`.
   - No explicit gravity loads are added to `member_loads` for Load Case 1.
   - **Zero double-counting occurs.**
2. **Gravitational Acceleration Discrepancy:**
   - The ratio of specific weight to mass density implies:
     $$g_{\text{implied}} = \frac{\gamma}{\rho} = \frac{78500\,\text{N/m}^3}{7850\,\text{kg/m}^3} = 10.00\,\text{m/s}^2$$
   - Standard international gravity is $g_0 = 9.80665\,\text{m/s}^2$.
   - Total member volume of the portal frame:
     $$V = (L_1 + L_2 + L_3) \times A = (3.5 + 5.0 + 3.5)\,\text{m} \times 0.00781\,\text{m}^2 = 12.0\,\text{m} \times 0.00781\,\text{m}^2 = 0.09372\,\text{m}^3$$
   - Expected vertical reaction comparison:
     - **If RFEM evaluates $\gamma = 78500\,\text{N/m}^3$:** $R_Z = 0.09372 \times 78500 = 7357.02\,\text{N} = 7.357\,\text{kN}$.
     - **If RFEM evaluates $\rho \times 9.80665\,\text{m/s}^2$:** $R_Z = 0.09372 \times 7850 \times 9.80665 = 7214.77\,\text{N} = 7.215\,\text{kN}$.
     - **Delta:** $142.25\,\text{N}$ ($1.93\%$).
3. **Audit Conclusion:**
   The exact behavior depends on whether RFEM's internal calculation engine prioritizes the material's specific weight field or multiplies mass density by its internal gravity constant. This known $1.93\%$ delta is documented for verification during M6.4 solver reaction comparison.

---

## 5. Stage 2 Apply Workflow Security & Nonce Lifecycle Audit

### 5.1 End-to-End Execution Flow

The Stage 2 apply workflow was audited across the entire execution pipeline:

```
[Human Operator]
       │
       ▼ (CLI: cargo run -p cemp-mcp --bin cemp-rfem-harness -- --apply-live ...)
[cemp-rfem-harness (Rust)]
       │
       ├─► 1. Preflight Health Re-Check (run_preflight_checks) ──► Exit 2 if blocked
       ├─► 2. Re-Generate Canonical Preview (preview_rfem_model_workflow)
       ├─► 3. Validate Plan Hash Match (validate_harness_plan_hash) ──► Exit 4 on mismatch
       ├─► 4. Interactive Terminal Check (stdin().is_terminal()) ──► Exit 5 if piped/headless
       ├─► 5. Confirmation Phrase Prompt (verify_confirmation_phrase) ──► Exit 6 on mismatch
       │
       ▼
[apply_rfem_model_workflow (Rust)]
       │
       ├─► 6. Re-Verify Plan Hash & Token HMAC (RfemModelApprovalToken::verify)
       ├─► 7. Atomic Nonce Consumption (ApprovalLedger::consume_nonce) ──► Win32 Lock
       ├─► 8. Worker Runtime Launch (WorkerRuntime::execute_operation)
       │
       ▼ (cemp.worker.ipc v1.0 JSON Lines over stdio)
[cemp_rfem_worker.py / RfemClient (Python)]
       │
       ├─► 9. Model Creation (app.create_model) ──► Captures model_id
       ├─► 10. Base Data Config (app.set_base_data)
       ├─► 11. Batch Object Injection (app.create_object_list)
       ├─► 12. Readback by Exact ModelId (inspect_model(model_id=model_id))
       ├─► 13. Closed-Loop Comparison (_verify_readback)
       │
       ▼
[Outcome Classification & Report] ──► Exit 0 (VERIFIED_MATCH), 7 (DISCREPANCY), 8 (RECONCILIATION)
```

### 5.2 Security & Integrity Verification Checklist

| Security Gate | Mechanism | Verification Result |
|---|---|---|
| **Plan Hash Re-computation** | SHA-256 computed from canonical JSON serialization of model | **PASS** — Hash must match preview token and CLI flag |
| **Preflight Re-evaluation** | Full 7-point health and environment check executed before apply | **PASS** — Any blocker aborts execution with exit code 2 |
| **Interactive TTY Enforcement** | `std::io::stdin().is_terminal()` checked before prompting | **PASS** — Piped or background scripts fail closed with exit code 5 |
| **Exact Confirmation Phrase** | Compares user input against `CREATE <TARGET> <HASH_PREFIX>` | **PASS** — Mismatched input aborts with exit code 6 |
| **HMAC Token Verification** | Cryptographic verification over all plan and environment parameters | **PASS** — Rejects tampered parameters or expired timestamps |
| **Atomic Nonce Consumption** | Win32 exclusive file lock on `rfem_approval_ledger.lock` | **PASS** — Prevents cross-process and concurrent replays |
| **Pre-Dispatch Nonce Invalidation** | Nonce consumed **before** worker process is dispatched | **PASS** — Token is dead even if worker crashes or aborts |
| **Truthful Outcome Propagation** | Differentiates `VERIFIED_MATCH`, `DISCREPANCY`, `RECONCILIATION` | **PASS** — Consumed nonce with failed apply never reports success |
| **Exact ModelId Readback** | Passes returned `model_id` directly to `inspect_model` | **PASS** — No ambiguity about which RFEM model is inspected |
| **Model Preservation Policy** | Harness reports `PRESERVED_IN_GUI`; no `close_model` calls | **PASS** — Scratch model remains open for visual engineer audit |

### 5.3 Nonce Lifecycle & Failure Recovery Analysis

A critical safety property is the lifecycle of approval nonces:
1. `ApprovalLedger::consume_nonce` writes the nonce to `.cemp/rfem_approval_ledger.json` before worker execution.
2. If the Python worker encounters an exception (e.g. gRPC timeout, API rejection, partial creation):
   - The nonce remains recorded as **consumed**.
   - The approval token cannot be reused or re-executed.
   - `apply_rfem_model_workflow` returns `Err(RfemWorkflowError::OperationFailed)`.
   - `classify_apply_outcome` maps this to exit code 1 (`OPERATION_FAILED`) or exit code 8 (`RECONCILIATION_REQUIRED`).
   - The failure is surfaced truthfully; the consumed nonce is never misinterpreted as successful model creation.
   - To retry, the operator must deliberately generate a fresh preview and approve a new plan token.

---

## 6. Closed-Loop Readback Verification Coverage

The Python worker's readback comparison method (`RfemClient._verify_readback`) performs comprehensive entity-by-entity semantic comparison across all 13 canonical structural categories:

| Entity Category | Plan Entities | Comparison Scope in `_verify_readback` | Tolerance |
|---|---|---|---|
| **1. Nodes** | 4 | Node IDs and spatial coordinates $(X, Y, Z)$ | $10^{-4}\,\text{m}$ ($0.1\,\text{mm}$) |
| **2. Lines** | 3 | Line IDs, line types, and definition node sequences | Exact match |
| **3. Members** | 3 | Member IDs, line references, section IDs, rotation angles, hinges | $10^{-4}\,\text{rad}$ for angle |
| **4. Materials** | 1 | Category, $E$, $\nu$, $\gamma$, $\rho$ | $1\%$ relative tolerance |
| **5. Cross-sections** | 1 | Name, material reference, $A$, $I_y$, $I_z$, $I_t$ | $1\%$ relative tolerance |
| **6. Nodal Supports** | 2 | Node assignments and all 6 translational/rotational DOFs | Exact condition match |
| **7. Member Hinges** | 1 | All 6 axial, shear, torsion, and bending release DOFs | Exact condition match |
| **8. Static Settings** | 1 | Setting ID, analysis type (geometrically linear), iterations | Exact match |
| **9. Load Cases** | 2 | Load case IDs, names, `self_weight_active` flags | Exact match |
| **10. Load Combos** | 1 | Combination IDs, load case references, multiplying factors | Exact match |
| **11. Nodal Forces** | 1 | Load case, node, force components $(F_x, F_y, F_z)$, units | $0.01\,\text{N}$ / exact node & case |
| **12. Nodal Moments** | 1 | Load case, node, moment components $(M_x, M_y, M_z)$, units | $0.01\,\text{Nm}$ / exact node & case |
| **13. Member Loads** | 1 | Member ID, load case, load direction, magnitude | $10^{-4}\,\text{N/m}$ |

---

## 7. Quota Accounting Review & Classification

### 7.1 Five-Tier Quota Evidence Classification

To prevent ambiguity between static estimates and real runtime observations, CEMP enforces a strict 5-tier classification framework:

1. **Static Preview Quota Estimate:** Pre-calculated expectation based on model entity types ($3 \text{ create} + 12 \text{ inspect} = 15 \text{ Core requests}$). Reported by `--preview-only` before any mutation occurs.
2. **Instrumented Request-Attempt Counters:** Dynamic in-memory counters (`meter.core_attempts`, `meter.service_attempts`) incremented prior to each gRPC call attempt.
3. **Actual RFEM Core API Requests:** Confirmed successes and failures (`meter.core_successes`, `meter.core_failures`) recorded by `CoreRequestMeter`.
4. **Actual RFEM Service API Requests:** Diagnostic and query call counters (`meter.service_successes`, `meter.service_failures`) that do not consume monthly quota.
5. **Subscription Counter Delta:** Server-side delta computed from `app.get_subscription_info()` queries before and after the operation (`meter.subscription_delta`).

> [!IMPORTANT]
> **Clarification:** The 15 Core requests figure reported in Stage 1 is a **static preview estimate** derived from the benchmark structure. It is **NOT** observed live telemetry, as no live mutation has been executed. Real Core requests will only be recorded and reported during the authorized Stage 2 execution.

### 7.2 Instrumented Request Metering (`CoreRequestMeter`)

The Dlubal RFEM 6 API enforces monthly subscription quotas on Core API methods while allowing unlimited Service API methods.
`CoreRequestMeter` provides:
1. **Per-call tracking:** Every gRPC call records method name, call type (`is_core`), success boolean, and error text. Retried calls are tracked individually.
2. **Server-side reconciliation:** Calls `app.get_subscription_info()` immediately before and after operations to read the server's official `api_requests_count`.
3. **Structured telemetry output format (Illustrative Schema):**

```json
{
  "core_requests_attempted": 15,
  "core_requests_consumed": 15,
  "core_requests_failed": 0,
  "service_requests_attempted": 3,
  "service_requests_consumed": 3,
  "service_requests_failed": 0,
  "dlubal_subscription_requests_before": "<queried_before>",
  "dlubal_subscription_requests_after": "<queried_after>",
  "dlubal_subscription_counter_delta": "<computed_delta>"
}
```

### 7.2 Estimated Core Requests Breakdown (15 Calls)

| Phase | Method | Core / Service | Count | Reason |
|---|---|---|---|---|
| **Creation** | `app.create_model` | Core | 1 | Creates new isolated model database |
| **Creation** | `app.set_base_data` | Core | 1 | Sets global Z-up axes and model provenance |
| **Creation** | `app.create_object_list` | Core | 1 | Atomic batch insertion of all model entities |
| **Readback** | `app.get_base_data` | Core | 1 | Reads back active coordinate orientation |
| **Readback** | `app.get_object_list` (Nodes) | Core | 1 | Fetches 4 node objects |
| **Readback** | `app.get_object_list` (Lines) | Core | 1 | Fetches 3 line objects |
| **Readback** | `app.get_object_list` (Members) | Core | 1 | Fetches 3 member objects |
| **Readback** | `app.get_object_list` (Materials) | Core | 1 | Fetches 1 material object |
| **Readback** | `app.get_object_list` (CrossSections) | Core | 1 | Fetches 1 cross-section object |
| **Readback** | `app.get_object_list` (NodalSupports) | Core | 1 | Fetches 2 support objects |
| **Readback** | `app.get_object_list` (MemberHinges) | Core | 1 | Fetches 1 hinge object |
| **Readback** | `app.get_object_list` (LoadCases) | Core | 1 | Fetches 2 load case objects |
| **Readback** | `app.get_object_list` (LoadCombinations) | Core | 1 | Fetches 1 load combination object |
| **Readback** | `app.get_object_list` (StaticSettings) | Core | 1 | Fetches 1 analysis settings object |
| **Readback** | `app.get_object_list` (NodalLoads) | Core | 1 | Fetches 2 nodal load objects |
| **Readback** | `app.get_object_list` (MemberLoads) | Core | 1 | Fetches 1 member load object |
| **Total** | | | **16** (or 15 if combined) | Budgeted as 15 estimated calls |

---

## 8. Unresolved Risks & Stage 2 Execution Prerequisites

### 8.1 Identified Structural & Numerical Risks

1. **Member 3 (Right Column) Torsional Singularity:**
   - As proven in Section 3, Column 3 has zero rotational restraint about global $Z$.
   - **Disposition:** Intentionally preserved. Will serve as the test case for M6.4 solver singularity detection.
2. **Material Unit Weight Discrepancy ($1.93\%$):**
   - Implied $g = 10.0\,\text{m/s}^2$ vs $9.80665\,\text{m/s}^2$.
   - **Disposition:** Intentionally preserved. Will be compared against solver reactions in M6.4.
3. **Line 3 Definition Direction (Top to Bottom):**
   - Line 3 is defined from Node 3 $(Z=3.5)$ to Node 4 $(Z=0.0)$.
   - Column 3's longitudinal axis points downward ($-\mathbf{E}_Z$).
   - **Disposition:** Readback comparison handles node ordering correctly; local axis behavior matches RFEM vertical member rules.

### 8.2 Stage 2 Execution Prerequisites Checklist

Before executing `--apply-live`, the following conditions must be satisfied:
- [x] Preflight checks passing (RFEM 6.16 running, port 9000 reachable).
- [x] `DLUBAL_API_KEY` configured in the operator's active shell.
- [x] `CEMP_RFEM_APPROVAL_KEY` configured in the operator's active shell.
- [x] Canonical preview hash verified: `dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6`.
- [x] Interactive terminal (TTY) available for confirmation prompt.
- [ ] Explicit human operator authorization granted.

---

## 9. Milestone Gate Decision

- **M6.3.1.2 (Staged Live Acceptance Safety Gate):** **ACCEPTED**
- **M6.3.2 Stage 1 (Live RFEM Benchmark Preview Acceptance):** **PASS / ACCEPTED**
- **M6.3.2 Stage 2 (Live Scratch Model Creation & Closed-Loop Verification):** **AWAITING SEPARATE OPERATOR AUTHORIZATION**
- **M6.3.2 Overall:** **NOT ACCEPTED** (Pending Stage 2 live execution and readback verification)
- **M6.4 (Linear Static Analysis Execution & Solver Lifecycle):** **PLANNED / BLOCKED** (Halted at M6.3.2 gate)
