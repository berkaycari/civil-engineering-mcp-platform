# Primavera P6-H12 Complete MCP Workflow Acceptance Record

**Status:** Accepted  
**Milestone:** P6-H12 — Machine-Readable Workflow Capability Matrix & End-to-End Acceptance Journeys  
**Workspace Crates Modified:** `crates/cemp-primavera`, `apps/cemp-mcp`

## 1. Delivered Scope

- **Machine-Readable Workflow Capability Matrix (`crates/cemp-primavera/src/workflow_capability_matrix.rs` & `lib.rs`):**
  - Materializes `CompleteWorkflowCapabilityMatrix` (`cemp.primavera.workflow_capability_matrix.v1`) across all six functional tool families (`ProjectAndActivityQueries`, `ChangePlans`, `WriteAndVerify`, `ScheduleAndResourceResults`, `ProgressAndBaselines`, `CostAndReporting`) and lifecycle actions (`Read`, `Plan`, `ArtifactWrite`, `HostApply`, `IndependentVerify`), binding each entry with deployment, build, DB mode, file format, risk class, entitlement, limitations, SHA-256 `evidence_hash`, and stable `reason_code`.
- **Shared Runtime Discovery (`apps/cemp-mcp/src/desktop_introspection.rs`):**
  - Exposes `get_primavera_workflow_capability_matrix` and `query_runtime_primavera_capability` so Desktop and MCP share the exact single source of truth.
- **End-to-End Two-Journey Acceptance Suite (`apps/cemp-mcp/tests/p6_h12_complete_mcp_workflow_acceptance_test.rs`):**
  - **Journey 1 (Greenfield):** Project creation -> WBS & schedule -> effective-dated resource rates & repeatable local leveling -> baseline rev1/rev2 comparison -> 2 non-duplicated financial periods + EVM -> headless report & 6-sheet Excel + XER/PMXML export -> independent XER re-read & manifest verification.
  - **Journey 2 (Preexisting External Schedule & Safety Boundaries):** Turkish CP1254 external XER import -> preservation-first patch preview + `SignedApprovalToken` transactional publish + malformed input fail-closed rejection + disabled EPPM adapter isolation + full capability matrix audit.

## 2. Explicit Scope Boundaries

- Every offline XER/PMXML/CPM/cost/EVM operation resolves as `AvailableVerifiedOffline`.
- Live Windows Primavera P6 GUI import/re-export resolves strictly as `AvailableOperatorHandoff` with an explicit 4-step handoff workflow (`P6_HOST_APPLY_REQUIRES_OPERATOR_GUI`).
- `P6EppmRest` resolves as `UnavailableNoDeployment` (`EPPM_ADAPTER_DISABLED_NO_LIVE_DEPLOYMENT`) and `OraclePrimaveraCloud` resolves as `Unsupported` (`OPC_TARGET_UNSUPPORTED_IN_RELEASE`).
