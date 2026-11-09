# AutoCAD Native Integration — Architecture Research (M5 planning)

**Research date:** 2026-11-09
**Scope:** Planning and research only. No AutoCAD integration code is part of this document or its commit.
**Decision record:** [ADR-004](../adr/ADR-004-autocad-native-worker.md)
**Roadmap:** [ROADMAP.md](../../ROADMAP.md) (M5.1–M5.5, all `Planned`)
**First compatibility target:** AutoCAD 2025 (the user's installed product)

---

## 0. How to read this document (evidence grading)

Every claim carries one of these tags. Nothing tagged `[S]`, `[A]`, or `[U]` may be treated as an implemented or verified capability.

| Tag | Meaning |
|---|---|
| `[V-LOCAL]` | Observed read-only on the developer machine on 2026-11-09. |
| `[V-REPO]` | Verified by reading CEMP source/docs in this repository. |
| `[V-REF]` | Verified by reading the approved reference repository (`U-C4N/Autocad-MCP`) on 2026-11-09. |
| `[S]` | Secondary: returned by web search summaries that attribute the statement to Autodesk/Microsoft pages. The primary page text was **not** captured (see §1.2). Must be re-verified by the M5.1 spike before it drives code. |
| `[A]` | Assumption / engineering inference. |
| `[U]` | Unresolved question; owned by a named submilestone. |

### 0.1 Honest limits of this research

- Autodesk's documentation portals are single-page applications (`help.autodesk.com` returns HTTP 200 for any `?guid=` value, so a 200 status proves nothing about a topic), and `aps.autodesk.com` / `www.autodesk.com/developer-network` refused scripted requests (HTTP 406/403). **No attempt was made to bypass those protections.**
- Consequently, API behavior statements below that come from Autodesk documentation are graded `[S]` unless they were independently confirmed on the installed AutoCAD 2025 files (`[V-LOCAL]`). GUID-level documentation URLs were not captured and are deliberately **not invented**.
- AutoCAD 2026 and 2027 are **not installed** locally; every 2026/2027 statement is `[S]` or `[U]`.
- AutoCAD was **not running** during the check, so no runtime behavior (NETLOAD, threading, COM, security prompts) was exercised. All of that is `[U]` for M5.1.

---

## 1. Sources

### 1.1 Primary documentation sets (landing pages; section-level URLs not captured)

| Title | URL | Applies to | Status |
|---|---|---|---|
| AutoCAD ObjectARX / Managed .NET Developer Documentation — 2025 | https://help.autodesk.com/view/OARX/2025/ENU/ | AutoCAD 2025 | Reachable (SPA); topic text not captured |
| AutoCAD ObjectARX / Managed .NET Developer Documentation — 2026 | https://help.autodesk.com/view/OARX/2026/ENU/ | AutoCAD 2026 | Reachable (SPA); topic text not captured |
| Autodesk Knowledge Network: "Autodesk Products: What customers need to know about Microsoft .NET 10 updates" | URL not resolved (title only, from search) | AutoCAD 2025/2026 update stream | `[S]` |
| Autodesk Knowledge Network: "AutoCAD and Toolsets: Requirements for products affected by the Microsoft .NET 10 transition" | URL not resolved (title only, from search) | AutoCAD 2025/2026 update stream | `[S]` |
| Autodesk Platform Services (APS) developer portal | https://aps.autodesk.com/ | ObjectARX SDK distribution, blog | Scripted access refused (406); not retrieved |
| Microsoft .NET 8.0 supported OS / support phase | https://github.com/dotnet/core/blob/main/release-notes/8.0/supported-os.md | .NET 8 | Retrieved 2026-11-09 (verified online): "Last Updated: 2026/09/28; Support phase: Maintenance" |
| Microsoft .NET support policy | https://dotnet.microsoft.com/platform/support/policy/dotnet-core | .NET 8/10 | `[S]` end of support for .NET 8 reported as 2026-11-10 |

Topics whose authoritative Autodesk topic titles are to be captured with exact URLs in M5.1 (this is a tracked deliverable, not a gap to be papered over):
*Managed .NET Developer's Guide → Locking Documents / Transaction Management / Application Initialization (IExtensionApplication) / Command methods and CommandFlags / ExecuteInApplicationContext / Demand Loading and Registry Entries / Autoloader (Application Plugins, PackageContents.xml) / SECURELOAD and TRUSTEDPATHS system variables.*

### 1.2 Reference implementation

| Title | URL | License | Inspected |
|---|---|---|---|
| AutoCAD MCP Pro (`U-C4N/Autocad-MCP`; the approved `U-C4N/AutoCAD-MCP` URL resolves to this canonical, case-differing name) | https://github.com/U-C4N/Autocad-MCP | MIT, © 2026 Umutcan Edizsalan (`LICENSE` retrieved) | Repository metadata, file tree, `README.md`, `LICENSE`, `plugin/.../architecture.md`, `backends/document_guard.py`, import headers of `backends/com_backend.py` and `security.py`, tool inventory for command/LISP surface |

`Beimingi/AutoCAD-MCP` was **not** used (AGENTS.md §6).

---

## 2. AutoCAD managed .NET facts and compatibility matrix

### 2.1 Local environment (read-only) — `[V-LOCAL]`

| Item | Observation |
|---|---|
| OS | Windows NT 10.0.26200 (64-bit); registry `ProductName` reads "Windows 10 Home", `DisplayVersion` 25H2 (the registry product name is known to be unreliable on Windows 11 builds; irrelevant to this work) |
| AutoCAD | `C:\Program Files\Autodesk\AutoCAD 2025`; `acad.exe` file/product version **R25.0.116.0.0**; HKLM key `SOFTWARE\Autodesk\AutoCAD\R25.0\ACAD-8101:409` ("AutoCAD 2025 - English", `Release` value `25.0.58.0`, i.e. the registry release string and the file version differ → the install has product updates applied) |
| Only AutoCAD installed | `C:\Program Files\Autodesk` contains only `AutoCAD 2025` (no 2026/2027 and no verticals) |
| Running instance | None (`acad` process absent at check time) |
| Managed assemblies in install root | `acdbmgd.dll`, `acmgd.dll`, `accoremgd.dll`, `acdbmgdbrep.dll`, `AcCui.dll`, `Autodesk.AutoCAD.Interop.dll` all file version **25.0.116.0.0**; `AdWindows.dll` 5.1.1.1 |
| Managed runtime hosted by AutoCAD | `acdbmgd.runtimeconfig.json`: `tfm: net8.0`; frameworks `Microsoft.NETCore.App 8.0.0`, `Microsoft.WindowsDesktop.App 8.0.0`, `Microsoft.AspNetCore.App 8.0.0`. `acad.exe.config` contains the comment "AutoCAD now using .Net8/.Net5+ which no longer uses bindingRedirects". |
| ObjectARX SDK | **Not installed** (`...\AutoCAD 2025\inc` does not exist); no Autodesk NuGet packages in the local NuGet cache |
| `accoreconsole.exe` (Core Console) | Not found in the AutoCAD 2025 install root |
| COM registration | `HKCR\AutoCAD.Application` and `HKCR\AutoCAD.Application.25` exist; `AutoCAD.Application` CLSID `{363E5B47-885D-44C3-89EB-A2AB2129B57E}` |
| `SECURELOAD` / `TRUSTEDPATHS` | No per-user values found under `HKCU\Software\Autodesk\AutoCAD\R25.0` (no `R25.0` HKCU key exists, i.e. AutoCAD apparently never ran under this account or profile storage differs) → current values `[U]` |
| .NET runtimes | `Microsoft.NETCore.App` 6.0.16, 8.0.0, 8.0.21; `Microsoft.WindowsDesktop.App` 8.0.0; `Microsoft.AspNetCore.App` 8.0.0 |
| **.NET SDK** | **None installed** (`dotnet --list-sdks` prints nothing; `C:\Program Files\dotnet\sdk` absent; `dotnet` host 8.0.21). A C# project cannot be built with `dotnet build` today. |
| MSBuild / Visual Studio | Visual Studio **Build Tools 2022** 17.14.37827.9 (`MSBuild.exe` present); no full Visual Studio IDE reported by `vswhere` |
| Rust | `rustc 1.99.1`, `cargo 1.99.1` |
| Application plugin folders | `%APPDATA%\Autodesk\ApplicationPlugins` empty/absent; `C:\ProgramData\Autodesk\ApplicationPlugins` absent |

**Consequence for M5.1:** installing the .NET SDK (and deciding which one, see §2.4) is a prerequisite that requires explicit user approval; this research did not install anything.

### 2.2 Version matrix

| Product | Release series / managed ABI family | Managed runtime | Status in this research |
|---|---|---|---|
| AutoCAD 2024 and earlier (2021–2024) | R24.x | .NET Framework 4.8 | `[S]` out of scope; binary-incompatible with 2025 |
| **AutoCAD 2025** | **R25.0** `[V-LOCAL]` | **.NET 8** (`acdbmgd.runtimeconfig.json` net8.0, hosted frameworks 8.0.0) `[V-LOCAL]` | **First target.** Plugins built for 2021–2024 must be recompiled against .NET 8 references `[S]` |
| AutoCAD 2026 | R25.1 (value reported by the reference project's own live runs: "AutoCAD 2026 (25.1)") `[V-REF]` | .NET 8 at release `[S]`; later product updates (reported "2026.1.2+") move the host to **.NET 10** `[S]` | Not installed. Same-major-series assumption `[A]`: a 2025-built plugin may load in 2026 — **unverified** |
| AutoCAD 2025 update stream | R25.0 | Autodesk is reported to be moving the **2025 and 2026** product lines to .NET 10 via product updates because .NET 8 support ends 2026-11-10; "no intentional public API changes"; all Autodesk products/object enablers on a machine must be updated together `[S]` | **Material risk R1** (§8): the installed 25.0.116 still reports `net8.0` `[V-LOCAL]`, but a later update could change the hosted runtime under a deployed plugin |
| AutoCAD 2027 | R26.0, .NET 10 `[S]` (single secondary source) | .NET 10 (`net10.0-windows`) `[S]` | Not installed. Requires a rebuilt plugin; `PackageContents.xml` `SeriesMin="R26.0"` `[S]` |
| AutoCAD LT | — | LT does not provide the managed .NET API `[A]` (general knowledge; verify) | Unsupported; detect and refuse |
| AutoCAD verticals (Civil 3D, Mechanical, …) | Same host binaries, different product IDs | — | Out of scope for M5; `Platform="AutoCAD*"` wildcard would load the plugin into verticals, so the bundle must not use a wildcard `[A]` |

### 2.3 API behavior relevant to design (all `[S]` unless stated; each re-verified in M5.1)

| Topic | Statement | Used by |
|---|---|---|
| Managed assemblies | Reference `acmgd.dll` (UI/application services), `acdbmgd.dll` (database services), `accoremgd.dll` (core services); set `Private=false` / do not copy local | Plugin csproj |
| Project shape | SDK-style project, `net8.0-windows`, `Microsoft.WindowsDesktop.App` framework reference when UI types are used | Plugin csproj |
| In-process only | The managed API runs inside `acad.exe`; an external process cannot instantiate `Autodesk.AutoCAD.DatabaseServices.Database` against a live session. Out-of-process automation goes through the **COM/ActiveX** object model (`Autodesk.AutoCAD.Interop`), a different, thinner API. `[S]`/`[A]` consistent with the shipped `Autodesk.AutoCAD.Interop.dll` `[V-LOCAL]` | Topology decision |
| `Marshal.GetActiveObject` | Removed from .NET (Core) / .NET 5+; attaching to a running COM server requires manual Running Object Table (ROT) access via `ole32` P/Invoke `[S]` | Topology B cost |
| MDI | `Application.DocumentManager` is the `DocumentCollection`; `MdiActiveDocument` can change at any time because the operator can switch tabs; each `Document` owns its `Database`, `Editor`, `TransactionManager` | Document binding |
| Document locking | Code running outside a normal registered command (modeless UI, events, background-initiated work) or touching a non-active document must take a `DocumentLock` (`doc.LockDocument()`, `using`) before writing; commands registered without `CommandFlags.Session` lock the active document automatically | Mutation path |
| Transactions | All database object access/modification goes through `Transaction`s from `Database.TransactionManager`; `Commit()` required, otherwise changes are discarded; open a lock first, then the transaction | Preview/apply/readback |
| Application context | `DocumentManager.ExecuteInApplicationContext(...)` exists to run code in the application (not document) context from non-command callers; `IsApplicationContext` can be tested in event handlers | Marshalling from pipe thread |
| Threads | AutoCAD API objects are not thread-safe; calls must run on AutoCAD's main thread. A pipe server thread must marshal work to it | Bridge design |
| Initialization | A class implementing `IExtensionApplication` gets `Initialize()`/`Terminate()` on load; `[CommandMethod]` registers commands; `[assembly: ExtensionApplication]` / `[assembly: CommandClass]` select classes | Plugin entry |
| NETLOAD | Manual load of a managed assembly (session only) | M5.1 spike only |
| Demand loading (registry) | `HKCU|HKLM\Software\Autodesk\AutoCAD\<Rxx.x>\<product-id>:<lang>\Applications\<AppName>` with `LOADER`, `MANAGED=1`, `LOADCTRLS` bitmask (startup=2, command invocation=4, request=8, …), optional `Commands` subkey; `DEMANDLOAD` system variable gates it | Rejected as the primary mechanism (registry writes, per-version keys) — bundle preferred |
| Bundles | `<Name>.bundle\PackageContents.xml` plus `Contents\…`; scanned from `%PROGRAMFILES%\Autodesk\ApplicationPlugins`, `%ALLUSERSPROFILE%\Autodesk\ApplicationPlugins`, `%APPDATA%\Autodesk\ApplicationPlugins`; `<RuntimeRequirements OS="Win64" Platform="AutoCAD" SeriesMin=… SeriesMax=…>`; `<ComponentEntry … LoadOnAutoCADStartup="True">`; `APPAUTOLOADER` command can rescan | **Chosen deployment** |
| SECURELOAD | `0` off, `1` warn when loading executable code outside trusted locations, `2` block outside trusted locations; `TRUSTEDPATHS` is the semicolon-separated allowlist (trailing `\...` = recursive); Autodesk install folders are implicitly trusted. Values may be locked by CAD-manager policy | Deployment & security |
| `TRUSTEDPATHS` and bundles | Whether ApplicationPlugins bundles are exempt from SECURELOAD prompting at each level is **not established** `[U]` | M5.1 |
| Database change tracking | Managed `Database` events (`ObjectAppended`, `ObjectModified`, `ObjectErased`) are available in-process; `Database.Dbmod`/`DBMOD` system variable tracks modification; `Database.FingerprintGuid`/`VersionGuid` exist `[A]` (semantics for change detection not confirmed) | Drawing-context token |
| Save-copy / interchange | `Database.DxfOut(...)` can write DXF from the live database `[A]` | Host-verifiable readback (§6.4) |

### 2.4 .NET toolchain consequences

- `[V-LOCAL]` Only runtimes exist locally. `[S]` .NET 8 loses support 2026-11-10 (one day after this research). A new project should not be anchored solely to `net8.0` tooling.
- The **worker** (`Cemp.AutoCad.Worker`, runs under the M4 launcher, references **no** Autodesk assemblies) can target whichever supported LTS the project chooses; recommendation: `net8.0` initially to match the one runtime verified present, with a documented switch to `net10.0` (LTS) once the SDK is chosen (M5.1 decision). `[A]`
- The **plugin** must target the runtime AutoCAD hosts. For AutoCAD 2025 as installed: `net8.0-windows` `[V-LOCAL]`. How to serve hosts that updated to .NET 10 without shipping two plugins is risk **R1**.
- Autodesk managed DLLs are proprietary and must **never be committed**; the build takes a reference directory from an environment variable (`CEMP_ACAD_REF_DIR`). GitHub-hosted runners therefore cannot compile the plugin adapter; design consequence in §7 (Core/Adapter split).

---

## 3. Existing CEMP architecture that M5 must fit (`[V-REPO]`)

### 3.1 Protocol — `cemp.worker.ipc` v1.0 (`crates/cemp-adapter-api/src/protocol.rs`)

- UTF-8 JSON Lines, `stdout` reserved for envelopes, `stderr` drained into a bounded ring buffer; max frame 1 MiB default / 16 MiB ceiling.
- `WorkerMessage` kinds (16): `host_handshake`, `worker_hello`, `host_handshake_response`, `handshake_rejection`, `health_query/response`, `operation_request/response/progress`, `cancellation_request/ack`, `operation_status_query/response`, `shutdown_request/ack`, `protocol_error`.
- `deny_unknown_fields` everywhere; dual identifiers (`operation_id` ≠ `correlation_id`).
- `WorkerDescriptor`: `target: ApplicationTarget::AutoCad { version_hint }` and `runtime: WorkerRuntime::DotNet` already exist; validation **forces `supported_platforms` to be Windows-only for AutoCAD/SAP2000 targets**; `WorkerStartupRequirements` has `requires_installed_application`, `required_runtime_version`, `single_flight_only`, `max_frame_bytes`.
- `CapabilityContract`: `required_permission`, `requires_approval` (mandatory for `MutationApply`, `Destructive`, `DeliverableExport`), `supports_preview`, schema ids, `IdempotencyClassification`, `RetryClassification`; `timeout_produces_uncertainty()` is true for anything not read-only.
- `OperationContext { project_id, expected_revision, preview_token, target_artifact_path }`, `PermissionContext { granted_scope, approved, approval_reference }`, `OperationDeadline { timeout_ms, cancellation_grace_ms }`; request `payload` is free-form `serde_json::Value` (**the contract has no workspace-root field**).
- `VerificationLevel` 1–7; workers cannot self-report `WorkflowVerified`/`EngineeringChecked` (host rejects).

### 3.2 Host runtime (`apps/cemp-mcp/src/workers/`)

- `WorkerRegistry` only launches registered `worker_id`s; executable and working directory must canonicalize inside trusted roots (symlink/junction escape rejected); `.exe`/`.com` required on Windows; shell binaries, script extensions, eval flags rejected; `fixed_args` only; `env_clear()` with minimal OS defaults (`SystemRoot`, `WINDIR`, `TEMP`, `TMP`, `SystemDrive` on Windows) plus explicit allowlist; loader/hook variables (incl. `DOTNET_STARTUP_HOOKS`) forbidden.
- `RuntimePrerequisiteChecker` trait exists (default checks platform only) — the extension point for "AutoCAD installed" checks.
- `ManagedWorkerProcess` owns **a child process it spawned** (stdin/stdout/stderr, kill, reap, exit status).
- `WorkerRuntime`: handshake → capability intersection → `Ready`; host enforces permission scope, `approved`, project id/revision; single-flight per worker by default; timeout → cancel request → grace → kill; mutating capability timeout/crash → `Uncertain` + `ReconciliationRequired`, restart blocked until `reconcile_operation` (requires 64-hex evidence digest for `Succeeded`) or `acknowledge_external_reconciliation`; no automatic replay.
- ADR-003 explicitly defers **Windows Job Objects / grandchild process trees** and **application-specific readback reconciliation for live AutoCAD** to M5.
- Existing headless path: `cemp-dxf` (planar LINE/CIRCLE/ARC/LWPOLYLINE/POLYLINE, `$INSUNITS` mm/cm/m/in/ft/unitless, strict/permissive, layer/handle/type metadata), M3.5 DXF→quantity workflow with preview token binding and source snapshot hashing. Native AutoCAD must reuse these units/limits and remain optional (ADR-001; AGENTS.md §6, §10).

### 3.3 The structural mismatch M5 must resolve

M4 assumes **CEMP spawns, owns, and talks stdio to its worker**. AutoCAD managed code is **loaded into `acad.exe`**, a GUI process CEMP did not spawn and whose stdio CEMP cannot reach. Nothing in M4 can launch or own the managed API directly. The architecture must bridge that gap without weakening M4's trust model.

---

## 4. Integration topologies compared

### 4.1 Candidates

**A — Plugin-only, host connects directly.** In-process .NET plugin exposes a local IPC endpoint; the Rust host connects straight to it (no extra process). Requires adding a new non-spawned "external endpoint" worker kind to the M4 runtime.

**B — External C# worker using COM/ActiveX.** Worker (spawned by M4) attaches to/launches AutoCAD through COM (`AutoCAD.Application.25`, ROT lookup because `Marshal.GetActiveObject` is gone) and drives the ActiveX object model directly; optionally also talks to a plugin. Two sub-variants: **B1** COM only (no plugin); **B2** COM used only to find/launch AutoCAD and to reach an in-process plugin.

**C — Hybrid: M4 stdio worker shim + in-process plugin over an authenticated local named pipe (recommended).** The shim is an ordinary .NET worker launched by the unchanged M4 launcher/registry; it speaks `cemp.worker.ipc` v1.0 to the host and translates a closed set of capability calls to a **typed bridge protocol** spoken over a per-session, current-user-only Windows named pipe to the plugin loaded in AutoCAD from a `.bundle`. All AutoCAD API calls run in-process on AutoCAD's main thread inside document locks and transactions.

**D — AutoCAD Core Console (`accoreconsole.exe`) headless.** CEMP spawns the console with a fixed script/plugin and a DWG; managed API runs out-of-GUI. Not a live-session integration; not present on this install `[V-LOCAL]`.

**E — Cloud Design Automation (APS).** Rejected: network/cloud dependency and credentials contradict the local, deterministic platform model.

### 4.2 Comparison

| Criterion | A: plugin + direct host pipe | B1: COM worker only | B2: COM discovery + plugin | **C: stdio shim + plugin (pipe)** | D: Core Console |
|---|---|---|---|---|---|
| **Reliability** | Good once loaded; host must grow a new transport and a second lifecycle model | Weakest: out-of-proc COM calls fail with `RPC_E_CALL_REJECTED` while AutoCAD is busy or a command waits for input (`[V-REF]` measured by reference project); STA/message-filter complexity; COM events can destabilize the session (`[V-REF]` it measured `RPC_E_SERVERFAULT` and refused `Documents.Add()` after subscribing COM event sinks on AutoCAD 2026) | Same COM fragility at attach time, plus two mechanisms | Good: native in-process calls; one pipe; no COM calls during operations; shim isolates pipe failures from the host | Good for batch; no live session |
| **Security** | New listener the host trusts; M4 spawn/containment/env checks do not apply to the endpoint | COM `SendCommand`/`ExecuteCommand` are an arbitrary-command surface; ActiveX also exposes a very wide object model | As B1 plus pipe | Closed typed command set; M4 trust model fully applies to the shim; pipe is local, current-user ACL, server-PID checked; no command-string API | Fixed script; spawn is host-controlled |
| **Process ownership** | Nobody owns AutoCAD or the plugin; M4 `ManagedWorkerProcess` unusable | Worker owns itself only; AutoCAD unowned (or launched and owned if COM-launched) | Same as B1 | Host owns the shim (kill/restart/reap work as in M4); AutoCAD is explicitly **user-owned**, never killed by CEMP | Host owns the console process |
| **Running-instance detection** | Plugin writes an instance record (needs host-side scanner) | ROT enumeration + custom P/Invoke (`GetActiveObject` removed) | ROT enumeration | Plugin-written instance records verified by PID/start-time/image path + pipe server PID; no COM | N/A |
| **Startup/shutdown** | Host cannot start/stop AutoCAD; unclear semantics for `Starting`/`Stopping` states | Worker may launch AutoCAD (then who closes it? destructive scope) | Same | Shim start/stop fully M4; AutoCAD attach-only in M5 (launch deferred); plugin loaded by Autoloader at AutoCAD start | Per-run process |
| **Multiple instances/documents** | Needs a multiplexing endpoint design inside the host | ROT may return an arbitrary instance; document selection through COM `ActiveDocument` race | Same | Deterministic: instance records keyed by PID+start time; operations carry explicit `instance_id`/`document_id`; ambiguity ⇒ refuse | One drawing per run |
| **IPC behavior** | Pipe framing reused; needs host changes | COM marshalling | COM + pipe | Two hops: stdio (M4, unchanged) + pipe (same JSON Lines framing/limits) | stdio/files |
| **Threading & document context** | Plugin must marshal to main thread (same as C) | COM serializes through AutoCAD's message loop (implicit, but blocking/rejecting) | Plugin marshals | Plugin marshals to main thread via application-context execution; documents locked explicitly | Single-threaded console |
| **Crash/timeout behavior** | Host sees only a broken pipe; no process to reap | Worker crash is M4-clean, but AutoCAD state after a timed-out COM call is unknowable | Mixed | AutoCAD crash ⇒ pipe breaks ⇒ shim reports `Uncertain` for in-flight mutations ⇒ M4 reconciliation path; shim crash ⇒ standard M4 restart bounds; plugin keeps an operation ledger so status/reconcile can still answer after a shim restart | Standard M4 |
| **Version compatibility** | Plugin per version | COM ProgID per version (`AutoCAD.Application.25`); object model stable but limited | Both | Shim version-independent (no Autodesk refs); plugin per runtime/series, selected by `PackageContents.xml` | Per version |
| **Deployment complexity** | Plugin bundle + host change | Worker only (no plugin) — simplest | Worker + bundle | Worker + bundle + instance-record folder; moderate | Worker + console path |
| **Fits `cemp.worker.ipc` v1.0 unchanged** | **No** (non-spawned endpoint) | Yes | Yes | **Yes** | Yes |
| **Arbitrary command exposure risk** | Low if typed | **High** (COM command execution) | Medium | **Low** (closed enum; no string-to-command path) | Low |

### 4.3 Why not B

Approach 2 as posed ("external worker uses COM to attach to or launch AutoCAD and communicate with an in-process plugin") makes COM the transport to the plugin. Doing so would require either registering a COM-visible class in the plugin (registry writes, per-user COM registration, `[ComVisible]` surface) or calling `SendCommand`/`ExecuteCommand` with data in command strings — which is exactly the arbitrary-command channel CEMP forbids (AGENTS.md §9). A named pipe gives the same capability without COM, without registry mutation, and with a typed contract. COM remains useful for **nothing in M5**; ROT enumeration is unnecessary because the plugin announces itself. If COM-based launch is ever wanted, it is a separate, explicitly approved capability (see ADR-004 §7).

### 4.4 Why not A

A is sound technically but forces M4 to learn a second worker category ("endpoint workers") whose lifecycle states (`Starting`, `Stopping`, restart policy, kill, reap, stderr ring buffer, environment isolation, launch containment) mean nothing. C reuses every M4 guarantee unchanged and confines the new trust edge to a small, testable bridge.

### 4.5 Costs of C (accepted)

- Two cooperating components plus a pipe protocol to version and test.
- An extra hop adds latency (negligible versus AutoCAD main-thread work) `[A]`.
- Local trust edge: the pipe. Mitigations in ADR-004 §5.
- Same-user malware is **out of threat model**: it can already automate AutoCAD through COM. The bridge defends against other users/sessions, remote clients, accidental connections, and malformed input.

---

## 5. In-process execution model (design intent; verified in M5.1)

### 5.1 Threading

1. The plugin's pipe server runs on background threads and **never touches AutoCAD objects**.
2. Each bridge request is queued to a single in-plugin work queue; a dispatcher executes it on AutoCAD's main thread through the application-context execution facility (`ExecuteInApplicationContext`), with an `Application.Idle`-driven pump as the fallback if M5.1 shows the former unsuitable. `[U]` which mechanism runs reliably when (a) AutoCAD is idle, (b) a command is active/awaiting input, (c) a modal dialog is open.
3. Single-flight per plugin instance. Requests while a user command is active are **refused with a typed `HOST_BUSY` error** (never queued indefinitely); the host maps this to a retryable-after-reconciliation outcome per M4 rules. `[U]` how to detect "command active" reliably (candidate: `Document.CommandInProgress`/`CMDACTIVE` system variable).

### 5.2 Documents

- The plugin assigns each `Document` a `document_id` (UUID, lifetime of the `Document` object) and reports `{document_id, name, full_name, is_active, is_dirty, insunits}`; unsaved drawings have empty `full_name`, so `name` alone is not an identity (`[V-REF]` documented the same pitfall: two unsaved `Drawing1.dwg` in different AutoCAD sessions share a key).
- **Read operations** may target any open document by `document_id`.
- **Write operations** (M5.4) are accepted only when the target document is the active document **and** matches the `document_id` in the approved preview; otherwise `ACTIVE_DOCUMENT_CHANGED` and nothing is written (conservative; non-active-document writes are out of scope even though a `DocumentLock` would permit them).
- Writes use `using (doc.LockDocument())` then a single `Transaction` per apply; abort on any exception.

### 5.3 Drawing context token (replaces "revision" for drawings)

CEMP project revision (`cemp_project.json`) is checked by the host exactly as today. Drawing freshness is separate and carried in the payload:

```
drawing_context = {
  instance: { pid, process_start_time_utc },
  document_id, full_name, insunits,
  edit_counter,                 // plugin-maintained count of ObjectAppended/Modified/Erased events since bind
  targeted_entities_digest      // SHA-256 over canonical (handle, type, layer, geometry) of entities named by the operation
}
```

The preview token binds the canonical hash of this context plus the planned operations (same style as M3.5.2's `sha256:<hex>` tokens). Apply recomputes the context; any difference ⇒ `STALE_DRAWING_CONTEXT`, zero mutation. In-process managed events make a reliable edit counter feasible; the reference project had to emulate one with an AutoLISP database reactor because it sits outside the process (`[V-REF]`). `[U]` whether events fire for every relevant change (undo/redo, XREF reload, transparent commands) — M5.1/M5.4 spike and test.

### 5.4 Units and geometry

- The plugin returns raw coordinates plus declared `INSUNITS`; **Rust performs conversion** with the existing M2.1 unit mapping (mm/cm/m/in/ft/unitless; unitless needs an explicit override; unknown ⇒ error). The plugin never silently converts.
- Supported entities mirror headless DXF: LINE, CIRCLE, ARC, LWPOLYLINE (planar, default normal). Everything else (non-planar, OCS-extruded, polylines with widths, INSERT/blocks, XREF, hatch, text, dimensions, 3D) is **reported with handle/type/layer as unsupported — never dropped silently**.
- Model space only in M5.3; layouts are counted and listed, not read.

### 5.5 Deployment and security

- **Bundle**: `CEMP.AutoCad.bundle/PackageContents.xml` + `Contents/` placed in `%APPDATA%\Autodesk\ApplicationPlugins` (per user, no admin) or `%PROGRAMFILES%\Autodesk\ApplicationPlugins` (all users). `RuntimeRequirements OS="Win64" Platform="AutoCAD" SeriesMin="R25.0" SeriesMax="R25.0"` for the first release (widen only with compatibility evidence). `LoadOnAutoCADStartup="True"` so the plugin announces itself without a user typing `NETLOAD`.
- No registry demand-load keys are written by CEMP. No manual `NETLOAD` in production. A `NETLOAD` path is used only in the M5.1 spike.
- CEMP **never modifies `SECURELOAD` or `TRUSTEDPATHS`**. If AutoCAD blocks or prompts, the plugin simply is not loaded and the shim reports `no_autocad_plugin_instance` with an actionable diagnostic. Authenticode-signing of plugin and worker is planned for M5.5; trust of the bundle path under `SECURELOAD` 0/1/2 is `[U]` and verified in M5.1/M5.5.

### 5.6 Why not accept free-form command execution

The reference project and COM automation make `SendCommand` convenient. CEMP's bridge command set is a **closed enumeration of capability ids** with typed, schema-validated arguments. The plugin has no code path that turns a string into an AutoCAD command, LISP expression, script, or .NET code. This is enforced by construction and tested (M5.2 negative tests).

---

## 6. Integration with `cemp.worker.ipc` v1.0

### 6.1 Division of responsibility

| Concern | Host (Rust, M4) | Shim (C# worker) | Plugin (in AutoCAD) |
|---|---|---|---|
| Spawn, containment, env isolation, restart, kill, reap | ✔ unchanged | — | — |
| Handshake, capability intersection, anti-escalation | ✔ | answers `WorkerHello` | — |
| Permission scope, `approved`, project id/revision | ✔ authoritative | re-checks `approved` (defense in depth) | — |
| Instance discovery & selection | — | ✔ | publishes record |
| Pipe authentication | — | ✔ client | ✔ server (ACL, PID/image checks) |
| Preview/diff, drawing-context check, transaction, readback | — | forwards | ✔ authoritative |
| Operation ledger / status query | ✔ ledger | answers status from its ledger, falling back to plugin ledger | keeps per-operation ledger |
| Verification level | host assigns `WorkflowVerified` only after host-side evidence | reports ≤ `ContractVerified` | computes readback digest |

### 6.2 Descriptor and capabilities

- `worker_id: "cemp-autocad"`, `runtime: DotNet`, `target: AutoCad { version_hint: Some("2025") }`, `supported_platforms: [windows/x86_64]` (host `SupportedArch` has `X86_64`/`Aarch64`; AutoCAD is x64), `requires_installed_application: true`, `required_runtime_version: ".NET 8.0"` (final value M5.1), `single_flight_only: true`.
- Proposed capability ids (reverse-DNS-free snake style consistent with `validate_identifier`): `autocad.instance.list`, `autocad.document.list`, `autocad.drawing.inspect` (ReadOnly, M5.2/M5.3); `autocad.drawing.preview_change` (MutationPreview), `autocad.drawing.apply_change` (MutationApply, approval required, `NonIdempotentMutation`, `ReconciliationRequiredBeforeRetry`), `autocad.drawing.export_dxf_copy` (DeliverableExport, approval required) (M5.4). Exact ids/schemas are fixed in M5.2/M5.3.
- **Lifecycle nuance** `[U]`: M4 starts a worker and handshakes immediately, but AutoCAD may start later or earlier than the shim. The shim must therefore be `Ready` with **zero** attached instances and report `WorkerHealthStatus::Degraded { reason: "no AutoCAD instance attached" }` (or `Healthy { detail }`). M5.2 must confirm the host runtime treats `Degraded` as usable; if it does not, a tiny additive host change is required and must be called out in the M5.2 record.

### 6.3 Uncertainty and reconciliation

- Shim↔plugin pipe break during a mutation ⇒ shim returns `Uncertain` (M4 semantics), worker slot `ReconciliationRequired`.
- AutoCAD crash ⇒ in-memory ledger lost ⇒ `acknowledge_external_reconciliation` after the operator verifies (e.g. reopens the recovered drawing and inspects it) — same path as any crashed worker.
- Cancellation: a transaction on the main thread cannot be preempted safely. The plugin honors cancel **between** phases (validate → lock → transaction → commit → readback) and never aborts mid-commit; once commit begins the operation completes and reports its state truthfully (a later cancel ack says `already_committed`).
- Timeout budget must account for waiting on the main thread; defaults chosen in M5.2.

### 6.4 Verification levels and host-verifiable readback

M4 forbids workers from claiming `WorkflowVerified`. An in-memory AutoCAD edit has no on-disk artifact by itself, so:

1. The plugin performs an in-process **readback** (new transaction re-reads the touched entities and compares with the plan) → worker may claim up to `ContractVerified`, with `evidence_sha256` over the canonical readback.
2. For **host-verified** evidence, `autocad.drawing.export_dxf_copy` writes a DXF *copy* of the live database into a worker-owned **staging directory** (never over the user's drawing, never into the workspace directly). The host then hashes it and re-imports it through `cemp-dxf`, comparing against the approved plan with existing tolerances. That is genuine host-side readback and allows the **host** to record `WorkflowVerified`. It also yields the roadmap's required native-vs-headless comparison.
3. Unsaved drawings are never saved implicitly. AutoCAD apply operations leave the document dirty; saving the user's drawing is **out of scope** for M5.

Open protocol question `[U]`: the v1.0 contract has no way to tell the worker the canonical workspace root. M5 avoids needing one by using the staging-directory model above (the worker only knows its own staging dir, allocated under its allowed working root); the host performs workspace placement through existing M3/M4 transactional code. If a later feature needs the root in the worker, it requires an additive minor-version protocol change (v1.1), explicitly out of M5 scope.

### 6.5 Environment constraint

Because the host clears the worker's environment and only restores `SystemRoot/WINDIR/TEMP/TMP/SystemDrive`, the shim must not rely on `LOCALAPPDATA`/`APPDATA`/`USERNAME`. It resolves the per-user instance-record directory with the Windows Known Folder API (`SHGetKnownFolderPath`). Allowlisting a parent variable is possible (`allowlisted_parent_vars`) but unnecessary.

---

## 7. Proposed code layout (for M5.2+; nothing created now)

```
workers/autocad-dotnet/                 # new, Windows-only C# solution (not a Cargo crate)
  Cemp.AutoCad.sln
  src/
    Cemp.AutoCad.Contracts/             # net8.0: cemp.worker.ipc DTOs (hand-written, serde-compatible),
                                        #   bridge DTOs, framing, limits. No Autodesk refs.
    Cemp.AutoCad.Core/                  # net8.0: validation, planning/diff, token hashing, ledger,
                                        #   IDrawingSession interface. No Autodesk refs; CI-testable.
    Cemp.AutoCad.Worker/                # net8.0 exe: M4 stdio shim + pipe client + instance discovery
    Cemp.AutoCad.Plugin/                # net8.0-windows: IExtensionApplication, pipe server,
                                        #   main-thread dispatcher, IDrawingSession over Autodesk API.
                                        #   Needs CEMP_ACAD_REF_DIR; not built on hosted CI.
  tests/
    Cemp.AutoCad.Tests/                 # unit/contract tests for Contracts/Core/Worker against fakes
  bundle/CEMP.AutoCad.bundle/PackageContents.xml
  tools/live/                           # manual live-AutoCAD smoke scripts (never run in CI)
```

Rust side (additive, thin; nothing in `cemp-geometry`):
- `apps/cemp-mcp/src/workers/autocad.rs` — registration helper (`RegisteredWorkerSpec` for `cemp-autocad`, capability contracts, `RuntimePrerequisiteChecker` that probes the filesystem; no new crates).
- `apps/cemp-mcp/src/workflows/autocad.rs` — thin typed adaptation of worker results to `cemp-geometry`/`cemp-units` and preview/apply orchestration (M5.3–M5.4).
- `apps/cemp-mcp/src/tools.rs` + `src/lib.rs` — typed MCP tools (read-only first; mutation tools only in M5.4).
- Golden JSON fixtures shared by Rust and C# tests (`crates/cemp-adapter-api/tests/fixtures/` or `workers/autocad-dotnet/tests/fixtures/`) to keep the hand-written C# DTOs conformant with the Rust protocol.

---

## 8. Reference repository evaluation — `U-C4N/Autocad-MCP` (`[V-REF]`)

| Aspect | Finding |
|---|---|
| Identity / license | "AutoCAD MCP Pro", MIT, © 2026 Umutcan Edizsalan; Python; PyPI `autocad-mcp-pro`; 251 stars, 66 forks, last push 2026-11-06 (GitHub metadata) |
| Scale | README states 257 registered tools; very large single files (`server.py` ≈ 643 KB, `backends/com_backend.py` ≈ 484 KB, `backends/ezdxf_backend.py` ≈ 460 KB); ~7.5k tests claimed |
| Architecture | One typed tool contract, two engines: **live AutoCAD via COM (pywin32, STA executor)** and **headless via `ezdxf`**. No in-process .NET plugin. |
| Live engine | Attaches to the running AutoCAD over COM; explicit "attach only" safety in smoke harness; bound-document guard (`document_guard.py`); journal/checkpoints; atomic DXF writes; quarantine/fault barrier |
| Command surface | Exposes `system_run_command` and `system_run_lisp` guarded by a denylist; the README states in its own words that this is "a guardrail, not a security boundary" |
| Verification | Measures against a **live AutoCAD 2026 (25.1)** with smoke scripts; honest "what this release is bad at" section |
| Difference from CEMP | Python, COM, 250+ tools, convenience-first, includes raw command/LISP tools, no unit-dimension model, no versioned worker protocol, no host-enforced approvals. CEMP: Rust core, typed engineering domain, closed typed capabilities, versioned worker protocol, host-enforced approval and project revision, headless-first |

### 8.1 Reusable concepts (concepts only; no code copied)

1. **Document-binding guard**: bind operations to an explicit document identity and refuse if the active document changed; `(Name, FullName)` is not a safe identity for unsaved drawings; include application identity (HWND/PID) so a restarted AutoCAD invalidates old bindings. → adopted (§5.2).
2. **Edit counter as revision** and a preview that is refused after a hand edit. → adopted, implemented via in-process managed events instead of LISP reactors (§5.3).
3. **Measured COM pitfalls**: `RPC_E_CALL_REJECTED` while a command awaits input; COM event sinks destabilized `Documents.Add()`/`Documents.Open`; unsaved drawings have empty `FullName`. → supporting evidence against topology B1/B2 (§4).
4. **Atomic writes, checkpoints, fault barrier, journaling** patterns → already covered by CEMP's M2.4/M3.4 transaction machinery; no new adoption.
5. **Change-set preview contracts with entity fingerprints** → informs M5.4 diff design.
6. **Live-seat smoke harness with its own documents and active-document guard** → informs `tools/live/`.

### 8.2 Explicitly rejected

- `system_run_command` / `system_run_lisp` and any string-to-command path (AGENTS.md §9).
- Convenience macro tools mirroring the AutoCAD command set; 250+ tool surface (AGENTS.md §10: small, typed, verifiable operations).
- COM as the primary live transport (§4.3).
- Python runtime for AutoCAD (M7 is separate; M5 forbids Python).

### 8.3 Licensing

MIT is compatible with CEMP's licensing policy. **No code is reused in M5 planning.** If any future task copies code, the MIT notice and copyright line must be preserved in the file and a `THIRD_PARTY_NOTICES` entry added (AGENTS.md §10).

---

## 9. Risk register and unresolved questions

| ID | Risk / question | Impact | Owner | Mitigation / test |
|---|---|---|---|---|
| R1 | Autodesk's 2025/2026 update stream reportedly switches the hosted runtime from .NET 8 to .NET 10 `[S]`; deployed `net8.0-windows` plugin might break, or references to the local install may stop compiling | Plugin fails to load on updated hosts | M5.1, M5.5 | Spike on the installed 25.0.116 records the hosted TFM at runtime (`Environment.Version`); capture the two Autodesk KB articles; test load under a .NET 10 host if obtainable; plugin refuses to start (typed diagnostic) on unverified runtime; pin references in `CEMP_ACAD_REF_DIR` rather than the live install; decide single `net8.0` vs dual-target packaging |
| R2 | No .NET SDK installed; .NET 8 reaches end of support 2026-11-10 `[S]` | Cannot build; toolchain churn | M5.1 | Obtain explicit user approval to install an SDK; choose worker TFM; document in matrix |
| R3 | Main-thread marshalling semantics (`ExecuteInApplicationContext` vs idle pump) and behavior while a command/dialog is active | Deadlocks, silent hangs | M5.1, M5.2 | Spike matrix of states; typed `HOST_BUSY` refusal; no unbounded queueing; timeouts |
| R4 | SECURELOAD/TRUSTEDPATHS behavior for bundles at levels 0/1/2 and user/all-users locations | Plugin silently not loaded; or tempting users to weaken security | M5.1, M5.5 | Matrix test; documented trusted-path guidance; CEMP never edits those variables |
| R5 | Same-major-series compatibility (2025 plugin in 2026/2027) | Wrong `SeriesMax` claims | M5.1, M5.5 | Ship `SeriesMin=SeriesMax=R25.0` until evidence exists; no claim for 2026/2027 without live tests |
| R6 | Hosted `Degraded` health semantics in `WorkerRuntime` | Worker rejected when no AutoCAD is running | M5.2 | Test early; additive host change only if needed |
| R7 | Edit-tracking event coverage (undo/redo, xref, transparent commands) | Stale previews accepted | M5.4 | Defense in depth: edit counter **and** targeted-entities digest **and** DBMOD; failure-injection tests |
| R8 | Undo behavior: one CEMP apply should be one user-undoable step | Operator confusion | M5.4 | Spike an undo-group approach; document actual behavior; acceptance only on evidence |
| R9 | Pipe trust: image-path/hash pinning of the legitimate shim; client PID verification | Local confused-deputy | M5.2, M5.5 | `GetNamedPipeClientProcessId`/server PID checks, ACL current-user-only, reject remote clients, per-session random pipe name, installer-written client allowlist |
| R10 | Autodesk assemblies are proprietary; not redistributable/committable | CI cannot build plugin | M5.2 | Core/Adapter split; plugin built locally; hosted CI builds/tests Contracts+Core+Worker only (`windows-latest`) |
| R11 | C# DTO drift from Rust protocol | Handshake failures, silent schema skew | M5.2 | Shared golden JSON fixtures; round-trip tests both sides; `deny_unknown_fields` semantics mirrored |
| R12 | Cross-instance/document ambiguity | Wrong-drawing writes | M5.3, M5.4 | Explicit ids required; ambiguity refuses; active-document guard on every write |
| R13 | Windows Job Object for AutoCAD grandchildren | Orphan processes if launch is ever added | M5.5 / future | M5 is **attach-only**; shim spawns no children; launch deferred (ADR-004 §7) |
| R14 | Autodesk docs not retrievable by script; topic URLs uncaptured | Research gaps | M5.1 | Manual capture of exact topic titles/URLs during the spike; record in the matrix |
| R15 | Single AutoCAD main thread is a performance ceiling for large drawings | Timeouts on big inspections | M5.3 | Bounded responses (pagination, entity caps), streaming progress events, size limits |
| U1 | Exact `TargetFramework` of the shipped `acmgd/acdbmgd/accoremgd` | Reference assembly choice | M5.1 | Inspect metadata with a build tool once an SDK exists |
| U2 | `Database.FingerprintGuid` / `VersionGuid` semantics | Optional context-token inputs | M5.1 | Probe |
| U3 | LT/vertical product detection and refusal text | Wrong-product loads | M5.1/M5.5 | Product-id check at plugin init |
| U4 | Whether `DxfOut` output matches headless import semantics (precision, versions, polyline conversion) | Native-vs-headless comparison validity | M5.4/M5.5 | Dedicated consistency tests with documented tolerance |
| U5 | AutoCAD 2026/2027 availability for testing | Compatibility claims | M5.5 | Matrix marks untested versions "Not verified" |

---

## 10. Conclusions

1. The managed API cannot be driven from an external process; the only reliable owner of managed calls is an **in-process plugin**.
2. COM/ActiveX is fragile (measured by the reference project), command-string-prone, and requires GetActiveObject re-implementation on .NET 8; it is not a good transport for a closed typed contract.
3. A **stdio shim + in-process plugin over a current-user named pipe** preserves every M4 guarantee unchanged, keeps AutoCAD user-owned, and confines new trust to one small, testable bridge.
4. The first spike must settle toolchain (no SDK present), main-thread marshalling, hosted-runtime/TFM stability (.NET 8 → .NET 10 risk), and SECURELOAD behavior **before** any bridge code is written.
5. All previously deferred M4 items for AutoCAD (application-specific reconciliation, process-tree handling) are explicitly dispositioned in the plan: reconciliation via plugin ledger + host-verified DXF copy; process-tree handling unnecessary while M5 is attach-only.
