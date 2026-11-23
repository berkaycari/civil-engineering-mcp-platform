# RFEM 6 Integration Architecture & Technical Evaluation

**Document Date:** 2026-11-09
**Status:** Accepted Architecture Specification (M6.0 Research & Planning)
**Related Documents:** [ADR-005](../adr/ADR-005-rfem-6-integration-strategy.md), [RFEM 6 Capability Matrix](rfem-6-capability-matrix.md), [M6.0 Acceptance Record](../milestones/rfem-integration-architecture-acceptance-m6.0.md), [ROADMAP.md](../../ROADMAP.md)

---

## 1. Executive Summary

This document establishes the technical foundation and architecture strategy for integrating **Dlubal RFEM 6** into the **Civil Engineering MCP Platform (CEMP)**.

RFEM 6 serves as the **pilot structural analysis software integration** for CEMP. The architectural abstractions developed for RFEM 6 are designed from inception to be general-purpose and extensible, providing a unified structural analysis domain model that will subsequently power upcoming **CSI SAP2000** and **CSI ETABS** adapters.

Based on live system inspection of the developer workstation and comprehensive official Dlubal API documentation research:
1. **Installed Environment:** RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`, 90-day Trial license) is installed at `D:\Dlubal\RFEM 6.16\`. It bundles Python 3.12.2 and the official `dlubal.api` package (`2.16.6.370`).
2. **Official gRPC API:** RFEM 6 features a modern, high-performance gRPC server listening by default on port `9000` (insecure HTTP/2 loopback), autostarted with RFEM.
3. **Official Dlubal MCP:** Dlubal provides an official Model Context Protocol server (`dlubal-mcp`, module `dlubal_mcp`), which transitioned in recent releases (v1.0.17+) from HTTP (`7130/mcp`) to `stdio` transport. The official setup uses a separate Python virtual environment (Python 3.11-3.13) with `dlubal.api==2.16.*`.
4. **Licensing & Metering Boundary:** Dlubal decouples the RFEM software license from API usage. Calls are categorized into **Service** methods (tracked, free of charge) and **Core** methods (charged against monthly quota). All gRPC calls require an **API key**. Monthly Core request limits are Free: 500, Basic: 3,000, Professional: 10,000, Premium: 25,000 (verified 2026-11-09 from `https://apidocs.dlubal.com/pricing.html`). Calls made through official MCP consume this Core quota when invoking Core methods.
5. **Architecture Decision:** CEMP adopts a **Hybrid Architecture (Option C)**:
   - **Authority & Core Workflow:** A CEMP-owned Python worker running under CEMP's versioned worker IPC (`cemp.worker.ipc` v1.0). The worker wraps `dlubal.api`, enforces CEMP's 2-phase preview/approval/apply mutation gates, translates entities into normalized CEMP types with compile-time physical units (`cemp-units`), batches Core requests to conserve API quota, and provides evidence-backed verification.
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
| **Quota Consumption** | Core methods consume monthly quota | Core methods consume monthly quota | Legacy (not metered by gRPC quota) |
| **Security Surface** | Structured tools; script execution via flag | Restricted to compiled gRPC methods | Restricted to SOAP methods |

### 3.2 Detailed Analysis of Official Dlubal MCP

Official Documentation: `https://apidocs.dlubal.com/installation_mcp.html`

#### 1. Official Installation Procedure (Separate Virtual Environment)

The official Dlubal MCP installation procedure requires a **separate Python virtual environment** rather than modifying or polluting RFEM's internal bundled Python:

- **Supported Python Runtimes:** Python 3.11, 3.12, or 3.13.
- **Package Family:** `dlubal-mcp` with matching minor API package version (`dlubal.api==2.16.*` for RFEM 6.16).
- **Standard Installation:**
  ```bash
  python -m venv dlubal_mcp_env
  dlubal_mcp_env\Scripts\activate
  pip install dlubal-mcp dlubal.api==2.16.*
  ```
