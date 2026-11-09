# M5.2 Acceptance Record — AutoCAD Plugin Bootstrap and Worker Bridge

**Milestone:** M5.2 — AutoCAD Plugin Bootstrap & Worker Bridge  
**Status:** Completed  
**Date:** 2026-11-09  
**Architecture Reference:** `docs/adr/ADR-004-autocad-native-worker.md` (Topology C)

---

## 1. Implemented Capabilities

1. **Five-Project .NET 10 Solution (`workers/autocad-dotnet/Cemp.AutoCad.sln`):**
   - `Cemp.AutoCad.Contracts` (`net10.0`, zero Autodesk references):
     - Typed `cemp.worker.ipc` v1.0 protocol envelopes (`WorkerMessageEnvelopeDto`, `HostHandshakePayload`, `WorkerHelloPayload`, `HostHandshakeResponsePayload`, `HealthQueryPayload`, `HealthResponsePayload`, `VersionedOperationRequestDto`, `VersionedOperationResponseDto`, `OperationProgressPayload`, `CancellationRequestPayload`, `CancellationAckPayload`, `OperationStatusQueryPayload`, `OperationStatusResponsePayload`, `ShutdownRequestPayload`, `ShutdownAckPayload`) with `[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]`.
     - Typed Named Pipe bridge contracts (`AutoCadInstanceRecord`, `InstanceListRequest`, `InstanceListResponse`, `DocumentListRequest`, `DocumentListResponse`, `AutoCadDocumentSummary`, `BridgeHandshakeRequest`, `BridgeHandshakeResponse`, `BridgeCommandRequest`, `BridgeCommandResponse`).
     - Bounded single-line UTF-8 JSON Lines framing (`JsonFraming`).
   - `Cemp.AutoCad.Core` (`net10.0`, zero Autodesk references):
     - `IDrawingSession` and `IMainThreadDispatcher` abstractions decoupling transport from AutoCAD managed assemblies.
     - `InstanceDiscovery`: atomic per-instance record creation/cleanup in `%LOCALAPPDATA%\cemp\autocad\instances` (or `CEMP_AUTOCAD_INSTANCE_DIR`), live PID + UTC start-time verification (`STALE_PID_REUSED`), Win32 `QueryFullProcessImageNameW` executable pinning (`acad.exe` / `accoreconsole.exe`), rejection of AutoCAD LT (`UNSUPPORTED_HOST_PRODUCT`) and unverified release series (`UNSUPPORTED_HOST_VERSION`), and deterministic instance selection (`NO_AUTOCAD_INSTANCE`, `AMBIGUOUS_INSTANCE`, `INSTANCE_NOT_FOUND`).
     - `OperationLedger`: bounded in-memory operation status and cancellation ledger by `operation_id`.
     - `NamedPipeBridgeServer` and `NamedPipeBridgeClient`: `PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly`, max 1 client instance, Win32 `GetNamedPipeClientProcessId` / `GetNamedPipeServerProcessId` verification, 32-byte constant-time `CryptographicOperations.FixedTimeEquals` handshake nonce check, bounded frame reading, and main-thread dispatch.
   - `Cemp.AutoCad.Worker` (`net10.0` Exe, zero Autodesk references):
     - M4 stdio worker shim (`cemp-autocad`) implementing handshake, health queries (`Degraded` when 0 instances are attached; `Healthy` when 1+ reachable instances are attached), `autocad.instance.list`, `autocad.document.list`, concurrent cancellation handling, operation status queries, and graceful shutdown.
   - `Cemp.AutoCad.Plugin` (`net10.0-windows`):
     - In-process AutoCAD 2027 (`R26.0`) plugin (`IExtensionApplication`) starting `NamedPipeBridgeServer`, publishing the instance record on `Initialize()`, and cleaning up both on `Terminate()`.
     - `MainThreadDispatcher` dispatching bridge callbacks onto AutoCAD's main thread (`MainThreadId = 2`) via `Application.Idle` and `System.Threading.SynchronizationContext`, with immediate `HOST_BUSY` refusal if a modal dialog (`(CMDACTIVE & 8) != 0`) or interactive command (`CommandInProgress`) is active.
     - `AutoCadDrawingSession` enumerating open documents via `Application.DocumentManager` (`OpenMode.ForRead` only) and tracking per-document `Database` edit counters (`ObjectAppended`, `ObjectModified`, `ObjectErased`).
   - `bundle/CEMP.AutoCad.bundle/PackageContents.xml`:
     - AutoCAD ApplicationPlugin bundle manifest bounded to `Platform="AutoCAD"`, `SeriesMin="R25.0"`, `SeriesMax="R26.0"`.
