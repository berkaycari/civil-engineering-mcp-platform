# M6.0 Acceptance Record â€” RFEM 6 Integration Research & Architecture Specification

**Milestone:** M6.0 (RFEM 6 Integration Research, Architecture Decision & Roadmap Planning)
**Status:** Completed (2026-11-09)
**Authors:** CEMP Architecture Team
**Related Documents:** [RFEM 6 Integration Architecture](../architecture/rfem-6-integration.md), [ADR-005](../adr/ADR-005-rfem-6-integration-strategy.md), [RFEM 6 Capability Matrix](../architecture/rfem-6-capability-matrix.md), [ROADMAP.md](../../ROADMAP.md)

---

## 1. Milestone Objective and Scope

The objective of milestone M6.0 was to perform a comprehensive, evidence-based technical investigation of the installed Dlubal RFEM 6 environment on the developer workstation and establish an architectural strategy and roadmap for integrating RFEM 6 into CEMP as its pilot structural analysis adapter, while preserving future CSI SAP2000 and ETABS integrations.

### Explicit Scope Restrictions Enforced
- **Research, architecture, and planning only.**
- No RFEM worker was implemented.
- No RFEM dependencies were added to the Rust workspace.
- No existing integrations (AutoCAD M5, DXF M2, Excel M3, Worker IPC M4) were altered.
- No user API configuration or credentials were modified.
- No paid subscriptions were initiated and no paid API calls were made.

---

## 2. Developer Environment & Local Inspection Evidence

All local facts were inspected live directly on the developer workstation without assumptions:

