# M5.1 Acceptance Record — AutoCAD SDK Compatibility & Integration Spike

**Date:** 2026-11-09  
**Status:** Completed  
**Milestone:** M5.1  
**Target Branch:** `main`  
**Related Documents:** [ADR-004](../adr/ADR-004-autocad-native-worker.md), [AutoCAD Compatibility Matrix](../architecture/autocad-compatibility-matrix.md), [Autodesk MCP Evaluation](../research/AUTOCAD-MCP-EVALUATION.md)

---

## 1. Milestone Objective & Scope

Milestone M5.1 verifies the technical feasibility of CEMP's Topology C in-process AutoCAD .NET plugin architecture against the installed local AutoCAD 2027 (`R26.0`) and `.NET 10.0.403` SDK toolchain before implementing the production M5.2–M5.5 worker bridge and domain capabilities.

---

## 2. Implemented Deliverables

- **Isolated Spike Plugin (`workers/autocad-dotnet/spike/Cemp.AutoCad.Spike/`):**
  - `Cemp.AutoCad.Spike.csproj`: Targets `net10.0-windows`, references `acdbmgd.dll` and `accoremgd.dll` from `$(CEMP_ACAD_REF_DIR)` (resolved to `D:\Autocad\AutoCAD 2027`) with `<Private>false</Private>`, `<CopyLocalLockFileAssemblies>false</CopyLocalLockFileAssemblies>`, and `<TreatWarningsAsErrors>true</TreatWarningsAsErrors>`.
  - `SpikePlugin.cs`: Implements `IExtensionApplication` (`SpikeExtensionApplication`) and registers `[CommandMethod("CEMP_SPIKE_PROBE", CommandFlags.Modal | CommandFlags.NoHistory)]` (`SpikeCommands`).
  - Captures deterministic JSON diagnostic reports (`cemp-m5-1-spike-init.json`, `cemp-m5-1-spike-probe.json`, `cemp-m5-1-spike-terminate.json`) and exports a live database DXF snapshot (`cemp-m5-1-spike-probe.dxf`).
- **Spike Bundle Manifest (`workers/autocad-dotnet/spike/bundle/CEMP.AutoCad.Spike.bundle/PackageContents.xml`):**
  - Validates the Autodesk ApplicationPlugin `.bundle` structure for series `R25.0`–`R26.0`.
- **Compatibility Matrix (`docs/architecture/autocad-compatibility-matrix.md`):**
  - Documents verified `.NET 10.0` target framework requirements, managed assembly versions, `SECURELOAD` / `TRUSTEDPATHS` behavior, main-thread synchronization findings, and `DBMOD` invariants.

---

## 3. Live Runtime Verification Evidence (AutoCAD 2027 / `R26.0`)

The compiled `Cemp.AutoCad.Spike.dll` assembly was loaded and executed inside both the full AutoCAD 2027 desktop process (`acad.exe`) and the AutoCAD 2027 Core Engine (`accoreconsole.exe`):

| Verification Attribute | Observed in `acad.exe` (GUI) | Observed in `accoreconsole.exe` |
|---|---|---|
| **Process Path** | `D:\Autocad\AutoCAD 2027\acad.exe` | `D:\Autocad\AutoCAD 2027\accoreconsole.exe` |
| **Process ID (PID)** | `24132` | `3652` / `12948` |
| **AutoCAD Version (`Application.Version`)** | `26.0.0.0` (`ACADVER = "26.0s (LMS Tech)"`) | `26.0.0.0` (`ACADVER = "26.0"`) |
| **Hosted .NET Runtime** | `.NET 10.0.14` (`Environment.Version = 10.0.14`) | `.NET 10.0.14` (`Environment.Version = 10.0.14`) |
| **Plugin TargetFramework** | `.NETCoreApp,Version=v10.0` | `.NETCoreApp,Version=v10.0` |
| **Loaded Managed Assemblies** | `Acdbmgd` (`26.0.60.0.0`), `accoremgd` (`26.0.60.0.0`), `Acmgd` (`26.0.60.0.0`) | `Acdbmgd` (`26.0.60.0.0`), `accoremgd` (`26.0.60.0.0`) |
| **Main Thread ID** | `2` | `2` |
| **Background Caller Thread ID** | `11` (`ThreadIdentityVerified = true`) | `6` (`ThreadIdentityVerified = true`) |
| **Default `SECURELOAD`** | `1` | `1` |
| **Transaction Rollback Proof** | Appended `Circle` rolled back via `tr.Abort()`: `ModelSpaceEntityCountBefore = 3`, `ModelSpaceEntityCountAfterAbortedTx = 3` | Appended `Circle` rolled back via `tr.Abort()`: `ModelSpaceEntityCountBefore = 3`, `ModelSpaceEntityCountAfterAbortedTx = 3` |
| **Database Edit Events** | `ObjectAppended`, `ObjectModified`, `ObjectErased` fired (`245` events observed during probe) | `ObjectAppended`, `ObjectModified`, `ObjectErased` fired (`3` events on single entity append+abort, `245` during probe) |
| **`Database.DxfOut` Probe** | Succeeded (`81,320` bytes, `DwgVersion.AC1027` ASCII DXF with `LWPOLYLINE`, `LINE`, `CIRCLE`) | Succeeded (`81,302` bytes, `DwgVersion.AC1027` ASCII DXF) |
| **Named Pipe & Win32 Auth Probe** | `CurrentUserOnly = true`, `GetNamedPipeServerProcessId = 24132`, `GetNamedPipeClientProcessId = 24132`, `QueryFullProcessImageNameW = D:\Autocad\AutoCAD 2027\acad.exe`, 32-byte nonce verified (`LoopbackAuthVerified = true`) | `CurrentUserOnly = true`, `GetNamedPipeServerProcessId = 3652`, `GetNamedPipeClientProcessId = 3652`, `QueryFullProcessImageNameW = D:\Autocad\AutoCAD 2027\accoreconsole.exe`, 32-byte nonce verified (`LoopbackAuthVerified = true`) |
| **Clean Shutdown (`Terminate`)** | `Status = "CleanShutdown"`, `TerminateThreadId = 2` | `Status = "CleanShutdown"`, `TerminateThreadId = 2` |

