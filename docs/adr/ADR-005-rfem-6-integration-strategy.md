# ADR-005: RFEM 6 Integration Strategy — CEMP-Owned Python Worker vs Official MCP

**Date:** 2026-11-09
**Status:** ACCEPTED (M6.0 Architecture Decision, corrected in M6.0.1)
**Authors:** CEMP Architecture Team
**Relevant Context:** [ADR-003](ADR-003-worker-runtime-and-ipc.md), [ADR-004](ADR-004-autocad-native-worker.md), [RFEM 6 Integration Architecture](../architecture/rfem-6-integration.md), [ROADMAP.md](../../ROADMAP.md)

---

## 1. Context and Problem Statement

The Civil Engineering MCP Platform (CEMP) requires a finite-element structural analysis integration to model structures, apply loads, run solvers, and extract verified engineering results. The immediate use case is the **DASK Maket** earthquake-resistant building competition, but the architecture must serve as the foundation for general structural engineering automation and accommodate upcoming **CSI SAP2000** and **CSI ETABS** adapters.

Dlubal RFEM 6 is installed on the developer workstation (`RFEM 6.16.0006.370`, bundled with Python 3.12.2 and `dlubal.api 2.16.6.370`). RFEM 6 provides two external interfaces:
1. An official gRPC WebService server (listening locally on port 9000).
2. An official Model Context Protocol (MCP) server package (`dlubal-mcp`, module `dlubal_mcp`) communicating over `stdio`.

CEMP must decide how to integrate RFEM 6:
- Should CEMP connect directly to Dlubal's official MCP server as an external MCP tool provider?
- Should CEMP implement its own RFEM adapter worker communicating with RFEM's gRPC server?
- Or should CEMP adopt a hybrid architecture?

---

## 2. Considered Alternatives

### Option A: Use Official Dlubal MCP Directly

In this option, CEMP registers `dlubal-mcp` as an external MCP server. AI agents interact directly with the tools exposed by `dlubal-mcp`.

**Advantages:**
- Zero custom adapter code to write for RFEM communication.
- Maintained by Dlubal Software.

**Disadvantages:**
- **No CEMP Type Safety:** Bypasses `cemp-units`. Geometry and loads are passed as raw dimensionless floats.
- **No Mutation Approval Gates:** Lacks CEMP's mandatory 2-phase preview/approval/apply workflow. LLM calls mutate the active user model immediately.
- **No Verification Evidence:** Success is reported as text/JSON strings without independent readback, cryptographic hashing, or CEMP 7-level verification.
- **API Quota Depletion Risk:** Dlubal meters API calls against a monthly Core request quota (Free plan: 500 Core requests/month). Conversational agent loops invoking fine-grained tools individually quickly exhaust this quota.
- **Vendor Lock-in / Non-Reusability:** Does not establish a common structural abstraction. SAP2000 and ETABS have no official MCP servers, forcing fragmented architectures later.
- **API Fragility:** Recent releases broke backward compatibility (moving from HTTP port 7130 to stdio, renaming packages, adding tokens).

---

### Option B: Build a CEMP-Owned RFEM Adapter Worker

In this option, CEMP's Rust core launches a dedicated Python worker (`workers/rfem-python/`) via CEMP's versioned worker IPC (`cemp.worker.ipc` v1.0). The worker imports `dlubal.api` and connects to RFEM's local gRPC server on port 9000.

