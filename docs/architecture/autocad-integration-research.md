# AutoCAD Native Integration â€” Architecture Research (M5 planning)

**Research date:** 2026-11-09
**Scope:** Planning and research only. No AutoCAD integration code is part of this document or its commit.
**Decision record:** [ADR-004](../adr/ADR-004-autocad-native-worker.md)
**Roadmap:** [ROADMAP.md](../../ROADMAP.md) (M5.1â€“M5.5, all `Planned`)
**First compatibility target:** AutoCAD 2025 (the user's installed product build)

---

## 0. How to read this document (evidence grading)

Every claim carries one of these tags. Nothing tagged `[S]`, `[A]`, or `[U]` may be treated as an implemented or verified capability.

| Tag | Meaning |
|---|---|
| `[V-LOCAL]` | Observed read-only on the developer workstation on 2026-11-09. |
| `[V-DOC]` | Verified by retrieving and reading primary vendor documentation on 2026-11-09. |
| `[V-REPO]` | Verified by reading CEMP source/docs in this repository. |
| `[V-REF]` | Verified by reading the approved reference repository (`U-C4N/Autocad-MCP`) on 2026-11-09. |
| `[S]` | Secondary: derived from technical summaries or indirect references; must be empirically validated in M5.1. |
| `[A]` | Assumption / engineering inference. |
| `[U]` | Unresolved question; owned by a named submilestone. |

### 0.1 Honest limits of this research

- AutoCAD 2025 is installed locally, but AutoCAD was **not running** during the inspection. No runtime behavior (NETLOAD, main-thread dispatching, COM, or security prompts) was exercised. All runtime behavior remains `[U]` for live verification in M5.1.
- Autodesk's documentation portal and Microsoft support policies were directly retrieved and inspected online (`[V-DOC]`).
- AutoCAD 2026 and 2027 are **not installed** locally; their requirements are established from vendor documentation (`[V-DOC]`) or secondary sources (`[S]`).

---

## 1. Sources

### 1.1 Official documentation sets

| Title | URL / Location | Applies to | Status |
|---|---|---|---|
| AutoCAD 2025.1.4 Update Release Notes (Fixed Issues) | https://help.autodesk.com/cloudhelp/2025/ENU/AutoCAD-ReleaseNotes/files/autocad_2025_updates/AUTOCAD_2025_1_4_FIXED_ISSUES.html | AutoCAD 2025.1.4 | `[V-DOC]` Retrieved 2026-11-09; documents .NET 10 transition in 2025.1.4 |
| AutoCAD 2025 Updates Overview | https://help.autodesk.com/cloudhelp/2025/ENU/AutoCAD-ReleaseNotes/files/AUTOCAD_2025_UPDATES.html | AutoCAD 2025 Update Stream | `[V-DOC]` Retrieved 2026-11-09; documents cumulative update hierarchy (2025.0.1 through 2025.1.4) |
| About Application Compatibility (.NET and ObjectARX SDKs) | https://help.autodesk.com/cloudhelp/2026/ENU/AutoCAD-Customization/files/GUID-D54B0935-1638-4F97-8B37-1EC3635A1E71.htm | AutoCAD 2004â€“2026 | `[V-DOC]` Retrieved 2026-11-09; documents SDK versions and .NET runtimes |
| Microsoft .NET Support Policy | https://dotnet.microsoft.com/en-us/platform/support/policy | .NET 8 / 9 / 10 | `[V-DOC]` Retrieved 2026-11-09; .NET 8 LTS EOS Nov 10, 2026; .NET 10 LTS EOS Nov 14, 2028 |
| Microsoft .NET 8.0 Supported OS | https://github.com/dotnet/core/blob/main/release-notes/8.0/supported-os.md | .NET 8 | `[V-DOC]` Retrieved 2026-11-09; "Support phase: Maintenance" |
| AutoCAD ObjectARX / Managed .NET Developer Documentation â€” 2025 | https://help.autodesk.com/view/OARX/2025/ENU/ | AutoCAD 2025 | Reachable (SPA portal) |
| AutoCAD ObjectARX / Managed .NET Developer Documentation â€” 2026 | https://help.autodesk.com/view/OARX/2026/ENU/ | AutoCAD 2026 | Reachable (SPA portal) |

### 1.2 Reference implementation

| Title | URL | License | Inspected |
|---|---|---|---|
| AutoCAD MCP Pro (`U-C4N/Autocad-MCP`; approved reference) | https://github.com/U-C4N/Autocad-MCP | MIT, Â© 2026 Umutcan Edizsalan (`LICENSE` retrieved) | `[V-REF]` Inspected repository structure, COM backend, bound document guard, and security policies |

`Beimingi/AutoCAD-MCP` was **not** used (AGENTS.md Â§6).

---

## 2. AutoCAD managed .NET facts and compatibility matrix

### 2.1 Local environment (read-only) â€” `[V-LOCAL]`

| Item | Observation |
|---|---|
| OS | Windows NT 10.0.26200 (64-bit); registry `ProductName` reads "Windows 10 Home", `DisplayVersion` 25H2 |
| Installed AutoCAD build | `C:\Program Files\Autodesk\AutoCAD 2025`; `acad.exe` file/product version **R25.0.116.0.0**; HKLM key `SOFTWARE\Autodesk\AutoCAD\R25.0\ACAD-8101:409` (`Release` value `25.0.58.0`) |
| Installed Managed Runtime | `acdbmgd.runtimeconfig.json`: `tfm: net8.0`; hosted frameworks `Microsoft.NETCore.App 8.0.0`, `Microsoft.WindowsDesktop.App 8.0.0`, `Microsoft.AspNetCore.App 8.0.0` |
| Managed Assemblies | `acdbmgd.dll`, `acmgd.dll`, `accoremgd.dll`, `acdbmgdbrep.dll`, `AcCui.dll`, `Autodesk.AutoCAD.Interop.dll` all file version **25.0.116.0.0** |
| Installed Products | Only AutoCAD 2025 is present under `C:\Program Files\Autodesk`; no verticals (Civil 3D, Mechanical, etc.) installed |
| Running Instance | None (`acad.exe` process absent during inspection) |
| ObjectARX SDK | **Not installed** (`inc\` folder absent); no Autodesk NuGet packages cached locally |
| Core Console | `accoreconsole.exe` absent in AutoCAD 2025 root directory |
| COM Registration | `HKCR\AutoCAD.Application` (CLSID `{363E5B47-885D-44C3-89EB-A2AB2129B57E}`) and `HKCR\AutoCAD.Application.25` exist |
| .NET Runtimes | `Microsoft.NETCore.App` (6.0.16, 8.0.0, 8.0.21), `Microsoft.WindowsDesktop.App` (8.0.0), `Microsoft.AspNetCore.App` (8.0.0) |
| .NET SDK | **None installed** (`dotnet --list-sdks` empty; `dotnet` host 8.0.21). Building C# projects requires installing a .NET SDK |
| Build Tools | Visual Studio Build Tools 2022 (v17.14.37827.9, `MSBuild.exe` available) |

### 2.2 Reconciled version matrix and .NET transitions

Official documentation establishes that **AutoCAD 2025 cannot be treated as a single uniform runtime environment across all workstations**:

```
AutoCAD 2024 (R24.3) â”€â”€â–º .NET Framework 4.8
AutoCAD 2025 (Base to 2025.1.3, e.g. local 25.0.116) â”€â”€â–º .NET 8.0
AutoCAD 2025.1.4 (Update released Sep 16, 2026, V.189.0.0) â”€â”€â–º .NET 10.0 (driven by .NET 8 EOS)
AutoCAD 2026 (Base through Update 1.1) â”€â”€â–º .NET 8.0
AutoCAD 2026 (Update 1.2 and later) â”€â”€â–º .NET 10.0
AutoCAD 2027 (R26.0) â”€â”€â–º .NET 10.0
```

| Product & Update Level | Release Series | Hosted Runtime | Verification Status | Notes |
|---|---|---|---|---|
| **AutoCAD 2024 and earlier** | R24.x | .NET Framework 4.8 | `[V-DOC]` | Binary-incompatible with .NET 8/10; out of M5 scope. |
| **AutoCAD 2025 (Base to 2025.1.3)** | R25.0 | **.NET 8.0** (`net8.0`) | `[V-LOCAL]` Verified on local build 25.0.116 | The installed local workstation runs this configuration. |
| **AutoCAD 2025.1.4 Update** | R25.0 | **.NET 10.0** (`net10.0`) | `[V-DOC]` Verified in 2025.1.4 release notes | Released Sep 16, 2026 (build V.189.0.0). Autodesk migrated the runtime to .NET 10.0 because Microsoft ended .NET 8 support on Nov 10, 2026. Specialized toolsets and object enablers require matching updates. |
| **AutoCAD 2026 (Base to Update 1.1)** | R25.1 | .NET 8.0 | `[V-DOC]` Verified in 2026 Compatibility Matrix | Initial 2026 release supported .NET 8.0. |
| **AutoCAD 2026 (Update 1.2+)** | R25.1 | .NET 10.0 | `[V-DOC]` Verified in 2026 Compatibility Matrix | Updated mid-cycle to .NET 10.0 alongside 2025.1.4. |
| **AutoCAD 2027** | R26.0 | .NET 10.0 | `[V-DOC]` / `[S]` | Requires recompilation targeting .NET 10; `SeriesMin="R26.0"`. |

#### Microsoft .NET Support Timeline (`[V-DOC]`):
- **.NET 8.0 (LTS):** Released Nov 14, 2023. End of Support: **November 10, 2026**.
- **.NET 9.0 (STS):** Released Nov 12, 2024. End of Support: **November 10, 2026**.
- **.NET 10.0 (LTS):** Released Nov 11, 2025. End of Support: **November 14, 2028**.

Because Microsoft's support for .NET 8 ends in November 2026, Autodesk updated active desktop product lines (AutoCAD 2025.1.4 and AutoCAD 2026 Update 1.2) to .NET 10.0. Autodesk notes: *"Custom applications targeting .NET 8.0 should continue to function, except in cases where changes or removals in .NET 10.0 introduce compatibility issues."*

### 2.3 Separate target framework strategy

The external C# worker shim (`Cemp.AutoCad.Worker`) runs outside AutoCAD, supervised by the Rust host over stdio. It has zero dependencies on Autodesk SDK assemblies. Constraining the worker to the AutoCAD host runtime is an architectural error.

The solution components are partitioned by runtime role:

```
â”Œâ”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”
â”‚  Cemp.AutoCad.Contracts                                â”‚  Target: netstandard2.0 (or net8.0;net10.0)
â”‚  - cemp.worker.ipc v1.0 DTOs, bridge DTOs, validation  â”‚  Zero Autodesk dependencies
â””â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”¬â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”˜
                            â”‚
            â”Œâ”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”´â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”
            â–¼                               â–¼
â”Œâ”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”  â”Œâ”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”
â”‚  Cemp.AutoCad.Core           â”‚  â”‚  Cemp.AutoCad.Plugin              â”‚
â”‚  - Domain planning, diff,    â”‚  â”‚  - In-process assembly            â”‚
â”‚    ledger, token hashing     â”‚  â”‚  - Runs inside acad.exe           â”‚
â”‚  - Target: netstandard2.0    â”‚  â”‚  - Target: net8.0-windows and/or  â”‚
â”‚    or net10.0                â”‚  â”‚            net10.0-windows        â”‚
â”‚  - Zero Autodesk deps        â”‚  â”‚  - References: acdbmgd, acmgd,    â”‚
â””â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”¬â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”˜  â”‚               accoremgd           â”‚
               â–¼                  â””â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”˜
â”Œâ”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”
â”‚  Cemp.AutoCad.Worker (Shim)  â”‚
â”‚  - Standalone console exe    â”‚
â”‚  - Speaks cemp.worker.ipc    â”‚
â”‚  - Connects to bridge pipe   â”‚
â”‚  - Target: net10.0 (LTS)     â”‚
â”‚  - Zero Autodesk deps        â”‚
â””â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”˜
```

1. **`Cemp.AutoCad.Contracts`:** Targets `netstandard2.0` (or multi-targets `net8.0;net10.0`). Contains serializable DTOs, framing helpers, and schema validators. Consumed by both the modern worker shim and the in-process plugin without version conflicts.
2. **`Cemp.AutoCad.Core`:** Targets `netstandard2.0` (or `net10.0`). Implements planning logic, drawing context diffing, preview tokens, and memory ledgers behind an `IDrawingSession` interface. Testable entirely in CI without AutoCAD.
3. **`Cemp.AutoCad.Worker` (Shim):** Targets modern **`.NET 10` LTS (`net10.0`)**. Because it is spawned and managed by CEMP independently of AutoCAD, targeting .NET 10 ensures long-term support through November 2028 and avoids premature deprecation from .NET 8's November 2026 EOS.
4. **`Cemp.AutoCad.Plugin`:** In-process assembly loaded by AutoCAD. Must execute in the runtime hosted by `acad.exe`:
   - For pre-2025.1.4 installations (like the local 25.0.116 build): hosted runtime is `net8.0`.
   - For updated 2025.1.4+ installations and AutoCAD 2026.1.2+: hosted runtime is `net10.0`.
   - **M5 Strategy:** The plugin project will evaluate multi-targeting (`<TargetFrameworks>net8.0-windows;net10.0-windows</TargetFrameworks>`) or single `net8.0-windows` deployment. M5.1 will empirically verify whether a `net8.0-windows` compiled binary loads and runs seamlessly inside a .NET 10 host update as documented, or whether version-specific binaries deployed via `PackageContents.xml` subfolders are required.

---

## 3. Existing CEMP architecture that M5 must fit (`[V-REPO]`)

### 3.1 Protocol â€” `cemp.worker.ipc` v1.0 (`crates/cemp-adapter-api/src/protocol.rs`)

- UTF-8 JSON Lines, `stdout` reserved for envelopes, `stderr` drained into a bounded ring buffer; max frame 1 MiB default / 16 MiB ceiling.
- `WorkerMessage` kinds (16 variants), `#[serde(deny_unknown_fields)]`, distinct `operation_id` â‰  `correlation_id`.
- `WorkerDescriptor`: `target: ApplicationTarget::AutoCad { version_hint }`, `runtime: WorkerRuntime::DotNet`. Host validation mandates `supported_platforms` to be Windows-only for AutoCAD targets.
- `CapabilityContract`: required permissions, mandatory `requires_approval = true` for `MutationApply`, `Destructive`, and `DeliverableExport`. `timeout_produces_uncertainty()` is true for all non-ReadOnly capabilities.
- Verification level hierarchy: workers can claim up to `ContractVerified`; `WorkflowVerified` requires independent host readback evidence on disk.

### 3.2 Host runtime (`apps/cemp-mcp/src/workers/`)

- `WorkerRegistry` launches only allowlisted executables from canonical trusted roots; symlink/junction escapes rejected; shell and script execution forbidden; `env_clear()` isolates environment variables to minimal OS defaults (`SystemRoot`, `WINDIR`, `TEMP`, `TMP`, `SystemDrive`).
- `ManagedWorkerProcess` manages child process stdin/stdout/stderr, graceful shutdown, forced kill, and exit code capture.
- `WorkerRuntime` enforces state machine (`Starting` â†’ `Handshaking` â†’ `Ready` â†’ `Busy`), single-flight concurrency, timeouts, cancellations, uncertain state recording, and reconciliation.
- **The structural constraint:** The AutoCAD Managed .NET API executes in-process inside `acad.exe`. CEMP cannot launch or own `acad.exe` as an ordinary stdio child worker. Topology C resolves this structural mismatch without altering M4 host security.

---

## 4. Integration topologies compared

### 4.1 Candidates evaluated

- **Topology A (Plugin-only with direct host pipe):** In-process plugin exposes a named pipe; Rust host connects directly. (Rejected: forces M4 to support non-spawned external endpoints, bypassing registry containment, launcher isolation, and process supervision).
- **Topology B (External worker using COM/ActiveX):** External C# worker uses COM (`AutoCAD.Application`) to automate AutoCAD. (Evaluated below).
- **Topology C (Hybrid stdio shim + in-process plugin over local pipe â€” Recommended):** M4 launches the independent `Cemp.AutoCad.Worker` shim over stdio. The shim bridges capability requests over an authenticated named pipe to `Cemp.AutoCad.Plugin` inside `acad.exe`.
- **Topology D (AutoCAD Core Console `accoreconsole.exe`):** Headless batch processor. (Not a live-session integration; not installed locally).
- **Topology E (Cloud Design Automation / APS):** Cloud batch execution. (Rejected: requires network credentials, contrary to local deterministic platform).

### 4.2 Clarification of the COM comparison (Topology B vs Topology C)

The rejection of COM/ActiveX must not be mischaracterized as a claim that COM is inherently limited to text command strings.

The AutoCAD ActiveX Object Model provides strongly typed COM interfaces (`AcadApplication`, `AcadDocument`, `AcadModelSpace`, `AcadLine`, `AcadCircle`, `AcadLayer`, etc.) with typed properties and methods. However, COM was rejected for CEMP M5 due to deep technical and architectural limitations:

| Evaluation Dimension | Topology B (ActiveX COM Worker) | Topology C (In-Process Managed Plugin + Pipe Bridge) |
|---|---|---|
| **Call Reliability & Rejection** | **Fragile:** Out-of-process COM calls fail with `RPC_E_CALL_REJECTED` whenever AutoCAD is busy, executing a command, awaiting user prompt input, or displaying a modal dialog. Requires complex, error-prone STA `IMessageFilter` retry loops. | **Controlled:** In-process dispatcher monitors AutoCAD state, detects command activity (`CMDACTIVE`), and returns clean, typed `HOST_BUSY` errors without COM RPC failures. |
| **Transaction & Rollback Safety** | **Absent:** ActiveX COM exposes no access to `DatabaseServices.TransactionManager`. Multi-entity modifications cannot be grouped into an atomic transaction. A failure mid-operation leaves partial changes unless an active-document `UNDO` command is injected. | **Native:** All mutations execute inside a native `DatabaseServices.Transaction`. Exceptions trigger an immediate `tr.Abort()`, guaranteeing all-or-nothing rollback at the database level. |
| **Document Locking** | **Implicit / Uncontrolled:** COM implicitly attempts document locking, failing unpredictably across MDI document transitions or background calls. | **Explicit:** Uses explicit RAII `using (doc.LockDocument())`, preventing document corruption and concurrency deadlocks. |
| **Event Sinks & Session Stability** | **Destabilizing:** Reference project benchmarks empirically recorded that subscribing to COM event sinks (`WithEvents`, `ObjectAdded`) triggered `RPC_E_SERVERFAULT` and corrupted document creation (`Documents.Add()` failed with "Filer error"). | **Stable:** Managed `Database` event handlers (`ObjectAppended`, `ObjectModified`, `ObjectErased`) run in-process within established Autodesk runtime boundaries. |
| **Modern .NET Interop** | **Removed API:** `Marshal.GetActiveObject` was removed in .NET Core / .NET 5+. Connecting to running instances requires custom P/Invoke against the Windows Running Object Table (ROT). | **Not Needed:** The in-process plugin publishes an instance record upon startup; the shim connects directly to the authenticated pipe. |
| **Entity & Metadata Fidelity** | **Limited:** ActiveX models a legacy subset of entity properties. Bulk polyline bulge geometry, modern XData layouts, and fine-grained geometry validations require ObjectARX/Managed APIs. | **Complete:** Full access to `AcDbMgd` database structures, bulges, planar projections, and entity handles. |
| **Command Execution Surface** | High temptation to fall back to `SendCommand` for features not exposed by the legacy COM model. | Closed typed enumeration of bridge operations; zero string-to-command code paths. |

**Conclusion:** Topology C is selected because the in-process managed API provides genuine database transactions, explicit document locking, stable database event tracking, and full entity fidelity, while the stdio shim preserves M4's process supervision model.

---

## 5. In-process execution, threading, and bridge security

### 5.1 Main-thread dispatching requirements

AutoCAD database and editor objects are not thread-safe and must only be accessed from AutoCAD's main execution thread. The pipe server runs on background thread-pool threads.

`ExecuteInApplicationContext` cannot be assumed to guarantee safe execution under all conditions. M5.1 must empirically test and prove:

1. **Thread Identity Verification:** Verify that `Thread.CurrentThread.ManagedThreadId` during database calls matches the main UI thread ID (`GetWindowThreadProcessId(acadHwnd)`).
2. **Idle Dispatch:** Evaluate `ExecuteInApplicationContext` versus an `Application.Idle` event queue pump or Windows message posting (`PostMessage` with synchronization context) to safely transition work from the pipe thread to the main thread while AutoCAD is idle.
3. **Busy State Detection and Bounded Refusal:** When a user command is actively prompting for input (`CMDACTIVE > 0`, `Document.CommandInProgress`), a modal dialog is open, or the user is dragging geometry, the dispatcher must **immediately return a typed `HOST_BUSY` error**. Requests must never queue unbounded or deadlock the application.
4. **Strict Boundary:** Zero AutoCAD API calls are permitted from pipe-reader or background worker threads.

### 5.2 Document binding and MDI safety

- Each document is assigned a unique `document_id` (UUID) upon binding.
- Read operations can query any open document by `document_id`.
- Write operations are restricted strictly to the **active document**, requiring `target_document_id == active_document.document_id`. If the user switches document tabs between preview and apply, the operation is immediately aborted with `ACTIVE_DOCUMENT_CHANGED` and zero changes are committed.
- Mutations wrap all modifications in `using (doc.LockDocument())` and a single `using (Transaction tr = db.TransactionManager.StartTransaction())`.

### 5.3 Drawing context token

Drawing freshness is tracked via a composite `drawing_context`:
```json
{
  "instance": { "pid": 1234, "process_start_time_utc": "2026-11-09T08:00:00Z" },
  "document_id": "urn:uuid:...",
  "full_name": "C:\\drawings\\plan.dwg",
  "insunits": 4,
  "edit_counter": 42,
  "targeted_entities_digest": "sha256:..."
}
```
The preview token binds this context hash. If any external edit, undo, or property change alters the counter or target entity geometry before apply, the context hash mismatches and apply is rejected with `STALE_DRAWING_CONTEXT`.

### 5.4 Precise pipe authentication and threat model

#### Threat Model Scope and Boundary:
- **Outside the Threat Model:** Malicious code running under the **same user account and same interactive desktop session** is explicitly outside the threat model. On Windows, any process running in the same desktop session has equivalent user privileges: it can inject threads, send window messages (`WM_COMMAND`), automate AutoCAD via COM, read user files, or connect to user pipes. Claiming protection against same-user desktop malware is false security.
- **Inside the Threat Model:**
  - Remote / network access: strictly blocked.
  - Other local users or service accounts on multi-user systems: blocked via Windows ACLs.
  - Cross-session collisions, accidental connections, stale PID reuse, and unauthorized local processes.

#### Security & Authentication Architecture:
1. **Current-User Named Pipe ACL:** The pipe is created using `PipeOptions.CurrentUserOnly` (or an explicit Security Descriptor allowing only the current user SID and local Administrators). Network access is disabled.
2. **Per-Session Random Pipe Name:** The plugin generates a cryptographically random GUID pipe name per session (`\\.\pipe\cemp-acad-{guid}`).
3. **Instance Record Protection:** Written to `%LOCALAPPDATA%\cemp\autocad\instances\` with ACLs inheriting user profile privacy. Contains:
   - AutoCAD PID and process start time (UTC filetime).
   - Executable image path.
   - Pipe name.
   - **Session Handshake Nonce:** A 32-byte cryptographically random hex token generated by the plugin.
4. **Server Verification (by Shim):**
   - The shim reads the instance record and checks that the PID is alive.
   - Validates process start time matches the record to prevent PID recycling attacks.
   - Inspects the process image path (`QueryFullProcessImageName`) to ensure it resolves to a recognized `acad.exe` binary. *(Limitation acknowledged: image path checking confirms the process binary name, but does not inspect injected DLLs; it is a sanity check, not a cryptographic boundary).*
   - Calls Win32 `GetNamedPipeServerProcessId` to verify the connected pipe server belongs to the verified AutoCAD PID.
5. **Client Verification (by Plugin):**
   - Upon connection, the plugin calls Win32 `GetNamedPipeClientProcessId`.
   - Validates client PID matches the shim process and `QueryFullProcessImageName` points to the trusted CEMP worker executable.
6. **Handshake Nonce Verification:**
   - The first frame sent over the pipe must be a `bridge_handshake` presenting the session nonce from the instance record. If the nonce is missing or invalid, the plugin drops the connection immediately.

---

## 6. Integration with `cemp.worker.ipc` v1.0

### 6.1 Capability contracts and permissions

- `autocad.instance.list` (ReadOnly)
- `autocad.document.list` (ReadOnly)
- `autocad.drawing.inspect` (ReadOnly)
- `autocad.drawing.preview_change` (MutationPreview)
- `autocad.drawing.apply_change` (MutationApply, approval required, non-idempotent, reconciliation required on timeout)
- `autocad.drawing.export_dxf_copy` (DeliverableExport, approval required)

### 6.2 Host-verified evidence and verification levels

- Worker in-process readback provides up to `VerificationLevel::ContractVerified`.
- For `VerificationLevel::WorkflowVerified`, `autocad.drawing.export_dxf_copy` writes a DXF copy of the live database to a worker staging directory. The Rust host re-imports the DXF using `cemp-dxf` and verifies all entities against the approved plan.
- The user's active drawing is **never saved implicitly**.

---

## 7. Risk register and unresolved questions

| ID | Risk / Technical Decision | Impact | Owner | Planned Mitigation & Spike Task |
|---|---|---|---|---|
| **R1** | AutoCAD 2025.1.4 and 2026.1.2+ transition from .NET 8 to .NET 10 | Plugin binary loading mismatch | M5.1 | Inspect local installation; test if `net8.0-windows` plugin loads cleanly in .NET 10 hosts or if multi-targeted packaging is required. |
| **R2** | No .NET SDK installed locally; .NET 8 EOS Nov 10, 2026 | Cannot compile C# solution | M5.1 | Obtain user approval to install .NET 10 SDK; target .NET 10 LTS for worker shim. |
| **R3** | Main-thread dispatching nuances under busy states | Application deadlocks or hangs | M5.1 | Empirically prove thread ID, idle dispatch, and typed `HOST_BUSY` rejection during active commands and modal dialogs. |
| **R4** | Pipe authentication and process validation | Unauthorized local connections | M5.2 | Implement `CurrentUserOnly`, random pipe GUID, start-time checks, PID validation, and handshake nonce. |
| **R5** | SECURELOAD and TRUSTEDPATHS bundle behavior | Autoloader silently blocks plugin | M5.1 | Test bundle loading under `SECURELOAD = 0, 1, 2`. CEMP never modifies user security settings. |
| **R6** | Single-flight performance on large drawings | Inspection timeouts | M5.3 | Enforce pagination, bounding caps, and progress events. |

---

## 8. Summary of architectural decisions

1. **Topology:** Stdio worker shim (`Cemp.AutoCad.Worker`) + in-process plugin (`Cemp.AutoCad.Plugin`) over an authenticated local named pipe (Topology C).
2. **Framework Separation:** Worker shim targets independent **.NET 10 LTS (`net10.0`)**; plugin targets the host AutoCAD runtime (`net8.0-windows` or `net10.0-windows`); Contracts and Core target `netstandard2.0` / multi-target.
3. **Execution Safety:** Mandatory main-thread marshalling, tested idle dispatch, and immediate `HOST_BUSY` rejection during active user commands or modal dialogs.
4. **Security:** Current-user ACLs, per-session random pipe names, PID/start-time validation, server/client image verification, and handshake nonce exchange. Same-user desktop processes are explicitly recognized as outside the threat model.
5. **Data Integrity:** Strict preview/approve/apply/readback workflow, drawing context token validation, active-document lock, atomic transaction rollback, and host-verified DXF copy comparison.
