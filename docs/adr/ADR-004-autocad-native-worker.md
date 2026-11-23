# ADR-004: AutoCAD Native Integration â€” Stdio Worker Shim + In-Process .NET Plugin

**Status:** ACCEPTED (confirmed by M5.1 live compatibility spike on 2026-11-09; see [M5.1 Acceptance Record](../milestones/autocad-sdk-compatibility-acceptance-m5.1.md) and [AutoCAD Compatibility Matrix](../architecture/autocad-compatibility-matrix.md)).
**Date:** 2026-11-09
**Target:** M5 AutoCAD native integration (live-verified compatibility target: AutoCAD 2027, R26.0, `.NET 10.0.14`)
**Supporting research:** [autocad-integration-research.md](../architecture/autocad-integration-research.md), [AUTOCAD-MCP-EVALUATION.md](../research/AUTOCAD-MCP-EVALUATION.md)
**Builds on:** [ADR-001](ADR-001-headless-dxf-geometry-engine.md), [ADR-003](ADR-003-worker-runtime-and-ipc.md)

---

## 1. Context

AutoCAD's managed .NET API only executes inside `acad.exe`. The M4 runtime launches, supervises, and talks to **child processes over stdio** with the versioned `cemp.worker.ipc` v1.0 protocol. A plugin loaded inside AutoCAD is not a child of CEMP, and its stdio is not reachable. The decision must connect the two without:

- exposing arbitrary AutoCAD commands, LISP, scripts, shell, or Python;
- weakening M4's registry, containment, environment-isolation, approval, revision, timeout, and reconciliation guarantees;
- coupling `cemp-geometry` or any Rust domain crate to Autodesk types;
- displacing headless DXF where it already works.

Alternatives and the full comparison are in the research document Â§4.

---

## 2. Decision

Adopt **Topology C**:

```
MCP client â”€â–º cemp-mcp (Rust) â”€â”€stdio, cemp.worker.ipc v1.0â”€â”€â–º Cemp.AutoCad.Worker.exe (shim, .NET 10 LTS)
                                                                     â”‚  named pipe, current user only,
                                                                     â”‚  JSON Lines, typed bridge protocol
                                                                     â–¼
                                              acad.exe â–º Cemp.AutoCad.Plugin.dll (from a .bundle, in-process)
                                                          main-thread dispatcher â–º DocumentLock â–º Transaction
```

1. **Shim** (`Cemp.AutoCad.Worker`): a normal M4 worker registered in `WorkerRegistry` (`worker_id = "cemp-autocad"`, `WorkerRuntime::DotNet`, `ApplicationTarget::AutoCad`). It references **no Autodesk assemblies**. It runs as an independent process managed by M4 over stdio and targets **`.NET 10` LTS (`net10.0`)**, decoupling worker process lifecycle and support longevity (supported through Nov 2028) from the AutoCAD host runtime. It translates **only a closed, versioned set of capability ids** into bridge requests.
2. **Contracts & Core** (`Cemp.AutoCad.Contracts`, `Cemp.AutoCad.Core`): reference **no Autodesk assemblies**. Target `netstandard2.0` (or multi-target `net8.0;net10.0`), allowing shared consumption across the .NET 10 worker shim and the host-specific plugin.
3. **Plugin** (`Cemp.AutoCad.Plugin`): a managed assembly deployed as an Autodesk **`.bundle`** (`PackageContents.xml`, loaded at AutoCAD startup). It targets the runtime hosted by AutoCAD (`net8.0-windows` for base/pre-2025.1.4 builds, `net10.0-windows` for 2025.1.4+ and 2026.1.2+). It runs a pipe server on background threads and dispatches every operation to AutoCAD's main execution thread under an explicit `DocumentLock` and a single database `Transaction` per consequential operation.
4. **Bridge protocol**: JSON Lines over a Windows named pipe, matching M4 framing and size limits (default 1 MiB frame, 16 MiB ceiling), `deny_unknown_fields`, closed command enumeration, typed per-command schemas, and a session handshake nonce. There is **no** generic "run command/LISP/script/code" message and zero code paths in the plugin that convert a string into an AutoCAD command.
5. **AutoCAD is user-owned.** M5 is **attach-only**: CEMP never launches, closes, or kills AutoCAD.
6. **M4 host runtime is unchanged** unless M5.2 proves a minimal additive change necessary (see Â§8, item A6); any such change will be documented in the M5.2 acceptance record.

