# AutoCAD Native Integration Compatibility Matrix

**Last Updated:** 2026-11-09 (M5.1 Live SDK Compatibility Spike)  
**Related Documents:** [ADR-004](../adr/ADR-004-autocad-native-worker.md), [M5.1 Acceptance Record](../milestones/M5.1-acceptance-record.md), [Autodesk MCP Evaluation](../research/AUTOCAD-MCP-EVALUATION.md)

---

## 1. Host Product & Runtime Matrix

| Product & Release | Series | Managed Assemblies (`acdbmgd`, `accoremgd`, `acmgd`) | Hosted .NET Runtime | Target Framework (`TFM`) | Verification Level | Evidence Summary |
|---|---|---|---|---|---|---|
| **AutoCAD 2024 and earlier** | `R24.x` | `24.x` (`.NET Framework 4.8`) | CLR v4 (`net48`) | Unsupported in M5 | `Documented` (1) | Out of scope; binary-incompatible with modern `.NET 8` / `.NET 10`. |
| **AutoCAD 2025 (Base to 2025.1.3)** | `R25.0` | `25.0.116.0.0` (`.NETCoreApp,Version=v8.0`) | `.NET 8.0` (`net8.0`) | `net8.0-windows` | `Discovered` (2) | Static assembly & `acdbmgd.runtimeconfig.json` inspection recorded during pre-M5 research; installation replaced by AutoCAD 2027 before live runtime tests. |
| **AutoCAD 2025.1.4+** | `R25.0` | `25.0.x` (`.NETCoreApp,Version=v10.0`) | `.NET 10.0` (`net10.0`) | `net10.0-windows` | `Documented` (1) | Verified in Autodesk AutoCAD 2025.1.4 Release Notes; not installed locally. |
| **AutoCAD 2026 (Base to 2026.1.1)** | `R25.1` | `25.1.x` (`.NETCoreApp,Version=v8.0`) | `.NET 8.0` (`net8.0`) | `net8.0-windows` | `Documented` (1) | Verified in Autodesk 2026 Compatibility Matrix; not installed locally. |
| **AutoCAD 2026 (Update 2026.1.2+)** | `R25.1` | `25.1.x` (`.NETCoreApp,Version=v10.0`) | `.NET 10.0` (`net10.0`) | `net10.0-windows` | `Documented` (1) | Verified in Autodesk 2026 Compatibility Matrix; not installed locally. |
| **AutoCAD 2027** | `R26.0` | `26.0.60.0.0` (`AssemblyVersion=26.0.0.0`, `.NETCoreApp,Version=v10.0`) | `.NET 10.0.14` (`net10.0`) | `net10.0-windows` | `ContractVerified` (5) / `WorkflowVerified` (6) | **Verified live** in `D:\Autocad\AutoCAD 2027\acad.exe` (PID 24132) and `accoreconsole.exe` (PIDs 3652, 12948). |
| **AutoCAD LT / Verticals (Civil 3D, Mechanical, MEP, etc.)** | All | Product-specific | Product-specific | Refused by version/product guard | `Documented` (1) | Explicitly out of M5 scope; refused with typed `UNSUPPORTED_HOST_PRODUCT` error. |

---

## 2. Verified AutoCAD 2027 (`R26.0`) Managed API & Toolchain Evidence

### 2.1 Installed Toolchain & Host Binaries

- **OS:** Windows x64 (`Windows NT 10.0.26200`)
- **.NET SDK:** `10.0.403` (`C:\Program Files\dotnet\sdk\10.0.403`)
- **Targeting Packs (`C:\Program Files\dotnet\packs`):**
  - `Microsoft.NETCore.App.Ref 10.0.14`
  - `Microsoft.WindowsDesktop.App.Ref 10.0.14`
  - `Microsoft.AspNetCore.App.Ref 10.0.14`
