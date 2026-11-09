# M5.5 Acceptance Record — Packaging, Compatibility & Reliability Acceptance

**Milestone:** M5.5 — Packaging, Compatibility & Reliability Acceptance  
**Status:** Completed  
**Date:** 2026-11-09  
**Architecture Reference:** `docs/adr/ADR-004-autocad-native-worker.md` (Topology C), `docs/architecture/autocad-compatibility-matrix.md`

---

## 1. Implemented Capabilities

1. **AutoCAD Autoloader Bundle Packaging (`workers/autocad-dotnet/bundle/` and `scripts/Publish-CempAutoCadPackage.ps1`):**
   - Packaged according to Autodesk ApplicationPlugins specification:
     - `PackageContents.xml` with Series `R25.0`-`R26.0`, AppVersion `0.1.0`, ProductCode `{7C39D64D-1D9E-464B-AD7E-2D04A95B1027}`.
     - Stages `Cemp.AutoCad.Plugin.dll`, `Cemp.AutoCad.Core.dll`, and `Cemp.AutoCad.Contracts.dll` under `Contents/Win64/`.
     - Strictly enforces exclusion of Autodesk-owned reference assemblies (`acdbmgd.dll`, `accoremgd.dll`, `acmgd.dll`), debug symbols (`.pdb`), and test assemblies.
     - Stages the standalone worker executable and runtime dependencies to `dist/worker/`.
     - Generates `package-manifest.json` containing SHA-256 hashes, file sizes, commit SHA, and metadata for every packaged artifact.
     - Compresses distributable zip archive (`CEMP.AutoCad.bundle.zip`) and generates corresponding SHA-256 checksum file (`CEMP.AutoCad.bundle.zip.sha256`).

2. **Safe Installation & Uninstallation Tooling (`workers/autocad-dotnet/scripts/`):**
   - `Install-CempAutoCad.ps1`:
     - Validates package manifest integrity and SHA-256 file checksums before performing filesystem changes.
     - Detects host `.NET 10` runtime and standard AutoCAD executable installations.
     - Supports `CurrentUser` (`%APPDATA%\Autodesk\ApplicationPlugins`) and `AllUsers` (`%ProgramFiles%\Autodesk\ApplicationPlugins`).
     - Safe non-mutating preview with `-DryRun`.
     - Safe upgrade with `-Force` creates timestamped backups (`CEMP.AutoCad.bundle.bak_<timestamp>`) and preserves unrelated third-party plugins.
   - `Uninstall-CempAutoCad.ps1`:
     - Verifies package ownership against CEMP ProductCode `{7C39D64D-1D9E-464B-AD7E-2D04A95B1027}` before removing files.
     - Preserves user drawings and unrelated plugins; idempotent and dry-run supported (`-DryRun`).
   - `Test-CempAutoCadInstallation.ps1`:
     - Inspects bundle presence, manifest checksums, .NET runtime, AutoCAD processes, and discovery directory.
     - Outputs structured diagnostic summary report.

3. **Preflight Compatibility & Diagnostic Enforcement (`apps/cemp-mcp/`):**
   - Implemented typed `AutocadPreflightDiagnostics` and `PreflightDiagnosticEntry` in `apps/cemp-mcp/src/workflows/autocad.rs`.
   - Populated across 5 core preflight checks:
     - `HOST_OS_ARCH`: Verifies Windows x86_64 host platform; returns `ERR_UNSUPPORTED_PLATFORM` gracefully on macOS/Linux.
     - `DOTNET_RUNTIME`: Probes `DOTNET_ROOT`, standard `.NET` directories, or `dotnet --version`.
     - `AUTOCAD_HOST`: Detects AutoCAD 2027, 2026, 2025 executables in standard installation paths.
     - `WORKER_BINARY`: Locates `Cemp.AutoCad.Worker.exe` across release, debug, and published `dist/worker/` paths.
     - `DISCOVERY_DIRECTORY`: Inspects active AutoCAD instance discovery directory status.
   - Extended `AutocadStatusReport` and `cemp_autocad_status` tool to report comprehensive preflight diagnostics.