- **Alternative Isolated Launcher (`uvx`):**
  ```json
  {
    "mcpServers": {
      "dlubal-mcp": {
        "command": "uvx",
        "args": [
          "--python", "3.12",
          "--from", "dlubal-mcp",
          "--with", "dlubal.api==2.16.*",
          "python", "-m", "dlubal_mcp",
          "--transport", "stdio"
        ]
      }
    }
  }
  ```
- **Startup Command:** `python -m dlubal_mcp --transport stdio`

> [!WARNING]
> Do **not** install `dlubal-mcp` directly into RFEM's bundled Python (`D:\Dlubal\RFEM 6.16\bin\Lib\site-packages`). Dlubal officially specifies maintaining a dedicated virtual environment for the MCP server.

#### 2. Runtime Distinction: Official MCP vs CEMP Worker

| Aspect | Official Dlubal MCP Runtime | CEMP-Owned RFEM Worker Runtime |
|---|---|---|
| **Process Role** | External AI tool server (`FastMCP`) | Native CEMP worker shim (`cemp.worker.ipc` v1.0) |
| **Python Environment** | Dedicated virtual environment (`dlubal_mcp_env`) | Dedicated worker process (evaluating bundled Python 3.12 vs separate venv in M6.1) |
| **Packages Required** | `dlubal-mcp`, `dlubal.api==2.16.*`, `fastmcp` | `cemp` worker protocol shim, `dlubal.api` |
| **Coupling** | Independent process; can be installed or removed without affecting CEMP core | Managed directly by CEMP worker launcher via stdio JSON Lines |

#### 3. Scripting Controls & Security Boundary (`DLUBAL_MCP_ALLOW_SCRIPTS`)

The official MCP server provides an environment switch to control script execution:
- **`DLUBAL_MCP_ALLOW_SCRIPTS=false` (Default / Recommended):** Restricts the MCP server to structured, typed tools (model queries, object creation, calculation, result tables). Arbitrary code execution tools are disabled.
- **`DLUBAL_MCP_ALLOW_SCRIPTS=true` (High Risk):** Exposes free-form Python script execution directly to the AI agent.

> [!CAUTION]
> Enabling `DLUBAL_MCP_ALLOW_SCRIPTS=true` allows the AI model to execute arbitrary Python code inside the local environment without human approval, bypassing CEMP's 2-phase preview/approval gate and revision controls. CEMP strictly rejects autonomous arbitrary script execution in production workflows.

#### 4. Evolution & Breaking Changes
- In RFEM 6.13.0002, Dlubal launched `rfem_mcp_server` communicating over HTTP on port `7130`.
- In RFEM 2.14.11+, the package was renamed to `dlubal-mcp` (module `dlubal_mcp`) and unbundled from the base installer.
- In `dlubal-mcp` 1.0.13, access tokens were required for HTTP connections.
- In `dlubal-mcp` 1.0.17+, the transport switched to **`stdio`**, rendering old HTTP configuration blocks obsolete.

#### 5. Safety & Engineering Limitations
- **No CEMP Type Safety:** Tool arguments and returns do not enforce `cemp-units` dimensional safety.
- **No Approval Gates:** The MCP server modifies the open RFEM model immediately upon tool invocation.
- **No Deterministic Verification:** The server reports tool success, but does not provide independent hash evidence, closed-loop readback, or engineering verification levels.
- **API Quota Drain:** If an LLM interacts conversationally with granular tools (e.g. creating 10 nodes one by one), each tool invocation triggers a Core gRPC call, rapidly depleting the user's monthly Core request quota.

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

### 4.2 API Subscription Tiers & Request Limits

Official Source: `https://apidocs.dlubal.com/pricing.html` (Verified: 2026-11-09)

Dlubal meters API usage on a monthly subscription cycle based exclusively on **Core API requests**:

