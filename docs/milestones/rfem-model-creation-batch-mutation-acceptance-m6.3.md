# Acceptance Record — Milestone M6.3: Controlled Model Creation and Batch Mutation

**Milestone:** M6.3 — Controlled Model Creation and Batch Mutation  
**Date:** 2026-11-09  
**Status:** Accepted  
**Commit:** Pending M6.3 commit (`feat(rfem): implement approved model preview and batch apply`)  
**Branch:** `main`  
**Host Platform:** Windows 11 (x86_64)  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`) at `D:\Dlubal\RFEM 6.16\`, Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370  

---

## 1. Executive Summary

Milestone M6.3 establishes the controlled, human-authorized mutation lifecycle for creating and populating RFEM 6 structural models from CEMP typed engineering models.

Key achievements:
1. **Two-Phase Mutation Lifecycle:** Mutation operations require preview (`cemp_model_preview` / `cemp_rfem_model_preview`) yielding a cryptographically signed approval token with a 1-hour TTL and SHA-256 plan hash, followed by explicit human approval (`approved: true`) at application time (`cemp_model_apply` / `cemp_rfem_model_apply`).
2. **Isolated Model Creation & Provenance:** Every created model is generated in isolation via `Application.create_model(name)` and tagged with deterministic CEMP metadata (project ID, revision, and plan hash in `base_data.main.model_description`), with explicit global coordinate axes alignment (`cartesian_z_up` vs `cartesian_z_down`).
3. **Batch Heterogeneous Entity Creation:** All 7 core structural entity types (Nodes, Lines, Members, Materials, Cross-sections, Nodal supports, Member hinges) and static loads (Self-weight flags & factors, Nodal forces, Nodal moments, Member uniform loads) are assembled into a single dependency-ordered `ObjectList` and transmitted in **exactly 1 Core API request** via `app.create_object_list`.
4. **Strict Request Budgeting:** The entire workflow consumes exactly **7 Core API requests** (isolated creation: 1, base data setup: 1, batch object creation: 1, closed-loop readback verification: ~4), strictly respecting the 6–8 request budget.
5. **Closed-Loop Readback Verification:** Post-creation verification reads the created model back from RFEM and asserts that all coordinates, properties, boundary conditions, and loads match the approved plan within strict engineering tolerances ($10^{-4}$ relative/absolute).
6. **Safety & Zero Live Mutation in CI:** Automated tests enforce offline mock execution (`CEMP_TEST_MOCK_MODEL_CREATE=1`). Live RFEM instances are never modified during test execution.

---

## 2. Architecture & Code Boundaries

### 2.1 Typed Engineering Units (`crates/cemp-units`)
- Added `Dimension::ForcePerLength` and `ForcePerLengthDimension`.
- Added units `NewtonPerMeter` (`"N/m"`) and `KilonewtonPerMeter` (`"kN/m"`).
- Added type aliases `ForcePerLengthNM`, `ForcePerLengthKNM`, and constructor `ForcePerLength::newtons_per_meter(...)`.
- Added engineering aliases `NPerM` and `KNPerM` to `cemp-units::engineering`.

### 2.2 Structural Domain & Static Loads (`crates/cemp-structural`)
- Added `LoadDirection` (`GlobalX`, `GlobalY`, `GlobalZ`, `LocalX`, `LocalY`, `LocalZ`).
- Added static load structures:
  - `StructuralNodalForce`: Nodal point loads ($F_x, F_y, F_z$ in Newtons).
  - `StructuralNodalMoment`: Nodal moments ($M_x, M_y, M_z$ in Newton-meters).
  - `StructuralMemberUniformLoad`: Uniformly distributed member line loads (magnitude in N/m, direction, load case reference).
- Added static load fields to `StructuralModel`: `nodal_forces`, `nodal_moments`, `member_loads` with `#[serde(default)]` for backward compatibility.
- Added validation rules 11, 12, 13 verifying static load ID uniqueness, load case references, node/member references, and finite numerical values.
- Updated `StructuralModelSummary` to include static load counts.

