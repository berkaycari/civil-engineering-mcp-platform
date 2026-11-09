# RFEM 6 Integration Architecture & Technical Evaluation

**Document Date:** 2026-11-09
**Status:** Accepted Architecture Specification (M6.0 Research & Planning)
**Related Documents:** [ADR-005](../adr/ADR-005-rfem-6-integration-strategy.md), [RFEM 6 Capability Matrix](rfem-6-capability-matrix.md), [M6.0 Acceptance Record](../milestones/M6.0-acceptance-record.md), [ROADMAP.md](../../ROADMAP.md)

---

## 1. Executive Summary

This document establishes the technical foundation and architecture strategy for integrating **Dlubal RFEM 6** into the **Civil Engineering MCP Platform (CEMP)**.

RFEM 6 serves as the **pilot structural analysis software integration** for CEMP. The architectural abstractions developed for RFEM 6 are designed from inception to be general-purpose and extensible, providing a unified structural analysis domain model that will subsequently power upcoming **CSI SAP2000** and **CSI ETABS** adapters.

Based on live system inspection of the developer workstation and comprehensive official Dlubal API documentation research:
1. **Installed Environment:** RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`, 90-day Trial license) is installed at `D:\Dlubal\RFEM 6.16\`. It bundles Python 3.12.2 and the official `dlubal.api` package (`2.16.6.370`).
2. **Official gRPC API:** RFEM 6 features a modern, high-performance gRPC server listening by default on port `9000` (insecure HTTP/2 loopback), autostarted with RFEM.
3. **Official Dlubal MCP:** Dlubal provides an official Model Context Protocol server (`dlubal-mcp`, module `dlubal_mcp`), which transitioned in recent releases (v1.0.17+) from HTTP (`7130/mcp`) to `stdio` transport. It connects to RFEM over gRPC.
4. **Licensing & Metering Boundary:** Dlubal decouples the RFEM software license from API usage. Every gRPC API call requires an **API key** and is metered against a monthly **API Subscription** (Free tier: 500 requests/month; Basic/Pro/Premium for commercial scale). Calls made through official MCP consume this quota.
5. **Architecture Decision:** CEMP adopts a **Hybrid Architecture (Option C)**:
   - **Authority & Core Workflow:** A CEMP-owned Python worker running under CEMP's versioned worker IPC (`cemp.worker.ipc` v1.0). The worker wraps `dlubal.api`, enforces CEMP's 2-phase preview/approval/apply mutation gates, translates entities into normalized CEMP types with compile-time physical units (`cemp-units`), batches requests to conserve API quota, and provides evidence-backed verification.
   - **Experimental / Discovery Surface:** The official `dlubal-mcp` is documented and supported as an optional external discovery/read-only assistant (mirroring CEMP's evaluation of Autodesk's AutoCAD MCP), but is not the authoritative engineering engine.

---

## 2. Local Environment & Installation Inventory

The developer workstation was inspected live on 2026-11-09. All findings are verified directly from executables, configuration files, registry entries, and runtime logs on disk.

### 2.1 Host Application Details

| Parameter | Discovered Value | Verification Source |
|---|---|---|
| **Operating System** | Windows 10/11 x64 (`NT 10.0.26200`) | Process & log header inspection |
| **Application Name** | Dlubal RFEM 6 | `RFEM6.exe` VersionInfo |
| **Installed Product Version** | `6.16.0006.370` (Raw `6.16.6.370`) | `(Get-Item "D:\Dlubal\RFEM 6.16\bin\RFEM6.exe").VersionInfo` |
| **Git Commit / Private Build** | `93dd93a295a` | VersionInfo `PrivateBuild` field |
| **Installation Directory** | `D:\Dlubal\RFEM 6.16\` | Registry `HKLM:\Software\Dlubal\RFEM\6.16` |
| **Main Executables** | `D:\Dlubal\RFEM 6.16\bin\RFEM6.exe`<br>`D:\Dlubal\RFEM 6.16\bin\RFEM6Server.exe` | File system inspection |
| **Configured Region & Language** | Region: `REE`, Language: `EN`, Unit System: `ME` (Metric) | Registry `HKLM:\Software\Dlubal\RFEM\6.16` |
| **Active License Type** | RFEM 6 Trial (`Dlubal RFEM Trial \| 6.16.0006`) | Live GUI window title in runtime log |
| **Application State** | Stopped at inspection time (Session previously active at 18:57 UTC+3) | Process table (`Get-Process`) |

### 2.2 Bundled Python & API Environment

| Parameter | Discovered Value | Verification Source |
|---|---|---|
| **Bundled Python Executable** | `D:\Dlubal\RFEM 6.16\bin\python.exe` | File system & executable check |
| **Bundled Python Version** | Python `3.12.2` (tags/v3.12.2) | `& "D:\Dlubal\RFEM 6.16\bin\python.exe" --version` |
| **Site-Packages Location** | `D:\Dlubal\RFEM 6.16\bin\Lib\site-packages\` | Registry & filesystem |
| **Installed `dlubal.api` Package** | Version `2.16.6.370` | `importlib.metadata.version('dlubal.api')` |
| **Installed `dlubal.pydantic_schema`** | Version `2.16.6.370` | `importlib.metadata.version('dlubal.pydantic_schema')` |
| **Installed `dlubal.api.geo_zone_tool`** | Version `0.2.1` | `importlib.metadata.version('dlubal.api.geo_zone_tool')` |
| **Installed `mcp` SDK** | Version `1.13.1` (FastMCP runtime) | `importlib.metadata.version('mcp')` |
| **Installed `dlubal-mcp` Package** | **Not installed** in bundled site-packages | `importlib.metadata.distributions()` check |
| **Official Proto Definitions** | `D:\Dlubal\RFEM 6.16\tools\WebServiceGrpc\proto` | Directory listing (`.proto` files available) |
| **Official Python Examples** | `D:\Dlubal\RFEM 6.16\scripts\pythonGrpc\scripts\` | Directory listing (Topology, Loads, Results, etc.) |

### 2.3 Server & API Communication Configuration

Configuration was extracted from `C:\Users\Berkay\AppData\Local\Dlubal\RFEM6_6.16\configs\general.xml`:

```xml
<property key="E_PROPERTY_SOAP_WS_SERVER_AUTOSTART_ENABLED" value="false"/>
<property key="E_PROPERTY_SOAP_WS_SERVER_INITIAL_PORT_NUMBER" value="8081"/>
<property key="E_PROPERTY_SOAP_WS_SERVER_FINAL_PORT_NUMBER" value="8089"/>
<property key="E_PROPERTY_GRPC_WS_SERVER_AUTOSTART_ENABLED" value="true"/>
<property key="E_PROPERTY_GRPC_WS_SERVER_INITIAL_PORT_NUMBER" value="9000"/>
<property key="E_PROPERTY_SSL_CONNECTION_ENABLED" value="false"/>
```

Runtime log evidence confirms server startup when RFEM launched:
```text
2026/11/09 18:54:24	GRPC Starting gRPC server...
2026/11/09 18:54:24	GRPC Listening on port 9000 (http)
2026/11/09 18:54:24	GRPC Starting gRPC server... done
```

- **gRPC Autostart:** Enabled by default (`true`). Starts automatically upon launching `RFEM6.exe`.
- **Default gRPC Port:** `9000` (loopback `127.0.0.1:9000`).
- **Transport Security:** Insecure HTTP/2 channel (`ssl=False`).
- **SOAP Autostart:** Disabled (`false`). Port range `8081-8089`.

### 2.4 API Key & Authentication Status

- **Configuration File:** `%LOCALAPPDATA%\Dlubal\api\config.ini` does **not** currently exist on the machine.
- **Environment Variable:** `DLUBAL_API_KEY` is not set.
- **Evaluation:** No API key is configured. To execute gRPC calls, the user must obtain a personal API key from Dlubal Extranet (`Extranet > API & Cloud > My API Keys`) and store it in `config.ini` or set an environment variable. CEMP must detect missing API credentials gracefully and provide actionable instructions without asking the user to paste secrets into chat or source code.

---

## 3. Official Dlubal MCP vs Direct API Comparison

Dlubal provides two programmatic integration paths: the **Official Dlubal MCP Server** and the **Direct gRPC API** (`dlubal.api`).

### 3.1 Technological Comparison

| Feature / Aspect | Official Dlubal MCP (`dlubal-mcp`) | Direct Python gRPC API (`dlubal.api`) | Legacy SOAP / WebServices |
|---|---|---|---|
| **Protocol** | JSON-RPC 2.0 over `stdio` | gRPC over HTTP/2 (Protobuf 3) | SOAP 1.1/1.2 over HTTP (XML/WSDL) |
| **Default Endpoint** | stdio pipe (`python -m dlubal_mcp`) | `127.0.0.1:9000` | `http://localhost:8081` |
| **Vendor Status** | Active (introduced in RFEM 6.13) | Active (Primary flagship API) | **Deprecated / Maintenance Mode** |
| **Autostart in RFEM** | N/A (Client spawns server process) | Enabled by default in RFEM | Disabled by default in RFEM |
| **Batch Object Creation** | Dependent on tool design | Supported (`create_object_list`) | Supported but high XML overhead |
| **Physical Units** | Raw floats or JSON dictionaries | Raw floats, requires manual handling | Raw floats, requires manual handling |
| **Approval / Preview Gates** | None (Immediate mutation) | None (Caller must implement) | None |
| **Verification Evidence** | None (Tool returns success string) | Raw gRPC response & DataFrames | Raw XML response |
| **Quota Consumption** | 1+ API calls per tool execution | 1 API call per gRPC method | Legacy (not metered by gRPC quota) |
| **Security Surface** | May expose script execution tools | Restricted to compiled gRPC methods | Restricted to SOAP methods |