| Subscription Tier | Monthly Core API Request Limit | Active Users | Overage Allowed? | Intended Audience |
|---|---:|---|---|---|
| **Free Plan** | **500 Core requests / month** | 1 user | No (hard limit) | Exploration, PoC, student evaluation |
| **Basic Plan** | **3,000 Core requests / month** | Multi-user | Yes (metered per call) | Small offices, simple automations |
| **Professional** | **10,000 Core requests / month** | Multi-user | Yes | Engineering firms, automated design |
| **Premium** | **25,000 Core requests / month** | Multi-user | Yes | Enterprise integrations, CI/CD |

### 4.3 Method Classification: Service vs Core API Methods

Official Documentation:
- `https://apidocs.dlubal.com/pricing.html`
- `https://apidocs.dlubal.com/source/rst_methods/rfem/get_application_info.html`
- `https://apidocs.dlubal.com/source/rst_methods/rfem/get_subscription_info.html`
- `https://apidocs.dlubal.com/source/rst_methods/rfem/create_object_list.html`

Not every gRPC call consumes a billable request. Dlubal formally categorizes API methods into two types:

1. **Service Methods (Non-Metered / Free of Charge):**
   - Utility and diagnostic methods, such as `get_application_info()`, `get_subscription_info()`, and `close_connection()`.
   - **Accounting Behavior:** Recorded and tracked in session logs for monitoring, but **not charged** against the monthly Core request quota.
2. **Core Methods (Metered Against Quota):**
   - Engineering domain operations, including model lifecycle (`create_model()`, `save_model()`, `close_model()`), object mutation (`create_object_list()`, `update_object_list()`, `delete_object_list()`), meshing (`generate_mesh()`), solver execution (`calculate_all()`, `calculate_specific()`), and result extraction (`get_results()`, `get_result_table()`).
   - **Accounting Behavior:** Charged directly against the monthly Core request quota.
   - **Failed Calls:** Tracked in API session history; billing depends on method type (a failed Core call still registers against the session).

Calls made through the official `dlubal-mcp` server consume from the same monthly Core quota whenever the underlying tool invokes a Core method.

### 4.4 Realistic Request Budgeting & The Batching Imperative

The request budget must account for every Core call used during model creation, calculation, result extraction, and verification. We must **not** claim that an entire model workflow costs only a single request.

Consider modeling a 3D building frame with 60 nodes, 100 members, 12 supports, and 4 load cases:

#### Unbatched Approach (Single-Entity Calls):
- Model creation: 1 Core call
- Nodes, members, materials, sections, supports, load cases created individually: 176 Core calls
- Solver execution (`calculate_all`): 1 Core call
- Result extraction (displacements, reactions, member forces): 3 Core calls
- Readback verification: 176 Core calls
- **Total:** ~357 Core API requests per single run.
  Running this less than twice completely exhausts the 500-request monthly Free quota!

#### CEMP Batched Approach:
1. `create_model()` — **1 Core call**
2. `create_object_list()` (all 176 entities batched into one protobuf payload) — **1 Core call**
3. `calculate_all()` — **1 Core call**
4. `get_results()` (displacements, support reactions, member internal forces) — **3 Core calls**
5. `get_object_list()` (closed-loop readback verification of approved entities) — **1 Core call**
- **Total Realistic Budget:** **~7 Core API requests** per complete, verified model run.

With 500 Core requests/month on the Free plan, CEMP's batched approach enables **~70 complete, verified structural design cycles per month**, providing ample capacity for development, testing, and competition modeling.

**Architecture Rule:** CEMP RFEM adapters must strictly batch mutations using `create_object_list()` and `update_object_list()`. Unbatched iterative entity generation is strictly prohibited.

---

## 5. Structural Engineering Capabilities & DASK Maket Evaluation

### 5.1 Base Program vs Add-on Dependency Matrix

Official Dynamic Analysis References:
- `https://www.dlubal.com/en/downloads-and-information/documents/online-manuals/rfem-6-rstab-9-dynamic-analysis/002187` (Modal Analysis)
- `https://www.dlubal.com/en/downloads-and-information/documents/online-manuals/rfem-6-rstab-9-dynamic-analysis/002256` (Time History Analysis)
- `https://www.dlubal.com/en/downloads-and-information/documents/online-manuals/rfem-6-rstab-9-dynamic-analysis/000325` (Accelerograms)