- **AutoCAD Installation Directory:** `D:\Autocad\AutoCAD 2027\`
- **Registry Key (`HKLM\SOFTWARE\Autodesk\AutoCAD\R26.0\ACAD-A101:409`):**
  - `ProductName`: `AutoCAD 2027 - English`
  - `Release`: `26.0.60.0`
  - `ProductId`: `A101`
- **Host Executables Verified Live:**
  - `D:\Autocad\AutoCAD 2027\acad.exe` (`R26.0.60.0.0`, reports `ACADVER = "26.0s (LMS Tech)"`, `Application.Version = 26.0.0.0`)
  - `D:\Autocad\AutoCAD 2027\accoreconsole.exe` (`26.0.60.0.0`, reports `ACADVER = "26.0"`, `Application.Version = 26.0.0.0`)

### 2.2 Managed Reference Assemblies

| Assembly | File Version | Assembly Identity | TargetFrameworkAttribute | Copy Local (`<Private>`) | Role |
|---|---|---|---|---|---|
| `acdbmgd.dll` | `26.0.60.0.0` | `Acdbmgd, Version=26.0.0.0, Culture=neutral, PublicKeyToken=null` | `.NETCoreApp,Version=v10.0` | `false` | Database, transactions, geometric entities (`Line`, `Circle`, `Arc`, `Polyline`), layers, `IExtensionApplication`, `[CommandMethod]`. |
| `accoremgd.dll` | `26.0.60.0.0` | `accoremgd, Version=26.0.0.0, Culture=neutral, PublicKeyToken=null` | `.NETCoreApp,Version=v10.0` | `false` | Core `Application`, `DocumentCollection`, `Document`, `DocumentLock`, `Editor`, `Idle` event. |
| `acmgd.dll` | `26.0.60.0.0` | `Acmgd, Version=26.0.0.0, Culture=neutral, PublicKeyToken=null` | `.NETCoreApp,Version=v10.0` | `false` | Full desktop GUI `Application` extensions (loaded in `acad.exe`; absent in `accoreconsole.exe`). |

> **Important Finding:** Referencing only `acdbmgd.dll` and `accoremgd.dll` (using `Autodesk.AutoCAD.ApplicationServices.Core.Application`) allows the exact same compiled plugin binary to load and execute inside both full GUI `acad.exe` and headless `accoreconsole.exe` without missing-assembly failures.

---

## 3. SECURELOAD, TRUSTEDPATHS, and Bundle Loading Matrix

Live testing on AutoCAD 2027 (`R26.0.60.0.0`, default `SECURELOAD = 1`, default `TRUSTEDPATHS = ""`) established the following empirical behavior:

| Loading Mechanism | Location | `SECURELOAD = 1`, `TRUSTEDPATHS = ""` | `SECURELOAD = 1`, Path in `TRUSTEDPATHS` (Windows `\` paths) | Notes |
|---|---|---|---|---|
| `NETLOAD` (unsigned DLL) | Arbitrary workspace path |Prompts in GUI `acad.exe`; **rejected** (`Unable to load ... assembly`) in non-interactive console | **Loads cleanly without prompt** | `TRUSTEDPATHS` requires Windows backslashes (`\`) and unquoted semicolon-separated paths. |
| `NETLOAD` (unsigned DLL) | `%APPDATA%\Autodesk\ApplicationPlugins\<Name>.bundle\Contents\` | Prompts in GUI `acad.exe`; **rejected** in non-interactive console | **Loads cleanly without prompt** | User-writable `%APPDATA%` is not silently trusted for unsigned DLLs when `SECURELOAD = 1`. |
| Autoloader `.bundle` (signed with `.sig` or under `Program Files\Autodesk\ApplicationPlugins`) | `C:\Program Files\Autodesk\ApplicationPlugins\` | **Loads cleanly** | **Loads cleanly** | Program Files is protected by Windows administrator ACLs. |
| Autoloader `.bundle` (unsigned DLL) | `%APPDATA%\Autodesk\ApplicationPlugins\<Name>.bundle\` | Prompts once in GUI `acad.exe` unless bundle `Contents` path is in `TRUSTEDPATHS` | **Loads cleanly at startup without prompt** | CEMP never modifies `SECURELOAD` or `TRUSTEDPATHS` automatically; installation documentation provides the exact user `TRUSTEDPATHS` guidance. |

---

## 4. Threading, SynchronizationContext, and Database Transaction Findings

1. **Main-Thread Identity & `SynchronizationContext`:**
   - In AutoCAD 2027 (`acad.exe` and `accoreconsole.exe`), `IExtensionApplication.Initialize()` and `[CommandMethod]` execute on `MainThreadId = 2`.
   - `System.Threading.SynchronizationContext.Current` on the main thread is an instance of `Autodesk.AutoCAD.Runtime.SynchronizationContext`.
   - **Critical Deadlock Hazard Verified & Mitigated:** Blocking the main thread (`GetAwaiter().GetResult()`) on an asynchronous continuation that captures `Autodesk.AutoCAD.Runtime.SynchronizationContext` deadlocks the main thread. All background pipe server loops must run on dedicated thread-pool threads (`Task.Run` / `ConfigureAwait(false)`) and marshal work to the main thread via `Application.Idle` or `MainSyncContext.Post` without blocking pipe I/O on the main thread.
2. **Busy-State Refusal (`HOST_BUSY`):**
   - `Application.GetSystemVariable("CMDACTIVE")` returns `> 0` (observed `5` during script/command execution) and `Application.IsQuiescent` returns `false` when a command or prompt is active.
   - Background bridge requests arriving when `CMDACTIVE > 0` or `!Application.IsQuiescent` must be immediately refused with `HOST_BUSY` (or queued briefly with a bounded timeout until the next `Application.Idle` tick when quiescent).
3. **`DBMOD` and Read-Only Inspection Invariant:**
   - Opening `BlockTableRecord.ModelSpace` with `OpenMode.ForWrite` sets `DBMOD = 1` even if `Transaction.Abort()` rolls back all appended entities (`ModelSpaceEntityCountBefore = 3`, `ModelSpaceEntityCountAfterAbortedTx = 3`, `DbmodBefore = 0 -> DbmodAfterAbortedTx = 1`).
   - Therefore, read-only inspection (`M5.3`) and mutation preview (`M5.4` `preview_change`) must open all database objects strictly with `OpenMode.ForRead`.
4. **Live `Database.DxfOut` Verification:**
   - `db.DxfOut(path, 16, DwgVersion.AC1027)` exported an `81,320`-byte ASCII DXF from `acad.exe` containing the modelspace entities (`LWPOLYLINE`, `LINE`, `CIRCLE`), confirming `A5` for host-verified DXF-copy readback in M5.4.

---

## 5. Packaging, Deployment, and Lifecycle Reliability (M5.5 Verification)

### 5.1 Autodesk Autoloader Bundle Layout

The production package `CEMP.AutoCad.bundle` adheres to Autodesk's ApplicationPlugins autoloader specification:

```
CEMP.AutoCad.bundle/
├── PackageContents.xml              # Autoloader metadata, Series R25.0-R26.0, ProductCode {7C39D64D-1D9E-464B-AD7E-2D04A95B1027}
└── Contents/
    └── Win64/
        ├── Cemp.AutoCad.Plugin.dll   # In-process AutoCAD extension application
        ├── Cemp.AutoCad.Core.dll     # Shared core domain, named pipe bridge server, mutation engine
        └── Cemp.AutoCad.Contracts.dll# Shared protocol and bridge contracts