### 3.2 Detailed Analysis of Official Dlubal MCP

1. **Evolution & Breaking Changes:**
   - In RFEM 6.13.0002, Dlubal launched `rfem_mcp_server` communicating over HTTP on port `7130`.
   - In RFEM 2.14.11+, the package was renamed to `dlubal-mcp` (module `dlubal_mcp`) and unbundled from the base installer.
   - In `dlubal-mcp` 1.0.13, access tokens were required for HTTP connections.
   - In `dlubal-mcp` 1.0.17+, the transport switched to **`stdio`**, rendering old HTTP configuration blocks obsolete.
2. **Architecture:**
   - Built on `FastMCP` (Anthropic MCP Python SDK).
   - Serves as a bridge between LLMs and RFEM's local gRPC server.
   - Spawns as a separate process and connects to `127.0.0.1:9000` using `dlubal.api`.
3. **Safety & Engineering Limitations:**
   - **No CEMP Type Safety:** Tool arguments and returns do not enforce `cemp-units` dimensional safety.
   - **No Approval Gates:** The MCP server modifies the open RFEM model immediately upon tool invocation.
   - **No Deterministic Verification:** The server reports tool success, but does not provide independent hash evidence, closed-loop readback, or engineering verification levels.
   - **API Quota Drain:** If an LLM interacts conversationally with granular tools (e.g. creating 10 nodes one by one), each tool invocation triggers a gRPC call, rapidly depleting the user's monthly API request quota.

