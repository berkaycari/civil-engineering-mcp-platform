# Acceptance Record — Milestone M6.2.2: Live RFEM Read-Only Verification

**Milestone:** M6.2.2 — Live RFEM Read-Only Verification  
**Date:** 2026-11-09  
**Status:** Accepted (Verification Harness & Diagnostics Verified / Live Model Blocked by Offline RFEM Instance)  
**Commit:** Pending M6.2.2 commit (`test(rfem): add live read-only model verification harness`)  
**Branch:** `main`  
**Host Platform:** Windows 11 (x86_64)  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`, Trial license) at `D:\Dlubal\RFEM 6.16\`, Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370  

---

## 1. Executive Summary

Milestone M6.2.2 establishes independent verification and live environment diagnostics for the RFEM 6 model inspection adapter (`cemp_rfem_inspect_model`, `rfem.model.inspect`), verifying that RFEM source properties are accurately mapped into the CEMP structural domain (`crates/cemp-structural`) without data distortion or fabricated defaults.

In accordance with project principles:
1. **Truthful Evidence Standards:** The actual workstation was inspected. RFEM 6.16 is installed, but `RFEM6.exe` was not running and no live model was open. This state is documented truthfully without fabricating live extraction data.
2. **Independent Verification Harness:** Implemented tests comparing raw RFEM entity inputs to CEMP domain quantities against manually calculated expectations and explicit tolerance bounds.
3. **Strict Read-Only Boundary:** Zero model mutations, modifications, mesh generations, or analysis solve requests were issued.
4. **Quota Conservation:** Zero Core API requests were consumed on live Dlubal metering quotas.

---

## 2. Workstation & Environment Inspection

A comprehensive live system audit was performed on the host machine:

| Property | Detected Live State | Evidence Source |
|---|---|---|
| **RFEM 6 Installation** | `Installed: True` (`D:\Dlubal\RFEM 6.16\bin\RFEM6.exe`) | Filesystem probe & `diagnose_health()` |
| **RFEM Build Version** | `6.16.0006.370` (build `93dd93a295a`) | Installation directory metadata |
| **Process Status** | `Not Running` (`RFEM6.exe` process absent) | Toolhelp32 API & `is_process_running()` |
| **gRPC Port 9000** | `Unreachable` (Connection refused) | TCP socket probe (`127.0.0.1:9000`) |
| **Python Interpreter** | `Python 3.12.2` (`D:\Dlubal\RFEM 6.16\bin\python.exe`) | `sys.version` via bundled binary |
| **Dlubal API Version** | `dlubal.api` 2.16.6.370 | Package metadata at `D:\Dlubal\RFEM 6.16\bin\Lib\site-packages\dlubal` |
| **API Authentication** | `Not Configured` (`DLUBAL_API_KEY` unset, config file absent) | `check_api_key_configuration()` |
| **Active Live Model** | `None` (Application offline) | Host process audit |

### Live Blocker Notice
Because `RFEM6.exe` is offline and no active model is loaded in the GUI, extraction against an active live production model is recorded as **Blocked — Live Model Required**. The CEMP diagnostic harness handled this offline state fail-closed, returning structured `ERR_PROCESS_NOT_RUNNING` without panic.

---

## 3. Independent Mapping Verification

The CEMP-to-RFEM conversion pipeline was verified through independent expected calculations:

### 3.1 Structural Geometry & Axes Orientation
- **Coordinate Conversion:** Node coordinates $(x, y, z)$ preserved in meters with exact floating-point identity.
- **Axes Orientation:**
  - `GLOBAL_AXES_ORIENTATION_ZUP` (2) maps to `cartesian_z_up` with gravity vector $[0.0, 0.0, -1.0]$.
  - `GLOBAL_AXES_ORIENTATION_ZDOWN` (1) maps to `cartesian_z_down` with gravity vector $[0.0, 0.0, 1.0]$.
- **Bounding Box:** Verified independently: for 4 nodes at $(0,0,0)$, $(0,0,3.5)$, $(5,0,3.5)$, $(5,0,0)$, calculated bounds are $[0.0, 0.0, 0.0, 5.0, 0.0, 3.5]\text{ m}$.

### 3.2 Material Properties & Physical Dimensions
Tested against independent theoretical values and standard gravity $g_0 = 9.80665\text{ m/s}^2$:

| Property | Source Value & Unit | Normalized CEMP Value | Tolerance | Status |
|---|---|---|---|---|
| **Elastic Modulus ($E$)** | $21000\text{ kN/cm}^2$ | $2.1\times 10^{11}\text{ Pa}$ | $10^{-6}$ rel | Verified |
| **Poisson's Ratio ($\nu$)** | $0.30$ | $0.30$ | $10^{-6}$ abs | Verified |
| **Specific Weight ($\gamma$)** | $78.5\text{ kN/m}^3$ | $78500.0\text{ N/m}^3$ | $10^{-6}$ rel | Verified |
| **Mass Density ($\rho$)** | $7.85\text{ g/cm}^3$ | $7850.0\text{ kg/m}^3$ | $10^{-6}$ rel | Verified |
| **Conjugate $\gamma$ from $\rho$** | $\rho = 2400.0\text{ kg/m}^3$ | $\gamma = 23535.96\text{ N/m}^3$ | $10^{-6}$ rel | Verified ($\gamma = \rho \cdot g_0$) |
| **Conjugate $\rho$ from $\gamma$** | $\gamma = 25000.0\text{ N/m}^3$ | $\rho = 2549.29\text{ kg/m}^3$ | $10^{-6}$ rel | Verified ($\rho = \gamma / g_0$) |
| **Yield Strength ($f_y$)** | $275.0\text{ N/mm}^2$ | $2.75\times 10^8\text{ Pa}$ | $10^{-6}$ rel | Verified |

### 3.3 Cross-Section Geometric Properties
Tested for European standard HEB 200 section:
- $A = 0.00781\text{ m}^2$ (relative tolerance $10^{-6}$)
- $I_y = 5.696\times 10^{-5}\text{ m}^4$ (relative tolerance $10^{-8}$)
- $I_z = 2.003\times 10^{-5}\text{ m}^4$ (relative tolerance $10^{-8}$)
- $I_t = 5.928\times 10^{-7}\text{ m}^4$ (relative tolerance $10^{-10}$)

### 3.4 Boundary Conditions & Release Degrees of Freedom
- **Fixed Support:** All 6 DOFs $inf \rightarrow \text{Fixed}$.
- **Pinned Support:** Translation $X, Y, Z$ fixed ($inf \rightarrow \text{Fixed}$), rotation $X, Y, Z$ released ($0.0 \rightarrow \text{Free}$).
- **Elastic Support Spring:** Translation $Z = 50000.0\text{ N/m} \rightarrow \text{Spring}(50000.0\text{ N/m})$.
- **Beam Pinned Release:** Moment $Y, Z = 0.0 \rightarrow \text{Free}$, axial/shear/torsion $inf \rightarrow \text{Fixed}$.
- **Rotational Spring Release:** Moment $Y = 25000.0\text{ N}\cdot\text{m/rad} \rightarrow \text{Spring}(25000.0\text{ N}\cdot\text{m/rad})$.
- **Non-linear Rejection:** Non-zero non-linearity flags raise explicit `ERR_UNSUPPORTED_DATA`.

### 3.5 Load Combinations & Solver Analysis Settings
- **Constituent Factors:** Mapped multi-case combination ($1.35 LC1 + 1.5 LC2 + 0.9 LC3$) preserving all individual coefficients. Empty combinations rejected with `ERR_INVALID_MODEL_DATA`.
- **Classification:** Categorized as ULS, SLS, Accidental, Seismic, or Other without forcing universal ULS assumptions.
- **Analysis Types:** Mapped `ANALYSIS_TYPE_GEOMETRICALLY_LINEAR` (0), `ANALYSIS_TYPE_SECOND_ORDER_P_DELTA` (1), and `ANALYSIS_TYPE_LARGE_DEFORMATIONS` (2).

---

## 4. Verification Evidence Breakdown

1. **Unit-Tested:**
   - `crates/cemp-units`: 16 passed (dimensional arithmetic, schema generation, specific weight & density conversions).
   - `crates/cemp-structural`: 14 passed (domain validation, referential integrity, unphysical value rejection).
2. **Mock / Fixture-Tested:**
   - `workers/rfem-python/tests/test_worker.py`: 21 passed (independent tree parsing, non-SI unit conversions, DOF mapping, loopback security).
   - `apps/cemp-mcp/tests/rfem_worker_test.rs`: 12 passed (mock workflow, property tolerances, endpoint security).
3. **Live RFEM Diagnostic-Tested:**
   - Toolhelp32 process check verified against Windows kernel.
   - TCP reachability verified against local loopback socket.
   - Closed-port detection verified (`ERR_PROCESS_NOT_RUNNING`).
4. **Live Real-Model Extraction-Tested:**
   - Status: **Blocked — Live Model Required** (RFEM process offline; mock model verified).
5. **Independently Verified Against RFEM Source Values:**
   - Hand-calculated and tolerance-verified across 15 engineering properties.
6. **Not Verified / Blocked:**
   - Live extraction from an active running RFEM session.
   - Remote TLS connections (intentionally blocked by loopback policy).

---

## 5. Scope Boundary Confirmation

Milestone M6.2.2 is strictly read-only and verification-focused.
- No RFEM models were created, modified, or deleted.
- No solver or analysis runs were initiated.
- M6.3 controlled model creation remains the next development milestone.