---

## 3. Rejected alternatives (summary)

| Option | Reason rejected |
|---|---|
| A. Plugin-only with host connecting straight to the pipe | Requires a second, non-spawned worker category in M4; M4's launcher containment, env isolation, restart/kill/reap semantics would not apply to the endpoint. |
| B. External COM/ActiveX worker (`AutoCAD.Application`) | Rejection is **not** due to an absence of typed interfaces (ActiveX exposes typed COM objects), but due to fundamental engineering and safety boundaries: (1) out-of-process COM calls fail with `RPC_E_CALL_REJECTED` whenever AutoCAD is busy, awaiting user command prompt input, or displaying modal dialogs; (2) ActiveX COM lacks `DatabaseServices.TransactionManager` and `DocumentLock` control, preventing atomic multi-entity mutations and clean rollback; (3) subscribing to COM event sinks destabilized AutoCAD sessions in reference benchmarks (`RPC_E_SERVERFAULT` and corrupted `Documents.Add()`); (4) `Marshal.GetActiveObject` is removed in modern .NET, requiring custom ROT P/Invoke. |
| D. `accoreconsole.exe` headless | Not a live-session integration; not present on the verified local install. May be evaluated later as a separate batch capability. |
| E. Cloud Design Automation (APS) | Network and credential dependency contradicts the local deterministic platform model. |
| Registry demand-loading / manual `NETLOAD` | Registry writes per version/product id; `NETLOAD` is session-only. Used only inside the M5.1 throwaway spike. |

---

## 4. Process ownership, lifecycle, and instance model

