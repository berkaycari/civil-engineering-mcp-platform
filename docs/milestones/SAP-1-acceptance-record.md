# Milestone SAP-1 Acceptance Record — Live OAPI Connectivity, Persistent STA Session & Ownership Proof

- **Milestone:** `SAP-1` (from [sap2000-integration-roadmap.md](../architecture/sap2000-integration-roadmap.md))
- **Status:** `IMPLEMENTED_AND_VERIFIED`
- **Date:** 2026-11-22
- **Branch:** `main`
- **Parent Commit:** `3b3a0b7e4f149c781053449e03179d69ca18f564` (`SAP-0`)

---

## 1. Scope & Implemented Deliverables

1. **Dedicated Persistent STA Dispatcher (`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/StaDispatcher.cs`):**
   - Single dedicated background `Thread` configured with `ApartmentState.STA` and `CultureInfo.InvariantCulture`.
   - `BlockingCollection<WorkItem>` FIFO execution queue with `AssertOnStaThread()` affinity verification and clean `Dispose()` draining/joining.
   - All COM creation, OAPI invocation, and RCW cleanup execute on this single STA thread.

2. **Centralized Version & Compatibility Policy (`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000CompatibilityPolicy.cs`):**
   - Verified product prefix `26.2.`, minimum OAPI version `2.006`, Windows 64-bit OS/process enforcement, `Remote API` disabled note for SAP2000 v26+, and `CultureInfo.InvariantCulture` policy.

3. **Runtime `SAP2000v1.dll` Loader (`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000AssemblyLoader.cs`):**
   - Resolves `SAP2000.exe` and `SAP2000v1.dll` dynamically from environment overrides, running process modules, registry (`App Paths` / `CLSID` / `LocalServer32`), or standard installation directories without hardcoding a single path.
   - Loads `SAP2000v1.dll` (`2.6.0.0`) via an isolated `AssemblyLoadContext` (`Sap2000ApiAssemblyLoadContext`) and provides strongly-bound reflection helpers (`InvokeMethod`, `InvokeIntReturn`, `SafeFinalReleaseComObject`).

4. **Session Ownership Guard & Live OAPI Session (`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000Session.cs`):**
   - Explicit `Sap2000SessionOwnership` enum (`None`, `AttachedUserOwned`, `CempLaunchedOwned`) and `Sap2000OwnershipGuard.ShouldCallApplicationExit(ownership)` ensuring `AttachedUserOwned` sessions never call `ApplicationExit()`.
   - Live `ProbeHealth` (`cemp_sap2000_health`): verifies `SAP2000.exe` file version, `SAP2000v1.dll` loadability, `cHelper.GetOAPIVersionNumber()`, compatibility evaluation, running process count, and optional read-only `GetObject` / `GetObjectProcess` attachment.
   - Live `InspectModel` (`cemp_sap2000_model_inspect`): launches an isolated hidden `CempLaunchedOwned` instance via `cHelper.CreateObject(exePath)` -> `ApplicationStart(units, Visible=false)` -> `File.OpenFile(modelPath)` -> `SetPresentUnits(units)` -> `GetProgramInfo` (trimmed) -> `PointObj.Count()` / `FrameObj.Count("")` / `AreaObj.Count()` -> `GetModelIsLocked()` -> `GetPresentCoordSystem()`, releasing `cSapModel` and `cOAPI` RCWs and calling `ApplicationExit(false)` inside `finally`.

5. **Async Single-Flight IPC & Truthful Cancellation (`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000WorkerEngine.cs`, `workers/sap2000-dotnet/src/Cemp.Sap2000.Worker/Program.cs`):**
   - Dispatches `operation_request` asynchronously on `Task.Run` protected by `_singleFlightGate` and `_outputLock`, allowing concurrent `operation_status_query` and `cancel_request` handling while an OAPI call is executing.
   - Emits truthful `cancellation_ack` with `external_side_effects_possible: true` when cancelling an active non-cancelable COM operation.
   - Disposes `StaComSap2000Session` cleanly on worker shutdown.

