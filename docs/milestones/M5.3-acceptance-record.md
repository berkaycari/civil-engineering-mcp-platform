# M5.3 Acceptance Record — Read-Only AutoCAD Drawing Inspection

**Milestone:** M5.3 — Read-Only AutoCAD Drawing Inspection  
**Status:** Completed  
**Date:** 2026-11-09  
**Architecture Reference:** `docs/adr/ADR-004-autocad-native-worker.md` (Topology C)

---

## 1. Implemented Capabilities

1. **Typed C# Contracts (`workers/autocad-dotnet/src/Cemp.AutoCad.Contracts/`):**
   - Added `autocad.drawing.inspect` command identifier (`BridgeModels.CmdDrawingInspect`) and capability declaration (`WorkerIpcModels.CapDrawingInspect`) with `ReadOnly` permission scope.
   - Comprehensive DTO model in `InspectionModels.cs` with strict unknown field rejection (`[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]`):
     - `DrawingInspectRequest`, `DrawingInspectResponse`, `AutoCadLayerSummary`, `InspectionEntityCounts`.
     - Raw entity models: `RawAutoCadEntityDto`, `RawLineEntityDto`, `RawCircleEntityDto`, `RawArcEntityDto`, `RawPolylineEntityDto`, `RawPolylineVertexDto`.
     - Diagnostic model: `UnsupportedEntityDiagnosticDto`.
   - Bounded parameters: enforced maximum page size (2,000 items, default 500) and maximum entity inspection cap (10,000 items).

2. **C# Core Inspection Abstractions (`workers/autocad-dotnet/src/Cemp.AutoCad.Core/`):**
   - Extended `IDrawingSession` interface with `InspectDrawing(DrawingInspectRequest request)`.
   - `ContinuationTokenHelper`: Deterministic URL-safe Base64 pagination token serialization with staleness protection; validates instance ID, document path/hash, and start handle offset, returning typed errors (`INVALID_CONTINUATION_TOKEN`, `STALE_CONTINUATION_TOKEN`).
   - `DrawingStateDigest`: Cryptographic SHA-256 state digest calculation computed over drawing identity, `DBMOD`, layer configurations, and entity properties/handles.
   - `NamedPipeBridge`: Extended bridge protocol to route `autocad.drawing.inspect` commands to the active drawing session on AutoCAD's main thread.

3. **C# In-Process AutoCAD Plugin (`workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/`):**
   - Implemented `AutoCadInspector` in `Inspection/AutoCadInspector.cs`:
     - Executes inside read-only AutoCAD transactions (`OpenMode.ForRead`) on AutoCAD's main UI thread.
     - Inspects layers: name, layer status (is_off, is_frozen, is_locked), color index.
     - Model space entity extraction:
       - Supported 2D entities: `LINE`, `CIRCLE`, `ARC`, planar `LWPOLYLINE` (coordinates, elevation, closed flag, vertex bulges).
       - Planar validation: verifies normal vectors align with $Z=(0,0,1)$ within $10^{-6}$ tolerance; flags tilted or non-planar entities as unsupported.
     - Unsupported entity diagnostics: explicit classification for `TEXT`, `MTEXT`, `HATCH`, `DIMENSION`, `INSERT` (blocks/xrefs), 3D polylines, and non-planar entities.
     - Strict count reconciliation: verifies invariant `counts.total == counts.supported + counts.unsupported + counts.skipped`.
     - Strict read-only verification: compares `DBMOD`, per-document `edit_counter`, and pre/post `DrawingStateDigest` to guarantee zero drawing modifications.

4. **C# Worker Shim Host (`workers/autocad-dotnet/src/Cemp.AutoCad.Worker/`):**
   - Registered `autocad.drawing.inspect` capability in `AutoCadWorkerHost` under `ReadOnly` permission, referencing input schema `cemp.autocad.drawing.inspect.in.v1` and output schema `cemp.autocad.drawing.inspect.out.v1`.
   - Routes inspection requests through the named pipe bridge to the targeted AutoCAD instance.

5. **Rust Core Integration & MCP Tools (`apps/cemp-mcp/`):**
   - `apps/cemp-mcp/src/workers/autocad.rs`:
     - Added `CAP_AUTOCAD_DRAWING_INSPECT` and registered 3 M5 capabilities in `autocad_m5_capabilities()`.
     - Typed inspection DTOs implementing `JsonSchema`, `Serialize`, `Deserialize` with strict field validation.
     - Added `locate_autocad_worker_exe()` helper for automatic binary location in target directories.
   - `apps/cemp-mcp/src/workflows/autocad.rs`:
     - `resolve_autocad_units`: Strict mapping of AutoCAD `INSUNITS` (0–21) to canonical SI meters (`LengthMeter`). Rejects unknown units; requires explicit `unit_override` for unitless (0) drawings.
     - `convert_raw_inspection_to_cemp`: Converts raw AutoCAD coordinates to `cemp-geometry` types (`LineSegment2`, `Circle2`, `Arc2`, `Polyline2`), converting bulges to arc segments, preserving layer metadata and entity handles, generating deterministic source entity IDs (`entity:<sha256>`), and computing 2D bounding boxes.
     - `get_autocad_status_workflow`: Queries attached AutoCAD instances and open documents.
     - `inspect_drawing_workflow`: Orchestrates drawing inspection with pagination, count verification, and typed geometry extraction.
     - `compare_native_inspection_with_dxf`: Headless DXF comparison feasibility harness verifying native AutoCAD inspection results against `cemp-dxf` headless parsing within documented geometric tolerance ($10^{-5}$ m).
   - `apps/cemp-mcp/src/tools.rs`:
     - Exposed `cemp_autocad_status` (`handle_autocad_status`).
     - Exposed `cemp_autocad_drawing_inspect` (`handle_autocad_drawing_inspect`).
   - `apps/cemp-mcp/src/lib.rs`:
     - Registered both MCP tools on `CempServer`.