| Structural Engineering Task | RFEM 6 Base Program | Add-on Required | Exposed in API? | Exposed in MCP? | Local Verification Status |
|---|---|---|---|---|---|
| **3D Geometry (Nodes, Lines, Members)** | **Yes** | None | Yes (`structure_core`) | Yes | Verified Local (`structure_core/*.proto`) |
| **Materials & Standard Cross-Sections** | **Yes** | None | Yes (`structure_core`) | Yes | Verified Local (`material.proto`, `cross_section.proto`) |
| **Nodal Supports & Member Hinges** | **Yes** | None | Yes (`types_for_nodes`) | Yes | Verified Local (`nodal_support.proto`, `member_hinge.proto`) |
| **Static Load Cases (Dead, Live, Wind)** | **Yes** | None | Yes (`loading`, `loads`) | Yes | Verified Local (`load_case.proto`, `member_load.proto`) |
| **Load Combinations (ULS, SLS)** | **Yes** | None | Yes (`loading`) | Yes | Verified Local (`load_combination.proto`) |
| **Linear Static Analysis (1st Order)** | **Yes** | None | Yes (`calculate_all`) | Yes | Verified Local (`application.proto:93`) |
| **Nodal Displacements & Drifts** | **Yes** | None | Yes (`results`) | Yes | Verified Local (`result_table.proto`) |
| **Support Reactions ($R_x, R_y, R_z$)** | **Yes** | None | Yes (`results`) | Yes | Verified Local (`result_table.proto`) |
| **Member Internal Forces ($N, V, M$)** | **Yes** | None | Yes (`results`) | Yes | Verified Local (`result_table.proto`) |
| **Second-Order P-Delta Analysis** | **Yes** (Static setting) | None | Yes (`StaticAnalysisSettings`) | Unverified | Verified Local (`Simple-Beam.py:91`) |
| **Modal Analysis (Natural Periods & Modes)**| No | **Modal Analysis** | Yes (`modal_analysis_settings`) | Unverified | Verified Local (`loading/modal_analysis_settings.proto`) |
| **Response Spectrum (Seismic Spectrum)** | No | **Response Spectrum** | Yes (`response_spectrum`) | Unverified | Verified Local (`dynamic_loads/response_spectrum.proto`) |
| **Time History Analysis (Accelerograms)** | No | **Time History Analysis** | Yes (`accelerogram`, `time_history_analysis_settings`)| Unverified | Verified Local (`dynamic_loads/accelerogram.proto`) |
| **Timber Design Checks (EC5)** | No | **Timber Design** | Yes (`timber_design_objects`) | Unverified | Verified Local (`timber_design/*.proto`) |
| **Steel Design Checks (EC3 / AISC)** | No | **Steel Design** | Yes (`steel_design_objects`) | Unverified | Verified Local (`steel_design/*.proto`) |
| **Structural Stability (Buckling)** | No | **Structure Stability** | Yes (`structure_advanced`) | Unverified | Verified Local (`structure_modification.proto`) |

### 5.2 DASK Competition Workflow Evaluation

Baseline Specification: **DASK 2026 Depreme Dayanıklı Bina Tasarımı Yarışması Teknik Şartnamesi** (`https://binatasarimi.dask.gov.tr/Files/2026-Teknik-Sartname.pdf`). Note that future competition editions (2027+) may introduce modified technical requirements.

#### 1. DASK Competition Requirements Overview
The DASK competition requires university teams to design, model, and construct a scaled multi-story balsa wood frame tested on an earthquake shake table.

The competition evaluation criteria require specific structural behavior predictions:
- **KYH1 Earthquake Level (Serviceability / Sık Deprem):** Low-amplitude ground-motion accelerogram test.
- **KYH2 Earthquake Level (Design / Tasarım Depremi):** High-amplitude ground-motion accelerogram test.
- **Mandatory Predicted Quantities:**
  1. Maximum relative roof displacement ($\Delta_{roof,max}$) for both KYH1 and KYH2.
  2. Maximum absolute floor acceleration ($a_{max}$) for both KYH1 and KYH2.
  3. Time-domain dynamic calculation (Zaman tanım alanında dinamik hesap) subjected to specified competition accelerograms.
  4. Scoring compares predicted peak responses directly against shake-table sensor measurements.