```

- **Autodesk Reference Assemblies Excluded:** `acdbmgd.dll`, `accoremgd.dll`, and `acmgd.dll` are never bundled into the deployment package; they are resolved from the host AutoCAD process at runtime (`<Private>false</Private>`).
- **Debug Symbols Excluded:** `.pdb` files and test assemblies are rejected during staging.
- **Deterministic Manifest:** `Publish-CempAutoCadPackage.ps1` produces `package-manifest.json` containing SHA-256 hashes and file sizes for every packaged component.

### 5.2 Safe Installation & Uninstallation Tooling

- `Install-CempAutoCad.ps1`:
  - Validates package manifest and SHA-256 integrity before installation.
  - Checks .NET 10 runtime and AutoCAD executable presence.
  - Supports `CurrentUser` (`%APPDATA%\Autodesk\ApplicationPlugins`) and `AllUsers` (`%ProgramFiles%\Autodesk\ApplicationPlugins`).
  - Safe upgrades via `-Force` create timestamped backups (`CEMP.AutoCad.bundle.bak_<timestamp>`).
  - Safe non-mutating preview via `-DryRun`.
- `Uninstall-CempAutoCad.ps1`:
  - Verifies ownership against ProductCode `{7C39D64D-1D9E-464B-AD7E-2D04A95B1027}` before deleting.
  - Idempotent and dry-run supported (`-DryRun`).
- `Test-CempAutoCadInstallation.ps1`:
  - Inspects bundle presence, manifest checksums, .NET runtime, AutoCAD processes, and discovery directory.

### 5.3 Preflight Diagnostic Matrix

The `run_autocad_preflight_diagnostics()` workflow provides typed preflight validation without side effects:

| Diagnostic Check | Success Code | Failure Code | Action on Failure |
|---|---|---|---|
| `HOST_OS_ARCH` | `OS_ARCH_COMPATIBLE` | `ERR_UNSUPPORTED_PLATFORM` | Graceful refusal; informs caller that Windows x86_64 is required. |
| `DOTNET_RUNTIME` | `DOTNET_RUNTIME_DETECTED` | `ERR_DOTNET_MISSING` | Recommends installing .NET 10 or 8 runtime. |
| `AUTOCAD_HOST` | `AUTOCAD_HOST_DISCOVERED` | `ERR_AUTOCAD_NOT_INSTALLED` | Informs caller AutoCAD binary was not found in standard paths. |
| `WORKER_BINARY` | `WORKER_BINARY_FOUND` | `ERR_WORKER_BINARY_NOT_FOUND` | Instructs caller to build or publish `Cemp.AutoCad.Worker.exe`. |
| `DISCOVERY_DIRECTORY` | `DISCOVERY_DIR_EXISTS` | `DISCOVERY_DIR_ABSENT` | Informational; created automatically when in-process plugin loads. |

### 5.4 Lifecycle Reliability & Failure Recovery

1. **Stale Record Cleanup:** If an AutoCAD process crashes or is killed without graceful shutdown, `InstanceDiscovery` detects `PROCESS_NOT_RUNNING` and automatically removes the stale `instance-<pid>-<guid>.json` file during discovery.
2. **Disconnect During Mutation:** If named pipe communication breaks down during `CapDrawingApplyChange`, the worker classifies the outcome as `State = "uncertain"`, marks `Retryable = false`, and prevents automatic replay. The Rust MCP workflow maps this to `AutocadWorkflowError::UncertainState`.
3. **Multi-Instance Isolation:** When multiple AutoCAD instances run concurrently, `SelectTargetInstance` strictly routes requests by `instance_id`. If `instance_id` is omitted when multiple instances exist, it refuses with `AMBIGUOUS_INSTANCE`. The pipe client verifies `GetNamedPipeServerProcessId` matches the instance record PID before exchanging command frames.