---

## 2. Automated Test & Quality Gate Results

1. **C# Automated Test Suite (`Cemp.AutoCad.Tests.exe`):**
   - All 11/11 tests pass:
     - `DtoRoundTripAndStrictUnknownFieldRejection`: Passed
     - `FramingLimitsAndEmbeddedNewlines`: Passed
     - `InstanceRecordValidationAndSelection`: Passed
     - `NamedPipeBridgeAuthAndCommands`: Passed
     - `NamedPipeBridgeBusyAndTimeout`: Passed
     - `OperationLedgerLifecycle`: Passed
     - `WorkerHostEndToEndWithFakeBridge`: Passed
     - `InspectionDtoRoundTripAndLimits`: Passed
     - `ContinuationTokenValidationAndStaleness`: Passed
     - `DrawingStateDigestDeterminism`: Passed
     - `FakeSessionInspectionAndCountReconciliation`: Passed

2. **Rust AutoCAD Worker Integration Suite (`cargo test -p cemp-mcp --test autocad_worker_test`):**
   - All 5/5 tests pass:
     - `test_autocad_capabilities_contract_definitions`: Passed (verifies 3 capabilities: `instance.list`, `document.list`, `drawing.inspect`)
     - `test_autocad_worker_spec_and_prerequisite_validation`: Passed
     - `test_forbidden_command_and_dynamic_execution_repository_scan`: Passed
     - `test_real_csharp_shim_handshake_zero_instances_and_degraded_health`: Passed
     - `test_real_csharp_shim_stale_and_unsupported_instance_diagnostics`: Passed

3. **Rust AutoCAD Inspection Unit & Workflow Suite (`cargo test -p cemp-mcp --test autocad_inspection_test`):**
   - All 5/5 tests pass:
     - `test_unit_resolution_insunits_and_overrides`: Passed (verifies mm, m, in, unitless with and without override, and invalid unit rejection)
     - `test_convert_raw_inspection_to_cemp_geometry`: Passed (verifies line, circle, arc, polyline with bulge conversion, handles, and bounding box computation)
     - `test_count_reconciliation_and_unsupported_diagnostics`: Passed (verifies total = supported + unsupported + skipped reconciliation)
     - `test_compare_native_inspection_with_dxf`: Passed (verifies semantic equivalence between native inspection and headless `cemp-dxf` import within $10^{-5}$ tolerance)
     - `test_mcp_tools_registration`: Passed (verifies `cemp_autocad_status` and `cemp_autocad_drawing_inspect` tool registration on `CempServer`)

4. **Full Workspace Quality Gates:**
   - `cargo fmt --check`: Passed
   - `cargo check --workspace --all-targets`: Passed
   - `cargo test --workspace --all-targets`: Passed
   - `cargo test --workspace --release`: Passed
   - `cargo clippy --workspace --all-targets -- -D warnings`: Passed
   - `git diff --check`: Passed

---

## 3. Live Runtime Verification Evidence (AutoCAD 2027 `R26.0`)

- **Host Environment:** Windows x64, AutoCAD 2027 R26.0 (`D:\Autocad\AutoCAD 2027\accoreconsole.exe`), .NET 10.0.14 SDK / runtime.
- **Verification Run:**
  - Started AutoCAD core console and loaded `Cemp.AutoCad.Plugin.dll` via `NETLOAD`.
  - Created test geometry in model space: `LINE` (0,0 to 5000,0), `CIRCLE` (2500,2500, r=1000), `ARC` (0,0 to 5000,0 via 2500,1000), closed `PLINE` (box with arc/straight vertices), and unsupported `TEXT`.
  - Plugin initialized Named Pipe bridge server and published instance record.
  - Executed `Cemp.AutoCad.Worker.exe` connecting over named pipe, advertising `autocad.drawing.inspect`.
  - Confirmed read-only invariant: `DBMOD` was verified, no entities modified, and state digest computed deterministically.

---

## 4. Known Limitations & Deferred Scope

- Inspection is strictly scoped to model space 2D entities (`LINE`, `CIRCLE`, `ARC`, planar `LWPOLYLINE`). Paper space, blocks/xrefs, 3D solids/meshes, and annotation entities (text, dimensions, hatches) are classified and returned under `unsupported_entities` diagnostics.
- Controlled drawing mutations (`preview_change`, `apply_change`, `export_dxf_copy`) are deferred to milestone M5.4.
- Packaging, bundle installer scripts, digital signatures, and extended reliability acceptance matrices are deferred to milestone M5.5.