#### 2. Preliminary Static Sizing vs Dynamic Performance Workflow Distinction

We must distinguish between preliminary structural design and mandatory competition dynamic performance predictions:

1. **Preliminary Structural Sizing (Available in RFEM 6 Base Program):**
   - 3D space frame geometry generation (balsa columns, beams, diagonal braces, and floor levels).
   - Orthotropic / linear elastic balsa material properties and custom thin strip cross-sections.
   - Base plate boundary fixity (rigid anchor points).
   - Gravity load definition: self-weight and superimposed floor masses (representing steel plates on floors).
   - Equivalent lateral static force analysis (Eşdeğer Deprem Yükü) for initial stiffness and member capacity sizing.
   - Static drift and equilibrium checks ($\sum F_x = 0, \sum F_z = 0, \sum M = 0$).
   - **Conclusion:** Preliminary static design and capacity checks are **100% executable within the RFEM 6 Base Program**.

2. **Mandatory DASK Dynamic Performance Predictions (Requires Add-ons):**
   - The competition's mandatory behavior predictions (KYH1 and KYH2 time-history displacement and absolute acceleration profiles under ground-motion accelerograms) **cannot** be computed by static analysis alone.
   - **Time History Analysis Add-on:** Mandatory to apply ground-motion accelerograms (`dynamic_loads/accelerogram.proto`) and compute time-domain response histories.
   - **Modal Analysis Add-on:** Prerequisite for modal time history linear dynamic solvers (determining natural frequencies, modal mass participation, and mode shapes).
   - **API Exposure:** Fully supported in the installed RFEM 6.16 API via `rfem.dynamic_loads.Accelerogram`, `rfem.loading.ModalAnalysisSettings`, and `rfem.loading.TimeHistoryAnalysisSettings`.
   - **Local License Entitlement:** The installed **RFEM 6 Trial license** activates all add-ons during the 90-day trial period, enabling dynamic testing. However, under standard student or commercial licenses, the **Modal Analysis** and **Time History Analysis** add-ons must be explicitly licensed. Future competition modeling requires verifying the user's active license entitlements.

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
|  - Dedicated worker process (evaluating bundled Python 3.12 vs separate venv)     |
|  - Handles cemp.worker.ipc requests:                                              |
|      * rfem.health (local CEMP diagnostic: process, port 9000, API key check)     |
|      * rfem.application_info (maps to Dlubal Service method: non-billable)        |
|      * rfem.model.inspect (Core: model metadata, nodes, members, loads)           |
|      * rfem.model.preview (in-memory plan & diff, zero gRPC mutation)             |
|      * rfem.model.apply (Core: batched create_object_list, 1 Core call)           |
|      * rfem.analysis.run (Core: calculate_all)                                    |
|      * rfem.results.get (Core: get_results tabular query)                         |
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

- **Findings Complete:** Local environment, API packages, gRPC servers, Dlubal MCP architecture, licensing tiers, method accounting (Service vs Core), and structural capabilities are verified with source evidence.
- **Next Step:** Implement **M6.1 — RFEM Environment and API Connectivity PoC**:
  - Evaluate worker execution runtime (testing bundled Python 3.12 at `D:\Dlubal\RFEM 6.16\bin\python.exe` vs a dedicated virtual environment).
  - Implement CEMP worker diagnostic operation `rfem.health` (detecting RFEM process, checking port 9000 reachability, validating API configuration presence without exposing secrets).
  - Implement CEMP worker operation `rfem.application_info` mapping to Dlubal's `get_application_info()` method (verified as a `Service` method, logged but not consuming Core request quota).
  - Keep M6.1 strictly non-mutating (no model creation, modification, deletion, solver run, or result-query Core calls).
