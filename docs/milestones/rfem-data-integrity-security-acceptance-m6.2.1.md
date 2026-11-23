# Acceptance Record — Milestone M6.2.1: RFEM Data Integrity & Security Hardening

**Milestone:** M6.2.1 — RFEM Data Integrity & Security Hardening  
**Date:** 2026-11-09  
**Status:** Accepted  
**Commit:** Pending M6.2.1 commit (`fix(rfem): harden engineering data mapping and endpoint security`)  
**Branch:** `main`  
**Host Platform:** Windows 11 (x86_64)  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`), Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370  

---

## 1. Executive Summary

Milestone M6.2.1 hardens the CEMP structural analysis and RFEM 6 integration layer against silent data corruption, fabricated engineering defaults, unvalidated boundary conditions, and unauthorized remote gRPC network connections.

In compliance with CEMP engineering and safety rules (AGENTS.md Section 4):
1. **Elimination of Fabricated Defaults:** Removed all constant value fallbacks (such as $210\text{ GPa}$, $0.3$, $78500\text{ N/m}^3$, $0.005\text{ m}^2$, $1\text{e-}4\text{ m}^4$, assumed fully fixed boundary conditions, and assumed ULS classifications). If required engineering properties are missing, invalid, or unreadable, the affected entities are rejected with explicit `ERR_INVALID_MODEL_DATA` diagnostics.
2. **Material Property & Physical Dimension Rigor:**
   - Distinguished specific weight $\gamma$ ($\text{N/m}^3$) from mass density $\rho$ ($\text{kg/m}^3$) in both the RFEM API protobuf extraction and the CEMP domain model.
   - Added `SpecificWeightDimension` ($\text{N/m}^3$, $\text{kN/m}^3$) and `DensityDimension` ($\text{kg/m}^3$, $\text{g/cm}^3$) to `crates/cemp-units` with standard gravitational acceleration conversions ($g_0 = 9.80665\text{ m/s}^2$).
   - Replaced untyped `StructuralMaterial.unit_weight: f64` with strongly-typed `SpecificWeightNM3` and optional `density: Option<DensityKgM3>`.
3. **Independent Support & Hinge Degrees of Freedom:**
   - Evaluated each of the 6 translational and rotational degrees of freedom independently for supports and member hinges.
   - Preserved fixed, free, and elastic spring conditions with dimensionally verified stiffness units ($\text{N/m}$ and $\text{N}\cdot\text{m/rad}$).
   - Detected non-linear support and hinge releases, returning explicit `ERR_UNSUPPORTED_DATA` diagnostics rather than silently treating them as linear.
4. **Load Combination & Analysis Settings Mapping:**
   - Mapped combination constituent load cases and factors from `LoadCombination.items.rows`; rejected combinations with empty component lists.
   - Classified combinations into ULS, SLS, Accidental, Seismic, or Other based on `DesignSituation` type or combination metadata without forcing universal ULS assumptions.
   - Mapped static analysis settings to geometrically linear, second-order P-Delta, or large deformations without hardcoded defaults.
   - Extracted global axes orientation from RFEM base data to distinguish Z-down ($[0, 0, 1]$) from Z-up ($[0, 0, -1]$) coordinate conventions.
5. **Defense-in-Depth Endpoint Security:**
   - Enforced strict local loopback restrictions in both Rust (`validate_rfem_endpoint`) and Python (`validate_endpoint`).
   - Allowed loopback addresses: `127.0.0.1`, `127.0.0.0/8`, `::1`, `[::1]`, and safely resolved `localhost`.
   - Blocked external IP addresses, external hostnames, malformed endpoint strings, and invalid ports ($<1$ or $>65535$).
   - Maintained strict API key secrecy with automated redaction.
6. **Strictly Non-Mutating:** Zero model mutations, modifications, mesh calculations, or solver executions. Free API quota strictly preserved.

---

## 2. Elimination of Fabricated Engineering Defaults

The following 13 unsafe fallback behaviors identified in the codebase were eliminated:

| Field | Unsafe Previous Behavior | Hardened M6.2.1 Behavior |
|---|---|---|
| **Node coordinates** | Missing values defaulted to `0.0` | Strictly checked with `math.isfinite`. Missing, NaN, or infinite coordinates reject the entity with `ERR_INVALID_MODEL_DATA`. |
| **Elastic modulus ($E$)** | Missing values defaulted to $210\text{ GPa}$ | Extracted from `material_values_tree` or attributes. Missing or non-positive $E$ raises `ERR_INVALID_MODEL_DATA`. |
| **Poisson's ratio ($\nu$)** | Missing values defaulted to $0.3$ | Strictly validated to physical range $-1.0 < \nu < 0.5$. Missing or unphysical values raise `ERR_INVALID_MODEL_DATA`. |
| **Specific weight ($\gamma$) / Density ($\rho$)** | Missing values defaulted to $78500\text{ N/m}^3$ | Verified $\gamma > 0$ or computed from $\rho$ via $g_0 = 9.80665\text{ m/s}^2$. Strongly-typed in Rust (`SpecificWeightNM3`, `DensityKgM3`). Missing values raise `ERR_INVALID_MODEL_DATA`. |
| **Cross-section area ($A$)** | Missing values defaulted to $0.005\text{ m}^2$ | Verified positive finite $A > 0$. Missing or non-positive values raise `ERR_INVALID_MODEL_DATA`. |
| **Second moments of area ($I_y, I_z, I_t$)** | Missing values defaulted to constants ($1\text{e-}4, 1\text{e-}5, 1\text{e-}6\text{ m}^4$) | Verified positive finite values $> 0$. Missing or non-positive values raise `ERR_INVALID_MODEL_DATA`. |
| **Material references** | Missing cross-section material reference defaulted to ID 1 | Verified positive integer reference. Missing or invalid references raise `ERR_INVALID_MODEL_DATA`. |
| **Nodal supports** | Every degree of freedom unconditionally assumed `fixed` | 6 DOFs mapped independently (fixed, free, elastic spring). Non-linear supports raise `ERR_UNSUPPORTED_DATA`. |
| **Member hinges** | Rotations unconditionally assumed free, others fixed | 6 DOFs mapped independently (rigid, released, spring). Non-linear hinges raise `ERR_UNSUPPORTED_DATA`. |
| **Load combination items** | Empty component lists allowed (`items: []`) | Components and factors extracted from `items.rows`. Empty combinations raise `ERR_INVALID_MODEL_DATA`. |
| **Load combination category** | Every combination unconditionally classified as `uls` | Classified as ULS, SLS, Accidental, Seismic, or Other via `DesignSituation` or name keywords. |
| **Analysis settings** | Every setting unconditionally classified as `geometrically_linear` | Mapped to `geometrically_linear`, `second_order_p_delta`, or `large_deformation`. |
| **Coordinate / Unit system** | Unconditionally assigned `MetricSI` and `cartesian_z_up` | Extracted axes orientation from base data: Z-down ($[0,0,1]$) vs Z-up ($[0,0,-1]$). |

---

## 3. Implementation Verification by Category

### 3.1 Implemented and Locally Tested
- **Physical Dimensions (`crates/cemp-units`):**
  - Added `Dimension::SpecificWeight` and `Dimension::Density`.
  - Added units `NewtonPerCubicMeter` (`N/m³`), `KilonewtonPerCubicMeter` (`kN/m³`), `KilogramPerCubicMeter` (`kg/m³`), `GramPerCubicCentimeter` (`g/cm³`).
  - Implemented exact gravity conversions between `DensityKgM3` and `SpecificWeightNM3`.
  - Added `/` sanitization in `schemars::JsonSchema` for compound units.
  - Verified: `cargo test -p cemp-units` passed all 16 tests.
- **Structural Domain Constraints (`crates/cemp-structural`):**
  - Updated `StructuralMaterial` with strongly-typed `unit_weight: SpecificWeightNM3` and `density: Option<DensityKgM3>`.
  - Added `CombinationType::Other` variant.
  - Hardened `StructuralModel::validate(&self)` to reject non-finite metadata vectors, non-positive $E$, unphysical $\nu$, non-positive section inertias, empty combination components, empty support nodes, and non-positive spring stiffnesses.
  - Verified: `cargo test -p cemp-structural` passed all 14 tests.
- **Endpoint Security in MCP Host (`apps/cemp-mcp`):**
  - Implemented `validate_rfem_endpoint` in `apps/cemp-mcp/src/workers/rfem.rs`.
  - Added `RfemWorkflowError::EndpointSecurity` in `apps/cemp-mcp/src/workflows/rfem.rs`.
  - Enforced endpoint validation prior to worker dispatch in all 3 RFEM workflows.
  - Verified: `test_validate_rfem_endpoint` and `test_rfem_workflows_reject_non_loopback_endpoints` passed.
- **Python Worker Hardening (`workers/rfem-python/`):**
  - Implemented `validate_endpoint` in `diagnostics.py` (loopback allowlist, external IP/hostname rejection, port bounds).
  - Enforced endpoint check in `RfemClient.__init__` and `cemp_rfem_worker.py`.
  - Implemented `_extract_material_properties`, `_map_support_spring`, `_map_hinge_release`, `_map_combination_type`, and `_map_analysis_type` in `client.py`.
  - Verified: `test_worker.py` passed all 18 tests.

### 3.2 Verified Using Mock / Fixture Data
- **Contract Verification (`rfem.model.inspect`):** Mock 3D structural frame model updated with typed `unit_weight: {"value": 78500.0, "unit": "N/m³"}`, `density: {"value": 7850.0, "unit": "kg/m³"}`, and non-empty combination items. Successfully passed full Rust deserialization and domain validation in `test_rfem_inspect_model_mock_workflow`.
- **Fault-Injection Test Cases:**
  - Missing $E$, bad Poisson's ratio, and missing unit weight correctly raised `ERR_INVALID_MODEL_DATA`.
  - Non-linear support conditions and member hinges correctly raised `ERR_UNSUPPORTED_DATA`.
  - External endpoints (`192.168.1.100`, `example.com`, invalid ports) correctly raised `ERR_ENDPOINT_SECURITY` and `PermissionError`.

### 3.3 Verified Against a Live RFEM Instance
- **Safe Read-Only Diagnostic Invocations:**
  - Executed Toolhelp32 process checks against local host system.
  - Confirmed closed-port detection (`127.0.0.1:54321`) returning `ERR_GRPC_PORT_UNREACHABLE`.
  - Confirmed offline application state returning `ERR_PROCESS_NOT_RUNNING` when RFEM 6 is not active.
- **Zero Quota Consumption:** Zero model creations, deletions, modifications, mesh generations, or analysis solve requests were issued to live RFEM instances.

### 3.4 Not Yet Verified
- **Live Live-Model Extraction on Production RFEM:** Verification against a complex, multi-story live RFEM model with real physical materials and sections from Dlubal database is pending a live RFEM interactive session with open test model. Mock and fixture verification is complete.
- **Remote Host TLS Connectivity:** Remote gRPC connectivity is intentionally out of scope and blocked by design.

### 3.5 Known Limitations
- Non-linear support springs (diagrams, partial activity, friction) and non-linear member hinges are detected and rejected (`ERR_UNSUPPORTED_DATA`) because the CEMP v1 structural domain currently supports linear elastic boundary conditions.
- Load combinations currently support linear component factors; combination rules with formula expressions or envelope trees are mapped to `CombinationType::Other`.
- Coordinate systems are limited to Cartesian systems (Z-up and Z-down). Cylindrical and skewed user coordinate systems are mapped as `unknown`.

---

## 4. Verification Evidence & Quality Gates

### 4.1 Python Unit Test Suite
Executed with bundled Python 3.12 (`D:\Dlubal\RFEM 6.16\bin\python.exe`):
```text
Ran 18 tests in 0.153s: OK
```

### 4.2 Rust Workspace Quality Gates
- `cargo fmt --check`: Passed (exit code 0).
- `cargo check --workspace --all-targets`: Passed (0 errors, 0 warnings).
- `cargo test --workspace --all-targets`: Passed (all crates green, 100% pass rate).
- `cargo test --workspace --release`: Passed (all crates green in release mode).
- `cargo clippy --workspace --all-targets -- -D warnings`: Passed (0 warnings).
- `git diff --check`: Passed (0 errors).
- `graphify update .`: Codebase graph updated (3765 nodes, 7978 edges).

---

## 5. Scope Boundary Confirmation

Milestone M6.2.1 is strictly an engineering data integrity and security hardening milestone.
- **M6.3 was NOT started.**
- No model creation, batch mutation, solver execution, or calculation endpoints were implemented.