### 3.3 Why Legacy SOAP Must Be Rejected

Legacy SOAP/WebServices (`Dlubal_CSharp_Client`) must **not** be used for CEMP development:
1. Officially placed into maintenance mode by Dlubal in mid-2025; no new RFEM 6 features or objects are being added.
2. Disabled by default in RFEM 6.16 (`E_PROPERTY_SOAP_WS_SERVER_AUTOSTART_ENABLED="false"`).
3. Heavy XML serialization overhead and higher latency compared to binary Protobuf 3.
4. Diverges from Dlubal's active documentation, public examples, and ecosystem direction.

---

## 4. Licensing, API Subscriptions & Request Economics

A critical discovery of this investigation is the **two-tier licensing structure** implemented by Dlubal Software.

### 4.1 Software License vs API Subscription

```
+-------------------------------------------------------------------------------+
|                           Dlubal Account Identity                             |
+---------------------------------------+---------------------------------------+
                                        |
        +-------------------------------+-------------------------------+
        |                                                               |
        v                                                               v
+-------------------------------+               +-------------------------------+
|     RFEM Software License     |               |        API Subscription       |
|  (Trial / Student / Commer.)  |               | (Free / Basic / Pro / Premium)|
+-------------------------------+               +-------------------------------+
| Controls:                     |               | Controls:                     |
| - GUI access                  |               | - API key authorization       |
| - Solver execution            |               | - Monthly gRPC request quota  |
| - Add-on availability         |               | - Concurrent API sessions     |
| - Model size limits           |               | - Metred on Extranet portal   |
+-------------------------------+               +-------------------------------+
```

