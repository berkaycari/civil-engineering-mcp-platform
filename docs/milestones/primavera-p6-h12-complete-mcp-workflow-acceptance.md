# Primavera P6-H12 Complete MCP Workflow Acceptance Record

**Status:** Accepted  
**Milestone:** P6-H12 — Machine-Readable Workflow Capability Matrix & End-to-End Acceptance Journeys  
**Workspace Crates Modified:** `crates/cemp-primavera`, `apps/cemp-mcp`

## 1. Delivered Scope

- **Machine-Readable Workflow Capability Matrix (`crates/cemp-primavera/src/workflow_capability_matrix.rs` & `lib.rs`):**
  - Materializes `CompleteWorkflowCapabilityMatrix` (`cemp.primavera.workflow_capability_matrix.v1`) across all six functional tool families (`ProjectAndActivityQueries`, `ChangePlans`, `WriteAndVerify`, `ScheduleAndResourceResults`, `ProgressAndBaselines`, `CostAndReporting`) and lifecycle actions (`Read`, `Plan`, `ArtifactWrite`, `HostApply`, `IndependentVerify`), binding each entry with deployment, build, DB mode, file format, risk class, entitlement, limitations, SHA-256 `evidence_hash`, and stable `reason_code`.
- **Shared Runtime Discovery (`apps/cemp-mcp/src/desktop_introspection.rs` & `apps/cemp-mcp/src/workflows/scheduling/primavera_hardening.rs`):**
  - Exposes `get_primavera_workflow_capability_matrix` and `query_runtime_primavera_capability` so Desktop and MCP share the exact single source of truth, plus 10 new `Schedule` MCP tools (`cemp_schedule_xer_patch_preview`/`apply`, `cemp_schedule_resource_leveling`, `cemp_schedule_earned_value`, `cemp_schedule_controls_preview`/`apply`, `cemp_schedule_author_preview`/`apply`, `cemp_schedule_portfolio_report`, `cemp_primavera_capability_matrix`) bringing the catalog to `99` tools synchronized at `v0.2.2`.
- **End-to-End Two-Journey Acceptance Suite (`apps/cemp-mcp/tests/p6_h12_complete_mcp_workflow_acceptance_test.rs`):**
  - **Journey 1 (Greenfield — Domain & Real Stdio MCP):** Project creation -> GlobalChange update -> WBS & schedule -> effective-dated resource rates & repeatable local leveling -> baseline/progress controls -> 2 non-duplicated financial periods + EVM -> headless report & 6-sheet Excel + XER/PMXML export -> independent XER re-read & manifest verification (`p6_h12_runtime_capability_matrix_and_both_user_journeys` and `p6_h12_both_journeys_via_actual_mcp_stdio_calls`).
  - **Journey 2 (Preexisting External Schedule & Safety Boundaries — Domain & Real Stdio MCP):** Turkish CP1254 external XER audit -> preservation-first patch preview + `SignedApprovalToken` transactional publish -> independent XER re-read audit via `cemp_schedule_xer_audit`, malformed input fail-closed rejection, disabled EPPM adapter isolation, and full capability matrix audit.

## 2. Explicit Scope Boundaries

- Every offline XER/PMXML/CPM/cost/EVM operation resolves as `AvailableVerifiedOffline`.
- Live Windows Primavera P6 GUI import/re-export resolves strictly as `AvailableOperatorHandoff` with an explicit 4-step handoff workflow (`P6_HOST_APPLY_REQUIRES_OPERATOR_GUI`).
- `P6EppmRest` resolves as `UnavailableNoDeployment` (`EPPM_ADAPTER_DISABLED_NO_LIVE_DEPLOYMENT`) and `OraclePrimaveraCloud` resolves as `Unsupported` (`OPC_TARGET_UNSUPPORTED_IN_RELEASE`).