2. **Rust Host Integration (`apps/cemp-mcp/src/workers/autocad.rs`):**
   - `AutoCadPrerequisiteChecker` (`RuntimePrerequisiteChecker`), `build_autocad_worker_spec`, `register_autocad_worker`, and typed Rust DTOs (`AutoCadInstanceRecord`, `InstanceListRequest`, `InstanceListResponse`, `DocumentListRequest`, `DocumentListResponse`).
   - Automated repository scan test verifying that no forbidden command-execution or dynamic-execution APIs (`SendStringToExecute`, `SendCommand`, `PostCommand`, `ExecuteCommand`, `acedCommand`, `acedCmd`, `InvokeLisp`, `Process.Start`) exist in `workers/autocad-dotnet/src`.
3. **CI Integration (`.github/workflows/rust-ci.yml`):**
   - Added `.NET 10` setup and `Cemp.AutoCad.sln` build + `Cemp.AutoCad.Tests.exe` execution on `windows-latest` prior to `cargo test --workspace --all-targets`.

---

## 2. Live Runtime Verification Evidence (AutoCAD 2027 `R26.0`)

Executed live end-to-end verification across three separate OS processes:
- AutoCAD 2027 (`D:\Autocad\AutoCAD 2027\accoreconsole.exe`, PID `29460`, `SECURELOAD = 1`) loading `Cemp.AutoCad.Plugin.dll`.
- `Cemp.AutoCad.Worker.exe` (`net10.0` stdio worker shim) connecting over `\\.\pipe\cemp-acad-70a8c121fb76438fb808f97d93415125`.
- Observed results:
  - `worker_hello` reported `"health": { "state": "healthy", "detail": "Attached to 1 reachable AutoCAD instance(s)." }`.
  - `autocad.instance.list` returned `instance_id: "acad-29460-3c85c685b79d"`, `pid: 29460`, `product_name: "AutoCAD 2027"`, `product_series: "R26.0"`, `hosted_runtime: ".NET 10.0.14"`, `bridge_reachable: true`.
  - `autocad.document.list` returned `active_document_id: "doc-b6faecd4-f740-11d2-b38d-0060b0b3b2e6"`, `dbmod: 0`, `edit_counter: 0`, `verification_level: "ContractVerified"`.
  - `CEMP_AUTOCAD_BRIDGE_STATUS` inside AutoCAD recorded `TotalConnectionsAccepted = 3`, `TotalUnauthorizedRejections = 0`, `TotalCommandsExecuted = 3`, `LastStatus = "succeeded"`.
  - On `_QUIT`, `Terminate()` removed the instance record (`REMAINING_RECORDS_AFTER_TERMINATE = 0`).

---

## 3. Automated Test & Quality Gate Results

- **C# Test Suite (`Cemp.AutoCad.Tests.exe`):** 7/7 suites passed (`DtoRoundTripAndStrictUnknownFieldRejection`, `FramingLimitsAndEmbeddedNewlines`, `InstanceRecordValidationAndSelection`, `NamedPipeBridgeAuthAndCommands`, `NamedPipeBridgeBusyAndTimeout`, `OperationLedgerLifecycle`, `WorkerHostEndToEndWithFakeBridge`).
- **Rust Integration Suite (`cargo test -p cemp-mcp --test autocad_worker_test`):** 5/5 tests passed (`test_autocad_capabilities_contract_definitions`, `test_autocad_worker_spec_and_prerequisite_validation`, `test_forbidden_command_and_dynamic_execution_repository_scan`, `test_real_csharp_shim_handshake_zero_instances_and_degraded_health`, `test_real_csharp_shim_stale_and_unsupported_instance_diagnostics`).
- **Full Rust Workspace Quality Gate:**
  - `cargo fmt --check`: Passed
  - `cargo check --workspace --all-targets`: Passed
  - `cargo test --workspace --all-targets`: Passed
  - `cargo test --workspace --release`: Passed
  - `cargo clippy --workspace --all-targets -- -D warnings`: Passed
  - `git diff --check`: Passed

---

## 4. Known Limitations & Deferred Scope

- M5.2 intentionally exposes only instance and document status (`autocad.instance.list`, `autocad.document.list`).
- Read-only entity/layer/unit inspection (`autocad.drawing.inspect`) is deferred to M5.3.
- Controlled drawing mutations (`preview_change`, `apply_change`, `export_dxf_copy`) are deferred to M5.4.
- Final bundle installation scripts, signing workflow, and reliability acceptance matrix are deferred to M5.5.