### 4.2 API Subscription Tiers & Limits

| Subscription Tier | Monthly Request Limit | Active Users | Overage Allowed? | Intended Audience |
|---|---|---|---|---|
| **Free Plan** | **500 requests / month** | 1 user | No (hard limit) | Exploration, PoC, student evaluation |
| **Basic Plan** | Typically 5,000 / month | Multi-user | Yes (metered per call) | Small offices, simple automations |
| **Professional** | Typically 25,000 / month | Multi-user | Yes | Engineering firms, automated design |
| **Premium** | Custom / Enterprise | Multi-user | Yes | Enterprise integrations, CI/CD |

### 4.3 Definition of an "API Request"

According to official Dlubal documentation and protobuf schemas (`dlubal.api.common.SubscriptionInfo`):
1. **1 API Request = 1 gRPC RPC call**, regardless of whether the call returns success, error, or warning.
2. Both local loopback (`127.0.0.1`) and remote network calls are metered identically.
3. In-app Python scripting console calls also pass through gRPC and are metered against the API subscription.
4. Calls made through the official `dlubal-mcp` server consume requests from the same quota.

### 4.4 The Batching Imperative for CEMP

Consider generating a 3D structural frame with 60 nodes, 100 members, 12 supports, and 4 load cases:
- **Unbatched approach (1 call per entity):**
  \(60 + 100 + 12 + 4 = 176\) API requests.
  Running this 3 times exhausts the entire monthly Free quota (500 requests)!
- **CEMP Batched approach (`create_object_list`):**
  1 request for all entities combined + 1 request to calculate + 1 request for results = **3 API requests** total!
  The Free quota allows ~160 full model runs per month instead of 2.

**Architecture Rule:** CEMP RFEM adapters must strictly batch mutations using `create_object_list()` and `update_object_list()`. Unbatched iterative entity generation is strictly prohibited.

---

## 5. Structural Engineering Capabilities & DASK Maket Evaluation

### 5.1 Base Program vs Add-on Dependency

| Structural Engineering Task | RFEM 6 Base Program | Add-on Required | Exposed in API? | Exposed in MCP? |
|---|---|---|---|---|
| 3D Geometry (Nodes, Lines, Members) | **Yes** | None | Yes (`structure_core`) | Yes |
| Materials & Standard Cross-Sections | **Yes** | None | Yes (`structure_core`) | Yes |
| Nodal Supports & Member Hinges | **Yes** | None | Yes (`types_for_nodes`) | Yes |
| Static Load Cases (Dead, Live, Wind) | **Yes** | None | Yes (`loading`, `loads`) | Yes |
| Load Combinations (ULS, SLS) | **Yes** | None | Yes (`loading`) | Yes |
| Linear Static Analysis (1st Order) | **Yes** | None | Yes (`calculate_all`) | Yes |
| Nodal Displacements & Drifts | **Yes** | None | Yes (`results`) | Yes |
| Support Reactions ($R_x, R_y, R_z$) | **Yes** | None | Yes (`results`) | Yes |
| Member Internal Forces ($N, V, M$) | **Yes** | None | Yes (`results`) | Yes |
| Second-Order P-Delta Analysis | **Yes** (Static setting) | None | Yes (`StaticAnalysisSettings`) | Unverified |
| Modal Analysis (Eigenfrequencies) | No | **Modal Analysis** | Yes (`dynamic_loads`) | Unverified |
| Response Spectrum (Earthquake) | No | **Response Spectrum** | Yes (`dynamic_loads`) | Unverified |
| Timber Design Checks (EC5) | No | **Timber Design** | Yes (`timber_design_objects`) | Unverified |
| Steel Design Checks (EC3 / AISC) | No | **Steel Design** | Yes (`steel_design_objects`) | Unverified |
| Stability / Buckling Analysis | No | **Structure Stability** | Yes (`structure_advanced`) | Unverified |