- The host owns and supervises the **worker shim** through `ManagedWorkerProcess`/`WorkerRuntime` (spawn, handshake, health, restart bounds, graceful shutdown, kill, reap).
- The shim reaches `Ready` even when **no AutoCAD instance exists**; health reports `Degraded { reason }`/`Healthy { detail }` accordingly (M5.2 confirms host acceptance; Â§8 A6).
- **Instance discovery:** At plugin initialization, the plugin writes an *instance record* (PID, process creation time UTC filetime, `acad.exe` image path, product/series version, hosted runtime, pipe name, plugin/bridge versions, and a 32-byte cryptographically random session handshake nonce) to `%LOCALAPPDATA%\cemp\autocad\instances\` (resolved via Windows Known Folder API). The record contains no credentials.
- **Identity validation:** The shim treats a record as valid only if: (1) PID is alive; (2) process creation time matches (preventing PID recycling attacks); (3) process image path (`QueryFullProcessImageName`) resolves to a trusted `acad.exe` binary; and (4) the connected named pipe server PID (`GetNamedPipeServerProcessId`) strictly equals the recorded PID.
- **Selection:** Operations carry explicit `instance_id` (PID + start time) and `document_id`. If more than one AutoCAD instance is running, the shim **refuses** execution (`AMBIGUOUS_INSTANCE`) unless explicitly targeted.
- AutoCAD termination or plugin unload closes the pipe; in-flight consequential operations transition to `Uncertain` (M4 semantics).

---

## 5. Security model and threat boundary

1. **Threat Model Boundary:** Malicious software running under the **same user account and same interactive desktop session** is explicitly outside the threat model. On Windows, any process running in the same desktop session has equivalent user privileges: it can send window messages, automate AutoCAD via COM, read user profile files, or attach debuggers. Claiming protection against same-user desktop malware is false security.
2. **Threat Model Scope:** The bridge defends against remote/network access, other local users or service accounts on multi-user systems, accidental cross-session collisions, stale PID reuse, and unauthorized local processes.
3. **Pipe Hardening & Authentication:**
   - Named pipe created with `PipeOptions.CurrentUserOnly` and restrictive Windows security descriptors limiting access to current user SID and Administrators. Remote connections are blocked.
   - Per-session cryptographically random pipe name (`\\.\pipe\cemp-acad-{guid}`).
   - Client identity check: plugin calls Win32 `GetNamedPipeClientProcessId` and verifies image path points to the trusted CEMP worker executable in the canonical installation directory. (Image path verification is a sanity check, not a cryptographic boundary).
   - Handshake nonce: the first frame sent over the pipe must be a `bridge_handshake` presenting the 32-byte session nonce from the instance record.
4. **Closed Command Set:** The bridge accepts only enumerated capability ids defined in M5.2â€“M5.4 schemas. Unknown ids, unknown fields, oversize frames, and malformed JSON are rejected with typed errors and audited.
5. **No Arbitrary Execution:** Zero `SendCommand`, `SendStringToExecute`, `ExecuteCommand`, LISP evaluation, script execution, reflection-by-name, shell, Python, or dynamic code loading. A repository test greps for forbidden API names (M5.2 negative tests).
6. **AutoCAD Security Integrity:** CEMP never modifies `SECURELOAD`, `TRUSTEDPATHS`, `DEMANDLOAD`, or registry autoload keys. If AutoCAD blocks the plugin under strict security settings, the failure is reported with user guidance.

---

## 6. Correctness and data-integrity rules

1. **Preview â†’ Approval â†’ Apply â†’ Readback:** Preview is a read-only plan (`MutationPreview`). Apply (`MutationApply`) requires host-verified approval and a cryptographic preview token binding instance identity, document identity, drawing-context hash, canonical operation list, protocol version, and plugin version.
2. **Drawing Context Freshness:** Drawing context tracks `{instance, document_id, full_name, insunits, edit_counter, targeted_entities_digest}`. CEMP project revision preconditions remain enforced by the host. Any context mismatch rejects apply with `STALE_DRAWING_CONTEXT` and zero mutations.
3. **Active Document Write Scope:** Writes are accepted only when targeting the currently active document matching the previewed `document_id`. Tab switches between preview and apply abort with `ACTIVE_DOCUMENT_CHANGED`.
4. **Transaction Rollback:** All mutations execute inside `using (doc.LockDocument())` and a single `using (Transaction tr = db.TransactionManager.StartTransaction())`. Any exception aborts the transaction, leaving drawing state untouched.
5. **Evidence & Verification Levels:** Plugin in-process readback confirms entity state and claims up to `VerificationLevel::ContractVerified`. For `VerificationLevel::WorkflowVerified`, `autocad.drawing.export_dxf_copy` exports a DXF copy to a worker-owned staging directory; the Rust host re-imports the DXF via `cemp-dxf` and verifies entities against the plan. The user's drawing is **never saved implicitly**.
6. **Units & Geometry:** Raw coordinates and declared `INSUNITS` are returned to Rust; **unit conversion happens exclusively in Rust**. Supported geometry is restricted to planar LINE, CIRCLE, ARC, and LWPOLYLINE. All unsupported entity types are reported explicitly with handles and layersâ€”never silently dropped.

---

## 7. Scope boundaries and deferrals

In M5: attach-only; read-only inspection; bounded mutations (create layer, create supported entities, reassign layer); host-verified DXF-copy export; bundle packaging; failure-injection verification; compatibility matrix.

Explicitly **out of M5**: launching or terminating AutoCAD; saving or overwriting the user's drawing file; erase/purge/delete-layer (Destructive); blocks/xrefs/hatch/text/dimensions/3D/OCS; paper space writes; non-active-document writes; verticals (Civil 3D, Mechanical) and AutoCAD LT; COM automation; SAP2000; Python; Core Console; cloud automation.

Windows Job Objects for AutoCAD grandchildren (deferred by ADR-003) are **not needed** while M5 is attach-only; they become mandatory if launching AutoCAD is ever evaluated in future milestones.

---

## 8. Assumptions confirmed by M5.1 (ADR acceptance record)

| # | Assumption | M5.1 Disposition |
|---|---|---|
| A1 | A managed plugin loads in AutoCAD from an Autoloader `.bundle` and via `NETLOAD` | **Confirmed (AutoCAD 2027 R26.0, 26.0.60.0.0):** Default `SECURELOAD = 1` requires unsigned plugin paths outside Program Files to be listed in `TRUSTEDPATHS` (with Windows `\` separators). CEMP never alters `SECURELOAD` or `TRUSTEDPATHS` automatically; user guidance is documented. |
| A2 | Main-thread dispatching is empirically proven: thread identity verified, idle dispatch reliable, and immediate typed `HOST_BUSY` rejection achieved during active commands (`CMDACTIVE > 0`) and modal dialogs; zero API calls on pipe thread | **Confirmed:** Main thread is `MainThreadId = 2` with `Autodesk.AutoCAD.Runtime.SynchronizationContext`. Background pipe servers must run on thread-pool threads (`ConfigureAwait(false)`) and dispatch via `Application.Idle` / `SynchronizationContext` with `CMDACTIVE > 0` / `!Application.IsQuiescent` `HOST_BUSY` guard. |
| A3 | Managed `Database` events provide a sufficient edit signal to detect user hand edits between preview and apply | **Confirmed:** `ObjectAppended`, `ObjectModified`, and `ObjectErased` fire reliably. Additionally, opening `ModelSpace` `ForWrite` sets `DBMOD = 1` even if `Transaction.Abort()` is called; therefore read-only inspection (M5.3) and `preview_change` (M5.4) must strictly use `OpenMode.ForRead`. |
| A4 | The worker shim and plugin target `.NET 10 LTS` cleanly against the installed `.NET 10.0.403` SDK and AutoCAD 2027 `R26.0` (`.NETCoreApp,Version=v10.0`) | **Confirmed:** `acdbmgd.dll` and `accoremgd.dll` (`26.0.60.0.0`) target `.NETCoreApp,Version=v10.0`. Referencing only `acdbmgd.dll` and `accoremgd.dll` allows the plugin to load in both `acad.exe` and `accoreconsole.exe`. |
| A5 | A DXF copy exported from the live database re-imports through `cemp-dxf` within documented tolerances for supported entities | **Confirmed:** `Database.DxfOut(..., 16, DwgVersion.AC1027)` exported an `81,320`-byte ASCII DXF containing the exact modelspace `LWPOLYLINE`, `LINE`, and `CIRCLE` entities. |
| A6 | `WorkerRuntime` accepts a worker that is `Ready` with `Degraded` health and zero attached instances | **Confirmed:** `WorkerRuntime::start_worker` transitions to `Ready` with `WorkerHealthStatus::Degraded`. |
| A7 | .NET SDK installation is approved by the user | **Confirmed:** `.NET SDK 10.0.403` installed at `C:\Program Files\dotnet\sdk\10.0.403`. |

---

## 9. Consequences

- **Positive:** M4 trust model preserved unchanged; AutoCAD is never owned or terminated by CEMP; no COM and no command-string execution; independent .NET 10 LTS worker shim avoids .NET 8 support cliff; testable Core library.
- **Negative:** Two components and one pipe to version, sign, and deploy; extra hop; Windows-only; in-process plugin cannot compile on hosted CI without proprietary Autodesk assemblies (mitigated by Core/Adapter split: CI builds Contracts, Core, and Worker on `windows-latest`; Autodesk-facing plugin is built and tested locally).
- **Neutral:** `cemp-adapter-api` protocol v1.0 remains unchanged; new capability schemas are additive.

---

## 10. Verification plan

Per-submilestone tests are defined in [ROADMAP.md](../../ROADMAP.md) (M5.1â€“M5.5). ADR-004 is accepted only after the M5.1 acceptance record confirms assumptions A1â€“A7 with live evidence.
