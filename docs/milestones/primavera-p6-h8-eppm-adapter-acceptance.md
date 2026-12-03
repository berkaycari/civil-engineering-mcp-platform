# Primavera P6-H8 Optional Connected P6 EPPM Adapter Acceptance Record

**Status:** Contract Verified Offline / Live Deployment Deferred  
**Milestone:** P6-H8 — Optional Connected P6 EPPM REST Adapter Contract  
**Workspace Crates Modified:** `crates/cemp-primavera`

## 1. Delivered Scope

- **EPPM REST Adapter Contract (`crates/cemp-primavera/src/eppm_adapter.rs` & `crates/cemp-primavera/src/lib.rs`):**
  - Strictly distinguishes `PrimaveraTargetDeployment::P6ProfessionalStandaloneFileExchange`, `P6EppmRest`, and `OraclePrimaveraCloud`.
  - Ships disabled by default (`EppmAdapterConfig::default().enabled == false`, `allow_scoped_writes == false`, `allow_job_execution == false`) so offline XER/PMXML/CPM workflows continue completely unaffected.
  - Enforces redacted `Debug` & zero `Serialize` credential hygiene on `EppmCredentials`.
  - Enforces explicit tenant/project allowlists (`allowed_project_object_ids`), bounded pagination (`max_page_size`), bounded transient retries, and SHA-256 `EppmImmutableSnapshot` generation.
  - Scoped writes require preview -> `SignedApprovalToken` (`EPPM_WRITE_APPROVAL_DOMAIN`) -> live source fingerprint check -> operation-shaped allowlist (`UpdateActivityDuration`, `UpdateActivityProgress`, `UpdateRelationshipLag`) -> independent post-write readback, explicitly blocking direct database writes and arbitrary API passthrough.
  - Documented EPPM jobs (`ScheduleProject`, `LevelProject`, `SummarizeProject`) persist `EppmJobJournal` atomically to workspace files, bound polling, refuse blind retries on `UncertainRequiresReconciliation`, and settle via `reconcile_eppm_job`.
- **Contract Tests (`crates/cemp-primavera/tests/p6_h8_eppm_adapter_contract_tests.rs`):**
  - Mock `EppmRestTransport` validates disabled-by-default continuity, credential redaction, auth/permission errors, tenant isolation, pagination, immutable snapshot, preview/approval/stale-fingerprint/readback, forbidden DB/passthrough rejection, and job lifecycle reconciliation.

## 2. Explicit Scope & Live-Deployment Deferral

- No live Oracle Primavera P6 EPPM REST server or OPC deployment exists in this offline environment; live server integration testing remains **deferred and unverified** until an authorized deployment and version are available.
