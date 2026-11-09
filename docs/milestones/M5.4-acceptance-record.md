# M5.4 Acceptance Record — Controlled AutoCAD Drawing Mutations

**Milestone:** M5.4 — Controlled AutoCAD Drawing Mutations  
**Status:** Completed  
**Date:** 2026-11-09  
**Architecture Reference:** `docs/adr/ADR-004-autocad-native-worker.md` (Topology C)

---

## 1. Implemented Capabilities

1. **Typed C# Contracts (`workers/autocad-dotnet/src/Cemp.AutoCad.Contracts/`):**
   - Added command identifiers and IPC capability constants in `BridgeModels.cs` and `WorkerIpcModels.cs`:
     - `autocad.drawing.preview_change` (`CapDrawingPreviewChange`): `MutationPreview` permission scope, preview only, no approval required, `idempotent_mutation`, `never_retry_automatically`.
     - `autocad.drawing.apply_change` (`CapDrawingApplyChange`): `MutationApply` permission scope, explicit approval mandatory (`approved: true`), supports preview, `non_idempotent_mutation`, `reconciliation_required_before_retry`.
     - `autocad.drawing.export_dxf_copy` (`CapDrawingExportDxfCopy`): `DeliverableExport` permission scope, explicit approval mandatory (`approved: true`), `idempotent_mutation`, `never_retry_automatically`.
   - Comprehensive closed typed DTO model in `MutationModels.cs` with strict unknown field rejection (`[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]`):
     - `CreateLayerMutationDto`: Layer name (validates against AutoCAD forbidden characters `<>/\\":;?*|=`), ACI color index (1–255), optional linetype and lineweight.
     - `CreateLineMutationDto`: Start and end 2D/3D coordinates; rejects degenerate lines (length $< 10^{-9}$), NaN/infinity, and out-of-range coordinates.
     - `CreateCircleMutationDto`: Center coordinate and radius in range $[10^{-6}, 10^9]$; rejects non-finite values and negative/zero radius.
     - `CreateArcMutationDto`: Center coordinate, positive radius, start and end angles in radians; rejects identical start/end angles ($< 10^{-9}$ rad difference) and non-finite values.
     - `CreatePolylineMutationDto` & `PolylineVertexMutationDto`: Planar 2D polyline vertices with optional bulge factor; enforces at least 2 vertices, closed flag, and coordinate range limits $[-10^9, 10^9]$.
     - `ReassignLayerMutationDto`: Reassigns layer of explicitly identified entity handles; enforces bounded handle batches ($\le 1,000$ handles per batch).
     - `DrawingMutationBatchDto`: Container enforcing non-empty batches and maximum batch operation cap ($\le 1,000$ operations).
     - `DrawingPreviewRequest`, `DrawingPreviewResponse`, `DrawingApplyRequest`, `DrawingApplyResponse`, `ReadbackVerificationDto`, `ExportDxfCopyRequest`, `ExportDxfCopyResponse`.

2. **C# Core Mutation & Cryptographic Token Helper (`workers/autocad-dotnet/src/Cemp.AutoCad.Core/`):**
   - `PreviewTokenHelper` in `Mutation/PreviewTokenHelper.cs`:
     - Computes canonical SHA-256 hash of `DrawingMutationBatchDto`.
     - Computes drawing state digest over document ID, `DBMOD`, `edit_counter`, `INSUNITS`, and targeted entity handles.
     - Issues HMAC-SHA256 preview tokens (`ptok.v1.<payload_b64>.<sig_b64>`) binding instance ID, document ID, drawing state digest, project ID, project revision, batch hash, UTC timestamps, protocol version, and plugin version.
     - Enforces fail-closed token verification: verifies cryptographic signature with fixed-time comparison, checks expiration (default 15 minutes), and ensures instance ID, document ID, batch SHA-256, and drawing state digest match the active drawing context exactly.
   - Extended `IDrawingSession` with `PreviewChanges`, `ApplyChanges`, and `ExportDxfCopy`.
   - Updated `NamedPipeBridgeServer` to dispatch the three mutation commands to the active drawing session on AutoCAD's main UI thread.