**Advantages:**
- **Unified Structural Domain Model:** Translates nodes, members, loads, and results into normalized CEMP types with compile-time physical dimensions (`cemp-units`).
- **Complete Reusability for SAP2000 and ETABS:** The same MCP tool interface (`cemp_structural_*`) and domain model are shared across RFEM, SAP2000, and ETABS.
- **Controlled Mutations:** Enforces CEMP's two-phase preview $\rightarrow$ approval $\rightarrow$ apply mutation gate with deterministic diffs and revision checks.
- **API Request Quota Optimization:** Batches model creation via `create_object_list()` (consuming only 1 Core API request for batch entity creation instead of 1 Core request per individual entity).
- **Engineering Verification Evidence:** Implements Level 5 (`ContractVerified`), Level 6 (`WorkflowVerified` with closed-loop readback), and Level 7 (`EngineeringChecked` with independent reference comparisons).
- **Security:** Autonomous agents are restricted to bounded CEMP operations. No arbitrary Python execution or script execution tools are exposed.

**Disadvantages:**
- Requires implementing and maintaining the Python worker shim and domain mapping.

---

### Option C: Hybrid Architecture (Authoritative Adapter + Optional MCP Discovery)

In this option, CEMP implements **Option B as its core authoritative engine**. Additionally, CEMP documents and permits the official `dlubal-mcp` to be configured as an optional external discovery/read-only exploration provider for AI clients, but explicitly marks it non-authoritative for CEMP workflows.

**Advantages:**
- Combines all advantages of Option B (safety, type integrity, auditability, SAP2000 alignment).
- Permits users to leverage Dlubal's native MCP for interactive AI GUI chat if desired, without compromising CEMP's engineering data integrity.
- Identical to the architectural posture adopted for AutoCAD in [ADR-004](ADR-004-autocad-native-worker.md) and [Autodesk MCP Evaluation](../research/AUTOCAD-MCP-EVALUATION.md).

---

## 3. Decision

We accept **Option C (Hybrid Architecture)**, with **Option B as the primary and authoritative implementation strategy**:

1. CEMP will implement a native Python worker under `workers/rfem-python/` implementing the `cemp.worker.ipc` v1.0 JSON Lines protocol.
2. The worker execution environment will be evaluated and verified in M6.1 (comparing the bundled Python 3.12 at `D:\Dlubal\RFEM 6.16\bin\python.exe` against a dedicated virtual environment).
3. Communication with RFEM 6 will occur strictly over the local **gRPC WebService server (port 9000)**.
4. Legacy SOAP/WebServices is rejected and will not be used.
5. All mutations must be batched (`create_object_list`) to respect Core API subscription quotas.
6. The shared domain abstractions developed in this track will form the foundation for upcoming CSI SAP2000 and ETABS adapters.

---

## 4. Consequences

### Positive Consequences
- **Engineering Safety:** Preserves CEMP's 2-phase preview/approval/apply workflow, revision freshness checks, and closed-loop readback verification.
- **Dimensional Correctness:** All physical quantities (coordinates, forces, moments, displacements, stresses) are validated at compile time by `cemp-units`.
- **Extensibility:** The same structural domain model powers RFEM 6, SAP2000, and ETABS.
- **Cost / Quota Efficiency:** Minimizes gRPC request consumption against Dlubal API subscriptions through batching.
- **Process Isolation:** The RFEM worker runs in a separate process communicating via stdio JSON Lines framing; a worker crash or gRPC timeout does not destabilize CEMP core.

### Negative Consequences / Trade-offs
- CEMP must maintain the Python worker shim (`cemp_rfem_worker.py`).
- Requires the user to have a configured Dlubal API key to execute gRPC calls.

---

## 5. Rejected Alternatives

- **Option A (Pure Official MCP):** Rejected as the authoritative engine due to lack of type safety, lack of approval gates, rapid API quota depletion, and inability to support SAP2000/ETABS under a common model.
- **Direct Rust gRPC via `tonic`:** Rejected because generating Rust bindings from Dlubal's extensive, rapidly evolving proto files would require substantial boilerplate and lacks Dlubal's high-level helper functions, DataFrame conversions, and verification scripts that `dlubal.api` already provides in Python.
- **Legacy SOAP Client:** Rejected because Dlubal officially placed SOAP into maintenance mode in mid-2025 and disabled it by default in RFEM 6.16.