| Property | Discovered Fact | Evidence Source |
|---|---|---|
| **Host Operating System** | Windows 10/11 x64 (`NT 10.0.26200`) | Process and log inspection |
| **RFEM 6 Product Version** | `6.16.0006.370` (Raw `6.16.6.370`) | `D:\Dlubal\RFEM 6.16\bin\RFEM6.exe` VersionInfo |
| **RFEM 6 Private Build** | `93dd93a295a` | `RFEM6.exe` VersionInfo `PrivateBuild` |
| **Installation Directory** | `D:\Dlubal\RFEM 6.16\` | Registry `HKLM:\Software\Dlubal\RFEM\6.16` |
| **Main Executables** | `RFEM6.exe`, `RFEM6Server.exe` in `bin/` | File system check |
| **Active License** | Dlubal RFEM 6 Trial (`Dlubal RFEM Trial \| 6.16.0006`) | Live window title in `logs/*.log` |
| **Bundled Python Runtime** | Python `3.12.2` (tags/v3.12.2) | `D:\Dlubal\RFEM 6.16\bin\python.exe` |
| **Installed `dlubal.api`** | Version `2.16.6.370` | Bundled site-packages `importlib.metadata` |
| **Installed `dlubal.pydantic_schema`** | Version `2.16.6.370` | Bundled site-packages `importlib.metadata` |
| **Installed `mcp` SDK** | Version `1.13.1` (FastMCP dependencies present) | Bundled site-packages `importlib.metadata` |
| **Installed `dlubal-mcp`** | **Not installed** in bundled environment | Bundled site-packages distribution scan |
| **gRPC Server Autostart** | Enabled by default (`true`) on port `9000` | `configs/general.xml`, confirmed in runtime log |
| **SOAP Server Autostart** | Disabled by default (`false`) on port range `8081-8089` | `configs/general.xml` |
| **API Configuration File** | `%LOCALAPPDATA%\Dlubal\api\config.ini` does **not** exist | Live file system check |
| **Configured API Key** | None configured | No `config.ini`, no `DLUBAL_API_KEY` |

---

## 3. Key Findings

### 3.1 Official Dlubal MCP Status
- The official package is `dlubal-mcp` (module `dlubal_mcp`) on PyPI.
- It is a Python application built on FastMCP, acting as an AI bridge to RFEM 6, RSTAB 9, and RSECTION 1.
- In recent releases (v1.0.17+), the communication transport migrated from HTTP (`http://127.0.0.1:7130/mcp`) to **`stdio`**.
- **Installation Procedure:** Official instructions (`https://apidocs.dlubal.com/installation_mcp.html`) mandate installing into a **separate Python virtual environment** (Python 3.11, 3.12, or 3.13) with `dlubal.api==2.16.*` rather than modifying RFEM's bundled Python.
- **Scripting Security:** Defaults to structured tools. Arbitrary Python script execution is controlled via `DLUBAL_MCP_ALLOW_SCRIPTS=false`. Enabling arbitrary script execution exposes security hazards and bypasses CEMP approval gates.
- **Runtime Distinction:** Official MCP runtime uses a separate virtual environment, whereas CEMP worker runtime is a dedicated process (evaluating bundled Python 3.12 vs separate venv in M6.1).

### 3.2 Licensing & Request Metering Boundary
- Dlubal decouples the RFEM software license (Commercial, Educational, Student, Trial) from API usage.
- All gRPC API methods require an **API key** (`Authorization: Bearer <KEY>`).
- Methods are formally split into:
  - **Service Methods:** Diagnostic/utility methods (`get_application_info()`, `get_subscription_info()`). Logged in session history, but **not charged** against monthly request quotas.
  - **Core Methods:** Domain mutations, calculations, and result queries (`create_model()`, `create_object_list()`, `calculate_all()`, `get_results()`). Charged directly against monthly quotas.
- Published Monthly Core Request Limits (Source: `https://apidocs.dlubal.com/pricing.html`, verified 2026-11-09):
  - **Free:** 500 Core requests / month
  - **Basic:** 3,000 Core requests / month
  - **Professional:** 10,000 Core requests / month
  - **Premium:** 25,000 Core requests / month
- **Realistic Request Budgeting:** A full model workflow requires ~6-8 Core calls (`create_model`, batched `create_object_list`, `calculate_all`, result queries, and readback verification). Batched creation preserves the quota, enabling ~70 full model runs/month on the Free tier.

### 3.3 Structural Engineering & DASK Maket Feasibility
- Baseline: **DASK 2026 Depreme Dayanıklı Bina Tasarımı Yarışması Teknik Şartnamesi** (`https://binatasarimi.dask.gov.tr/Files/2026-Teknik-Sartname.pdf`). Future rules (2027+) may change.
- **Preliminary Static Sizing:** 100% executable in **RFEM 6 Base Program** (frame topology, timber/balsa material, custom thin sections, self-weight, equivalent lateral static forces, static drift, and base shear equilibrium).
- **Mandatory Dynamic Predictions:** The competition's mandatory behavior predictions (maximum relative roof displacement and maximum absolute floor acceleration under KYH1 and KYH2 ground-motion accelerograms) require **Time History Analysis** (Zaman Tanım Alanında Hesap) and its prerequisite **Modal Analysis** add-on.
- **License Availability:** Fully available under the installed 90-day Trial license on the developer machine; standard student and commercial deployments require explicit licensing for these add-ons.

### 3.4 Architecture Decision (ADR-005)
- CEMP adopts a **Hybrid Architecture (Option C, Accepted in ADR-005)**:
  - **Authoritative Core:** A CEMP-owned Python worker (`workers/rfem-python/`) communicating via `cemp.worker.ipc` v1.0 JSON Lines framing. It wraps `dlubal.api`, batches mutations, enforces CEMP's 2-phase preview/approval/apply gate, and normalizes entities into CEMP types with compile-time physical units (`cemp-units`).
  - **Shared Domain Model:** The structural types and MCP tools (`cemp_structural_*`) are backend-agnostic and will be directly reused for upcoming SAP2000 and ETABS adapters.
  - **External Discovery:** Official `dlubal-mcp` is documented as an optional external discovery tool, mirroring CEMP's AutoCAD MCP strategy.

---

## 4. Deliverables Produced in M6.0

1. `docs/architecture/rfem-6-integration.md` — Comprehensive architecture and technical evaluation.
2. `docs/adr/ADR-005-rfem-6-integration-strategy.md` — Architecture Decision Record evaluating Options A, B, and C (Status: ACCEPTED).
3. `docs/architecture/rfem-6-capability-matrix.md` — Detailed capability matrix mapping RFEM, gRPC API, MCP, and licensing tiers.
4. `docs/milestones/rfem-integration-architecture-acceptance-m6.0.md` — This official acceptance record.
5. `ROADMAP.md` — Updated with the M6 RFEM integration track and detailed milestone sequencing.

---

## 5. Verification Checks

- **Git Status:** Working tree clean prior to research; only intended documentation files modified.
- **Secret & Credential Inspection:** Confirmed zero API keys, passwords, or secrets exist in repository or diff.
- **Documentation Quality Gate:** `git diff --check` passed cleanly with no trailing whitespace or syntax errors.
- **Scope Verification:** Confirmed zero source code files, dependencies, or existing adapters were touched.

---

## 6. Known Risks and Unresolved Questions

1. **Dlubal API Key Dependency:** Executing gRPC calls in M6.1+ requires a configured Dlubal API key. The user will need to configure a free key in `%LOCALAPPDATA%\Dlubal\api\config.ini` or pass an environment variable.
2. **RFEM 6 Running Instance Requirement:** The gRPC server runs inside `RFEM6.exe`. RFEM 6 must be launched before the adapter can communicate. CEMP should detect when RFEM is closed and report clear instructions rather than crashing.
3. **Monthly Free Tier Limits (500 Core requests/month):** Automated test suites must make judicious use of mock/fake gRPC responses for routine regression testing, reserving live gRPC calls for targeted end-to-end acceptance tests.

---

## 7. Recommended Next Milestone

**M6.1 — RFEM Environment and API Connectivity PoC:**
- Evaluate worker execution runtime (testing bundled Python 3.12 at `D:\Dlubal\RFEM 6.16\bin\python.exe` vs a dedicated virtual environment).
- Implement non-mutating CEMP worker diagnostic operation `rfem.health` (process check, port 9000 reachability, API key presence without secret leakage).
- Implement CEMP worker operation `rfem.application_info` mapping to Dlubal's `get_application_info()` Service method (non-billable, zero Core request quota consumption).
- Keep M6.1 strictly non-mutating (zero model creation, modification, calculation, or result extraction Core calls).