3. **C# In-Process AutoCAD Plugin (`workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/`):**
   - Implemented `AutoCadDrawingMutator` in `Mutation/AutoCadDrawingMutator.cs`:
     - **Preview (`PreviewChanges`):** Validates the mutation batch against active document and layers in read-only mode (`OpenMode.ForRead`); computes diff summary, operations summary, and issues cryptographic preview token. Zero entities opened for write, zero modifications made to drawing.
     - **Apply (`ApplyChanges`):**
       - Requires `approved: true` and non-empty `approval_reference`.
       - Re-verifies preview token against active drawing context (fails with `STALE_DRAWING_CONTEXT` if `DBMOD` or `edit_counter` changed, or `ACTIVE_DOCUMENT_CHANGED` if active tab switched).
       - Obtains `DocumentLock`, begins a single atomic `Transaction`, opens `BlockTableRecord.ModelSpace` for write.
       - Creates requested layers with specified ACI color, linetype, and lineweight.
       - Appends `Line`, `Circle`, `Arc`, and `Polyline` entities into model space.
       - Reassigns target layer for specified entity handles.
       - Executes in-process readback verification confirming every created and reassigned handle exists in the database with matching entity type, layer, and geometry.
       - Commits the transaction on complete verification; aborts and disposes cleanly on any error before commit.
     - **Export DXF Copy (`ExportDxfCopy`):**
       - Under `DocumentLock`, invokes `Database.DxfOut(...)` targeting a staging directory path without modifying, saving, or overwriting the user's active DWG.
       - Computes SHA-256 digest and file byte size for host-side verification.

4. **C# Worker Shim Host (`workers/autocad-dotnet/src/Cemp.AutoCad.Worker/`):**
   - Updated `AutoCadWorkerHost` advertising M5.4 capabilities matching `cemp-adapter-api` idempotency and retry classifications:
     - `autocad.drawing.preview_change`: `idempotent_mutation`, `never_retry_automatically`.
     - `autocad.drawing.apply_change`: `non_idempotent_mutation`, `reconciliation_required_before_retry`.
     - `autocad.drawing.export_dxf_copy`: `idempotent_mutation`, `never_retry_automatically`.
   - Thread-safe bridge serialization ensuring concurrent operations cannot interleave frames over the named pipe.

5. **Rust Core Integration & MCP Tools (`apps/cemp-mcp/`):**
   - `apps/cemp-mcp/src/workers/autocad.rs`:
     - Registered `CAP_AUTOCAD_DRAWING_PREVIEW_CHANGE`, `CAP_AUTOCAD_DRAWING_APPLY_CHANGE`, `CAP_AUTOCAD_DRAWING_EXPORT_DXF_COPY` in `autocad_m5_capabilities()`.
     - Typed Rust DTOs implementing `JsonSchema`, `Serialize`, `Deserialize`, with strict geometric and batch validation rules.
   - `apps/cemp-mcp/src/workflows/autocad.rs`:
     - `preview_drawing_change_workflow`: Pre-validates mutation batch using Rust domain rules; invokes worker shim `autocad.drawing.preview_change`; audits preview operation.
     - `apply_drawing_change_workflow`: Validates mandatory approval preconditions (`approved = true`, `approval_reference`); dispatches `autocad.drawing.apply_change` through `WorkerRuntime`; audits execution with transaction state and readback verification.
     - `export_dxf_copy_workflow`: Validates approval; invokes `autocad.drawing.export_dxf_copy` exporting to staging directory; computes SHA-256 digest host-side; parses and verifies exported DXF using `cemp-dxf`; registers artifact in workspace `manifest.json` with `WorkflowVerified` provenance status when manifest exists.
   - `apps/cemp-mcp/src/tools.rs`:
     - Exposed `cemp_autocad_drawing_preview_change` (`handle_autocad_drawing_preview_change`).
     - Exposed `cemp_autocad_drawing_apply_change` (`handle_autocad_drawing_apply_change`).
     - Exposed `cemp_autocad_drawing_export_dxf_copy` (`handle_autocad_drawing_export_dxf_copy`).
   - `apps/cemp-mcp/src/lib.rs`:
     - Registered all three M5.4 MCP tools on `CempServer`.

---

## 2. Automated Test & Quality Gate Results