6. **Contracts, Rust Workflows, MCP Catalog & Tests:**
   - `workers/sap2000-dotnet/src/Cemp.Sap2000.Contracts/Sap2000Contracts.cs`
   - `apps/cemp-mcp/src/workflows/sap2000.rs`
   - `apps/cemp-mcp/src/catalog.rs` (`cemp_sap2000_health`, `cemp_sap2000_model_inspect` promoted to `WorkflowVerified`)
   - `workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Program.cs`
   - `apps/cemp-mcp/tests/sap2000_contract_test.rs`

---

## 2. Verification & Runtime Evidence

### Automated Workspace Gates
- `cargo fmt --check`: Passed (after formatting `workflows/sap2000.rs` and `sap2000_contract_test.rs`).
- `cargo check --workspace --all-targets`: Passed (`0` errors).
- `cargo clippy --workspace --all-targets -- -D warnings`: Passed (`0` warnings).
- `cargo test --workspace --all-targets`: Passed across all workspace crates and doc-tests.
- `cargo test --workspace --release --target-dir target/release-verify`: Passed (isolated `--target-dir` used because `target/release/cemp-mcp.exe` is held by the active `cemp-yildirim-tower` MCP host).
- `dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release`: Passed (`0` warnings, `0` errors).
- `dotnet run --project workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Cemp.Sap2000.Tests.csproj -c Release`: Passed (`Cemp.Sap2000.Tests: all 9 tests passed.`).
- `git diff --check`: Passed (clean).

### Live OAPI Smoke Test (`sap1_live_oapi_health_and_isolated_sdb_metadata_smoke`)
Executed against the local SAP2000 installation (`D:\SAP2000.exe`) with an isolated scratch copy of `D:\Verification\Analysis Examples\Example 1-001.sdb`:
- **Health Probe (`cemp_sap2000_health`):**
  - `sap2000_installed: true`
  - `sap2000_exe_path: "D:\\SAP2000.exe"`
  - `sap2000_version: "26.2.0.3006"`
  - `oapi_version: 2.006`
  - `compatibility_status: "VERIFIED"`
  - `running_process_count: 1`
  - `session_ownership: "None"`
- **Isolated Model Inspection (`cemp_sap2000_model_inspect`):**
  - `program_name: "SAP2000"`
  - `program_version: "26.2.0"`
  - `program_level: "Ultimate"`
  - `oapi_version: 2.006`
  - `session_ownership: "CempLaunchedOwned"`
  - `database_eunits_code: 3` (`kip_in_F`)
  - `present_eunits_code: 6` (`kN_m_C`)
  - `sap2000_eunits_code: 6`
  - `joint_count: 4`, `frame_count: 0`, `area_count: 0`
  - `is_locked: false`, `coord_system: "GLOBAL"`
  - `is_mock_data: false`, `verification_level: "ApiSuccess"`
- **Process Safety:** The user's pre-existing `SAP2000.exe` (`PID 29480`) remained untouched and zero extra `SAP2000.exe` processes remained after `ApplicationExit(false)`.

---

## 3. Known Limitations & Notes for Downstream Milestones

- A pre-existing `SAP2000.exe` process running without a registered COM Running Object Table (ROT) entry (e.g., `PID 29480` with `MainWindowTitle=""`) returns `null` from `cHelper.GetObject` / `GetObjectProcess`; `ProbeHealth` reports this accurately and falls back cleanly without failing health discovery.
- `File.OpenFile` resets present units to the `.sdb` file's saved `DatabaseUnits`, so `SetPresentUnits` is invoked after `File.OpenFile` on `CempLaunchedOwned` sessions.
- `cemp_sap2000_analysis_run` and `cemp_sap2000_results_extract` remain gated/blocked until `SAP-2` through `SAP-4`.