---

## 4. ADR-004 Assumption Dispositions (A1–A7)

| ID | Assumption | Disposition | Empirical Evidence & Architectural Resolution |
|---|---|---|---|
| **A1** | Managed plugin loading & `SECURELOAD` behavior | **Confirmed with documented `TRUSTEDPATHS` guidance** | Default `SECURELOAD = 1`. Unsigned plugins in user-writable folders prompt in GUI `acad.exe` or fail in non-interactive console unless the bundle `Contents` folder (with Windows backslashes `\`) is in `TRUSTEDPATHS` or deployed to a signed/trusted Program Files location. CEMP never edits `SECURELOAD` or `TRUSTEDPATHS` automatically; user documentation and diagnostic guidance are provided. |
| **A2** | Main-thread dispatching & `HOST_BUSY` refusal | **Confirmed** | Main thread is `MainThreadId = 2` with `Autodesk.AutoCAD.Runtime.SynchronizationContext`. Background pipe server threads must never block the main thread synchronously (`ConfigureAwait(false)` on background work) and must dispatch AutoCAD API calls to the main thread via `Application.Idle` / `SynchronizationContext`, refusing requests with `HOST_BUSY` when `CMDACTIVE > 0` or `!Application.IsQuiescent`. |
| **A3** | Managed `Database` events & `DBMOD` edit signal | **Confirmed with read-only `OpenMode.ForRead` rule** | `ObjectAppended`, `ObjectModified`, and `ObjectErased` reliably fire on entity edits. Furthermore, opening `ModelSpace` with `OpenMode.ForWrite` sets `DBMOD = 1` even when the transaction is aborted; therefore M5.3 inspection and M5.4 `preview_change` must strictly use `OpenMode.ForRead`. |
| **A4** | Target framework compatibility (`.NET 10`) | **Confirmed** | Local workstation has `.NET SDK 10.0.403` and AutoCAD 2027 (`R26.0`, `26.0.60.0.0`), whose `acdbmgd.dll`, `accoremgd.dll`, and `acmgd.dll` natively target `.NETCoreApp,Version=v10.0` (`net10.0`). `Cemp.AutoCad.Contracts`, `Cemp.AutoCad.Core`, and `Cemp.AutoCad.Worker` target `net10.0`, and `Cemp.AutoCad.Plugin` targets `net10.0-windows`. |
| **A5** | Live `Database.DxfOut` re-import equivalence | **Confirmed** | `db.DxfOut(..., 16, DwgVersion.AC1027)` exported valid ASCII DXF files (`81,320` bytes) containing the exact modelspace `LINE`, `CIRCLE`, and `LWPOLYLINE` entities. |
| **A6** | `WorkerRuntime` acceptance of `Ready` worker with `Degraded` health | **Confirmed** | `WorkerRuntime::start_worker` in `apps/cemp-mcp/src/workers/runtime.rs` accepts `WorkerHello` regardless of whether `descriptor.health` is `Healthy` or `Degraded`, transitioning the worker to `WorkerLifecycleState::Ready`. |
| **A7** | `.NET SDK` installation approval | **Confirmed** | User installed `.NET SDK 10.0.403` (`C:\Program Files\dotnet\sdk\10.0.403`). |

**ADR-004 Status:** Transitioned from `PROPOSED` to **`ACCEPTED`**.

---

## 5. Quality Gate Verification

- **C# Spike Build:** `dotnet build workers/autocad-dotnet/spike/Cemp.AutoCad.Spike/Cemp.AutoCad.Spike.csproj -c Release` — **Passed** (`0 Warnings, 0 Errors`).
- **Live AutoCAD 2027 Execution:** Verified in `D:\Autocad\AutoCAD 2027\acad.exe` and `D:\Autocad\AutoCAD 2027\accoreconsole.exe` — **Passed**.
- **Rust Workspace Check:** `cargo fmt --check`, `cargo check --workspace --all-targets`, `cargo test -p cemp-dxf`, `git diff --check` — **Passed**.