4. **Worker & Bridge Lifecycle Reliability Hardening (`workers/autocad-dotnet/`):**
   - **Stale Instance Cleanup:** When an AutoCAD process terminates or is killed without graceful shutdown, `InstanceDiscovery.DiscoverValidRecords(..., cleanupStaleRecords: true)` detects `PROCESS_NOT_RUNNING` and automatically deletes the dead `instance-<pid>-<guid>.json` file from disk while preserving the diagnostic in `SkippedRecords`.
   - **Disconnect During Mutation:** If named pipe communication breaks down, disconnects, or times out during `CapDrawingApplyChange`, the worker classifies the outcome as `State = "uncertain"` and marks `Retryable = false`. The ledger entry is completed as `"uncertain"`. In Rust, `apply_drawing_change_workflow` maps this to `AutocadWorkflowError::UncertainState` and prohibits automatic mutation replay.
   - **Multi-Instance Isolation:** When multiple AutoCAD instances run concurrently, requests without an explicit `instance_id` are refused with `AMBIGUOUS_INSTANCE`. Explicit requests route strictly to the target instance, and `NamedPipeBridgeClient` verifies `GetNamedPipeServerProcessId` matches the instance record PID before exchanging command frames.

---

## 2. Automated Test & Quality Gate Results

1. **C# Automated Test Suite (`Cemp.AutoCad.Tests.exe`):**
   - All 18/18 test suites pass:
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
     - `MutationPlanningTokenBindingAndStaleDetection`: Passed
     - `WorkerHostEndToEndDrawingMutation`: Passed
     - `StaleInstanceCleanupOnProcessExit`: Passed (verifies dead PID detection and automatic file deletion from discovery directory)
     - `MultiInstanceStrictRouting`: Passed (verifies `AMBIGUOUS_INSTANCE` rejection and strict routing by instance ID)
     - `WorkerHostDisconnectClassifiesMutationAsUncertain`: Passed (verifies that pipe disconnect during read-only inspection returns `failed`/retryable, while pipe disconnect during mutation apply returns `uncertain`/non-retryable)
     - `PackageManifestAndChecksumIntegrity`: Passed (verifies all packaged files match manifest SHA-256 hashes)

2. **Rust AutoCAD Reliability Suite (`cargo test -p cemp-mcp --test autocad_reliability_test`):**
   - All 5/5 tests pass:
     - `test_autocad_preflight_diagnostics_structure`: Passed (verifies all 5 preflight checks and platform behavior)
     - `test_autocad_status_workflow_includes_preflight`: Passed (verifies preflight diagnostics inclusion in status report)
     - `test_uncertain_state_error_mapping`: Passed (verifies uncertain state error message and reconciliation requirements)
     - `test_powershell_dryrun_installation_script`: Passed (verifies PowerShell installer dry-run execution)
     - `test_powershell_test_installation_script`: Passed (verifies PowerShell diagnostic test script execution)

3. **Existing Rust AutoCAD Integration Suites:**
   - `cargo test -p cemp-mcp --test autocad_worker_test`: Passed (5/5 tests)
   - `cargo test -p cemp-mcp --test autocad_inspection_test`: Passed (5/5 tests)
   - `cargo test -p cemp-mcp --test autocad_mutation_test`: Passed (6/6 tests)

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
  1. `Publish-CempAutoCadPackage.ps1` executed, staging `dist/CEMP.AutoCad.bundle` with assemblies and `PackageContents.xml`, generating `package-manifest.json`, and creating `CEMP.AutoCad.bundle.zip` (SHA-256: `473ee8c4...`).
  2. `Install-CempAutoCad.ps1 -Force` executed, installing the bundle to `%APPDATA%\Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle`.
  3. `Test-CempAutoCadInstallation.ps1` verified bundle structure, assembly integrity, and SHA-256 manifest hashes.
  4. AutoCAD 2027 Core Engine (`accoreconsole.exe`) loaded the installed bundle assembly `Cemp.AutoCad.Plugin.dll`.
  5. `CEMP_AUTOCAD_BRIDGE_STATUS` executed successfully, reporting active instance ID, named pipe name, and published instance record in `%LOCALAPPDATA%\cemp\autocad\instances\`.
  6. Clean process termination verified: instance record automatically cleaned up on next discovery.
  7. `Uninstall-CempAutoCad.ps1 -DryRun` verified safe removal preview without touching unrelated plugins or user drawings.

---

## 4. Track Completion Summary

With M5.5 complete, the complete AutoCAD track (M5.1–M5.5) is fully implemented, verified, packaged, and accepted:
- **M5.1:** Native .NET 10 plugin foundation, Win32 process authentication, loopback named pipe bridge.
- **M5.2:** Out-of-process C# worker, instance/document discovery, IPC supervision, graceful lifecycle.
- **M5.3:** Read-only drawing inspection, unit resolution, count reconciliation, and geometry conversion.
- **M5.4:** Approval-gated drawing mutations, cryptographic preview tokens, atomic transaction apply with in-process readback, DXF copy export, and manifest registration.
- **M5.5:** Autodesk ApplicationPlugins bundle packaging, installer/uninstaller scripts, preflight diagnostics, disconnect uncertainty classification, stale instance cleanup, and production reliability acceptance.