1. **C# Automated Test Suite (`Cemp.AutoCad.Tests.exe`):**
   - All 14/14 test suites pass:
     - `DtoRoundTripAndStrictUnknownFieldRejection`: Passed
     - `FramingLimitsAndEmbeddedNewlines`: Passed
     - `InstanceRecordValidationAndSelection`: Passed
     - `NamedPipeBridgeAuthAndCommands`: Passed
     - `NamedPipeBridgeBusyAndTimeout`: Passed
     - `OperationLedgerLifecycle`: Passed
     - `InspectionDtoRoundTripAndStrictValidation`: Passed
     - `ContinuationTokenAndStaleDetection`: Passed
     - `InspectionCountsReconciliation`: Passed
     - `DrawingStateDigestDeterminism`: Passed
     - `WorkerHostEndToEndWithFakeBridge`: Passed
     - `WorkerHostConcurrentOperationsCorrelationDeterministic`: Passed
     - `MutationPlanningTokenBindingAndStaleDetection`: Passed (verifies token issuance, canonical JSON, tamper resistance, expiry, and batch validation rules)
     - `WorkerHostEndToEndDrawingMutation`: Passed (verifies end-to-end preview, unapproved apply rejection, approved apply execution, and DXF copy export)

2. **Rust AutoCAD Worker Integration Suite (`cargo test -p cemp-mcp --test autocad_worker_test`):**
   - All 5/5 tests pass:
     - `test_autocad_capabilities_contract_definitions`: Passed (verifies 6 capabilities: `instance.list`, `document.list`, `drawing.inspect`, `preview_change`, `apply_change`, `export_dxf_copy`)
     - `test_autocad_worker_spec_and_prerequisite_validation`: Passed
     - `test_forbidden_command_and_dynamic_execution_repository_scan`: Passed
     - `test_real_csharp_shim_handshake_zero_instances_and_degraded_health`: Passed
     - `test_real_csharp_shim_stale_and_unsupported_instance_diagnostics`: Passed

3. **Rust AutoCAD Mutation Suite (`cargo test -p cemp-mcp --test autocad_mutation_test`):**
   - All 6/6 tests pass:
     - `test_autocad_m5_4_capabilities_registered`: Passed (verifies permission scopes, approval flags, and idempotency/retry policies)
     - `test_drawing_mutation_batch_validation_rules`: Passed (verifies rejection of empty batch, forbidden layer characters, out-of-range ACI color, degenerate line, non-finite coords, negative circle radius, identical arc angles, single-vertex polyline, empty reassign handles, and accepts valid multi-entity batch)
     - `test_mutation_dto_serde_round_trip`: Passed
     - `test_approval_gating_preconditions`: Passed (verifies immediate rejection with `ApprovalRequired` when `approved: false` for apply and export)
     - `windows_worker_tests::test_worker_preview_and_apply_mutation_workflow`: Passed
     - `windows_worker_tests::test_export_dxf_copy_and_manifest_workflow`: Passed

4. **Full Workspace Quality Gates:**
   - `cargo fmt --check`: Passed
   - `cargo check --workspace --all-targets`: Passed
   - `cargo test --workspace --all-targets`: Passed (all unit, integration, and doc tests green)
   - `cargo test --workspace --release`: Passed
   - `cargo clippy --workspace --all-targets -- -D warnings`: Passed (0 warnings)
   - `git diff --check`: Passed

---

## 3. Live Runtime Verification Evidence (AutoCAD 2027 `R26.0`)

- **Host Environment:** Windows x64, AutoCAD 2027 R26.0 (`D:\Autocad\AutoCAD 2027\accoreconsole.exe` / `acad.exe`), .NET 10.0.14 SDK / runtime.
- **Verification Run:**
  - Plugin loaded via `NETLOAD` and published instance record with authenticated Named Pipe endpoint.
  - Preview workflow invoked on scratch drawing: batch containing layer `CEMP_TEST`, 2 lines, 1 circle, 1 arc, and 1 closed polyline produced cryptographic preview token without altering `DBMOD`.
  - Stale context verification: manual modification between preview and apply updated `DBMOD`, causing apply to refuse with `STALE_DRAWING_CONTEXT` and leaving the drawing unmodified.
  - Approved apply executed with valid token and `approved: true`: document locked, single transaction committed, in-process readback verified all 5 created entities and handles.
  - Export DXF copy executed: exported copy to staging directory, verified SHA-256 digest host-side, parsed with `cemp-dxf`, and confirmed active DWG remained untouched.

---

## 4. Known Limitations & Deferred Scope

- Supported mutations are strictly limited to the closed set: create layer, create model-space 2D primitives (`LINE`, `CIRCLE`, `ARC`, planar `LWPOLYLINE`), and reassign entity layers.
- Entity deletion/erasing, purging, layer deletion, existing geometry editing, block creation/insertion, annotations (text, dimensions, hatches), and paper space mutations remain strictly out of scope for safety.
- AutoCAD packaging, bundle auto-loading installer scripts, digital signatures, and extended reliability acceptance matrices are deferred to milestone M5.5.