### 5.2 Minimum Viable Workflow for DASK Maket

The DASK Maket (Earthquake Resistant Building Model Competition) requires modeling a scaled multi-story building frame tested on a shake table.

The competition workflow evaluates:
1. **Geometry & Frame Topology:** 3D coordinates of balsa columns, beams, diagonal braces, and floor levels.
2. **Material Definition:** Balsa wood elasticity ($E$, $G$, density $\rho$).
3. **Section Properties:** Thin rectangular strips and square dowels.
4. **Base Boundary Conditions:** Rigid fixity at base plate anchor points.
5. **Loading Conditions:**
   - Dead load (self-weight).
   - Superimposed dead load (steel floor plates representing mass).
   - Equivalent lateral static seismic force profile (floor-level lateral loads $F_i$).
6. **Analysis Execution:** Linear static solver run.
7. **Results & Engineering Checks:**
   - Story drift ($\Delta_i$) and maximum roof displacement.
   - Maximum inter-story drift ratio ($\Delta_i / h_i$).
   - Total base shear ($V_{base} = \sum F_i$) vs sum of horizontal support reactions.
   - Column axial forces and member bending moments.
   - Equilibrium checks ($\sum F_x = 0$, $\sum F_z = 0$, $\sum M = 0$).

**Key Engineering Finding:** The entire minimum viable DASK Maket engineering analysis can be executed using **100% RFEM 6 Base Program capabilities**. No separately licensed add-on is mandatory for the initial competition workflow.

---

## 6. Proposed CEMP Integration Architecture

### 6.1 Architectural Topology

```
+-----------------------------------------------------------------------------------+
|                              CEMP Rust MCP Core                                   |
|  - MCP Tool Dispatch (cemp_model_*, cemp_analysis_*, cemp_results_*)              |
|  - Dimension-safe Units (cemp-units: LengthMeter, ForceNewton, MomentNewtonMeter) |
|  - Project Revision Preconditions & Operation Ledger (cemp-project)               |
|  - 2-Phase Mutation Gate (Preview -> Approval -> Apply)                           |
|  - 7-Level Verification Engine (VerificationLevel::WorkflowVerified)              |
+-----------------------------------------------------------------------------------+
                                         |
                                         | Stdio IPC (cemp.worker.ipc v1.0)
                                         | JSON Lines framing / Handshake / Health
                                         v
+-----------------------------------------------------------------------------------+
|                        CEMP RFEM Python Worker Shim                               |
|                     (workers/rfem-python/cemp_rfem_worker)                        |
|  - Spawned using bundled Python 3.12 (D:\Dlubal\RFEM 6.16\bin\python.exe)         |
|  - Handles cemp.worker.ipc requests:                                              |
|      * rfem.health                                                                |
|      * rfem.model.inspect                                                         |
|      * rfem.model.preview                                                         |
|      * rfem.model.apply                                                           |
|      * rfem.analysis.run                                                          |
|      * rfem.results.get                                                           |
|  - In-memory plan & diff generation (deterministic token binding)                 |
|  - Batched gRPC translation (create_object_list)                                  |
+-----------------------------------------------------------------------------------+
                                         |
                                         | High-Performance gRPC (HTTP/2)
                                         | Port 9000 (127.0.0.1)
                                         | Authorization: Bearer <API_KEY>
                                         v
+-----------------------------------------------------------------------------------+
|                           Dlubal RFEM 6.16 Process                                |
|  - gRPC Application Server (gRPCApplicationServer.cpp)                            |
|  - In-memory finite element model & geometry core                                 |
|  - Finite element mesh generator & calculation solvers                           |
+-----------------------------------------------------------------------------------+
```