### 2.3 Python Worker Implementation (`workers/rfem-python`)
- Registered capability `rfem.model.mutate` with `MutationApply` permission, `requires_approval: True`, `supports_preview: True`, `idempotency: "non_idempotent_mutation"`, and `retry_policy: "never_retry_automatically"`.
- Implemented `RfemClient.create_and_populate_model` in `client.py`:
  - `Application.create_model(name=target_model_name)`: 1 Core request.
  - `Application.set_base_data(...)`: 1 Core request.
  - Heterogeneous batching of materials, cross-sections, nodes, lines, member hinges, members, nodal supports, analysis settings, load cases, load combinations, nodal loads, and member loads into `ObjectList`: 1 Core request.
  - Closed-loop readback verification against approved diff using `_verify_readback` ($10^{-4}$ tolerance).
- Implemented `_mock_create_and_populate_model` for deterministic offline verification.
- Reconfigured worker stdio to enforce UTF-8 (`PYTHONIOENCODING=utf-8`, `PYTHONUTF8=1`, `sys.stdin.reconfigure(encoding="utf-8")`) on Windows.

### 2.4 MCP Tools & Workflows (`apps/cemp-mcp`)
- Implemented `RfemModelApprovalToken`:
  - SHA-256 HMAC-like signature binding plan hash, target model name, project ID, revision, and timestamp.
  - Expiration enforcement (1-hour default TTL).
  - Model tamper detection (rejects apply if plan hash does not match token).
- Implemented workflows:
  - `preview_rfem_model_workflow`: Validates model, generates canonical plan hash, estimates Core requests (7), and issues signed approval token.
  - `apply_rfem_model_workflow`: Enforces `approved: true`, verifies approval token validity and signature, dispatches mutation request to Python worker, and verifies readback status.
- Registered MCP tools:
  - Generic: `cemp_model_preview`, `cemp_model_apply`.
  - Adapter-specific aliases: `cemp_rfem_model_preview`, `cemp_rfem_model_apply`.

---

## 3. Quota & Core Request Budgeting

| Operation Step | API Call | Core Requests Budgeted | Core Requests Consumed |
|---|---|---|---|
| 1. Isolated Model Creation | `Application.create_model(name)` | 1 | 1 |
| 2. Base Data Configuration | `Application.set_base_data(...)` | 1 | 1 |
| 3. Batch Entity & Load Insertion | `Application.create_object_list(...)` | 1 | 1 |
| 4. Readback Verification | `get_object_id_list` + batched `get_object_list` | 3–5 | 4 |
| **Total Complete Workflow** | — | **6–8** | **7** |

---

## 4. Quality Gates & Verification Evidence

All quality gates passed cleanly:

1. **Rust Test Suite:**
   - `crates/cemp-units`: 17 passed (100%).
   - `crates/cemp-structural`: 17 passed (100%).
   - `apps/cemp-mcp/tests/rfem_worker_test.rs`: 16 passed (100%), including:
     - `test_rfem_model_preview_workflow_generates_token`: verified token generation, canonical hash, request estimation.
     - `test_rfem_model_preview_workflow_rejects_empty_target_or_invalid_model`: verified model validation failure gating.
     - `test_rfem_model_apply_enforces_approval_and_token_integrity`: verified rejection of `approved: false`, tampered coordinates, tampered signatures, and expired tokens.
     - `test_rfem_model_apply_mock_workflow_execution`: verified full end-to-end mock execution, created entity counts, 7 Core requests consumed, and `VERIFIED_MATCH`.
   - Full workspace (`cargo test --workspace --all-targets`): 100% passed.
2. **Python Test Suite:**
   - `workers/rfem-python/tests/test_worker.py`: 24 passed (100%), including `rfem.model.mutate` capability validation, mock creation execution, discrepancy detection, and parameter validation.
3. **Rust Code Quality:**
   - `cargo fmt --check`: 0 diffs.
   - `cargo check --workspace --all-targets`: Clean.
   - `cargo clippy --workspace --all-targets -- -D warnings`: Clean (0 warnings).
   - `git diff --check`: Clean (0 whitespace/formatting errors).

---

## 5. Limitations & Future Scope

- **Solves Out of Scope:** Milestone M6.3 creates models, boundary conditions, and loads. It does NOT trigger finite-element solves or result extractions (deferred to M6.4).
- **Isolated Creation Only:** Model mutation creates a clean isolated model; in-place editing of pre-existing models without provenance is intentionally out of scope to prevent accidental overwrites.
- **Dynamic & Moving Loads:** Only static nodal loads and member uniform loads are implemented in M6.3. Dynamic, modal, and moving load generation are deferred to later milestones.