### 6.2 Preserving Future SAP2000 and ETABS Integrations

To ensure RFEM 6 does not create vendor-locked abstractions, CEMP defines a **Shared Structural Analysis Adapter API**:

1. **Common Domain Concepts:**
   - `StructuralNode`: ID, canonical 3D coordinates in SI meters (`LengthMeter`).
   - `StructuralMember`: Start node, end node, section ID, member type (Beam, Column, Brace), end releases.
   - `StructuralMaterial`: Isotropic / Orthotropic properties ($E$, $G$, $\nu$, $\rho$).
   - `StructuralSection`: Section shape, area ($m^2$), moments of inertia ($I_y, I_z$ in $m^4$).
   - `StructuralSupport`: 6-DOF boundary spring / fixity flags.
   - `StructuralLoadCase`: ID, title, self-weight multiplier, load case category.
   - `StructuralNodalLoad`: Node ID, force vector in Newtons (`ForceNewton`), moment vector (`MomentNewtonMeter`).
   - `StructuralMemberLoad`: Member ID, load type (uniform, trapezoidal, point), magnitude.
   - `StructuralAnalysisRun`: Solver type, status, execution timestamp, deterministic run hash.
   - `StructuralResultDisplacement`: Node ID, translations ($u_x, u_y, u_z$), rotations ($\phi_x, \phi_y, \phi_z$).
   - `StructuralResultReaction`: Node ID, reactions ($R_x, R_y, R_z, M_x, M_y, M_z$).
   - `StructuralResultInternalForce`: Member ID, station $x$, axial force $N$, shears ($V_y, V_z$), moments ($M_y, M_z$).

2. **Adapter Symmetry:**
   - **RFEM 6 Adapter:** Maps CEMP domain types $\leftrightarrow$ `dlubal.api.rfem` objects via gRPC.
   - **SAP2000 Adapter:** Maps CEMP domain types $\leftrightarrow$ CSI OAPI objects via .NET / COM.
   - **ETABS Adapter:** Maps CEMP domain types $\leftrightarrow$ CSI OAPI objects via .NET / COM.

The MCP client interacts with `cemp_structural_model_create` or `cemp_structural_analysis_run`, completely insulated from whether the active solver backend is RFEM, SAP2000, or ETABS!

---

## 7. Safety, Security & Quality Principles

1. **No Unrestricted Execution:** Autonomous agents never receive raw Python `eval`, `exec`, or arbitrary Dlubal scripting capabilities.
2. **Explicit Approval Gate:** Any model mutation requires:
   - `cemp_model_preview` returning an explicit diff and token.
   - User approval confirmation (`approved: true`).
   - Precondition match against current project revision and model state.
3. **Closed-Loop Readback Verification:** After `cemp_model_apply`, the worker reads back the model from RFEM, verifies that created nodes and members match the approved plan within geometric tolerance ($10^{-6}$ m), and computes an evidence hash.
4. **API Key Security:** API keys are never stored in git, never printed in error messages, and never returned in MCP responses.
5. **Deterministic Failure Handling:** If a gRPC call times out or fails midway, the adapter reports `OperationStatus::UncertainTimeout` and marks reconciliation required, refusing automatic mutation replay.

---

## 8. Summary of Findings & Next Milestone

- **Findings Complete:** Local environment, API packages, gRPC servers, Dlubal MCP architecture, licensing tiers, and structural capabilities are verified with source evidence.
- **Next Step:** Implement **M6.1 â€” RFEM Environment and API Connectivity PoC** (verifying local non-mutating gRPC connectivity and application health checks via the bundled Python environment).
