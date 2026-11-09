# ADR-004: AutoCAD Native Integration — Stdio Worker Shim + In-Process .NET Plugin

**Status:** PROPOSED for M5 (`M5.1`–`M5.5`). Becomes ACCEPTED only when the M5.1 spike confirms the assumptions listed in §8; any contradicted assumption requires an amendment to this ADR before M5.2 starts.
**Date:** 2026-11-09
**Target:** M5 AutoCAD native integration (first compatibility target: AutoCAD 2025, R25.0)
**Supporting research:** [autocad-integration-research.md](../architecture/autocad-integration-research.md)
**Builds on:** [ADR-001](ADR-001-headless-dxf-geometry-engine.md), [ADR-003](ADR-003-worker-runtime-and-ipc.md)

---

## 1. Context

AutoCAD's managed .NET API only executes inside `acad.exe`. The M4 runtime launches, supervises, and talks to **child processes over stdio** with the versioned `cemp.worker.ipc` v1.0 protocol. A plugin loaded inside AutoCAD is not a child of CEMP, and its stdio is not reachable. The decision must connect the two without:

- exposing arbitrary AutoCAD commands, LISP, scripts, shell, or Python;
- weakening M4's registry, containment, environment-isolation, approval, revision, timeout, and reconciliation guarantees;
- coupling `cemp-geometry` or any Rust domain crate to Autodesk types;
- displacing headless DXF where it already works.

Alternatives and the full comparison are in the research document §4.

## 2. Decision

Adopt **Topology C**:

```
MCP client ─► cemp-mcp (Rust) ──stdio, cemp.worker.ipc v1.0──► Cemp.AutoCad.Worker.exe (shim, .NET)
                                                                     │  named pipe, current user only,
                                                                     │  JSON Lines, typed bridge protocol
                                                                     ▼
                                              acad.exe ► Cemp.AutoCad.Plugin.dll (from a .bundle, in-process)
                                                          main-thread dispatcher ► DocumentLock ► Transaction
```

1. **Shim** (`Cemp.AutoCad.Worker`): a normal M4 worker registered in `WorkerRegistry` (`worker_id = "cemp-autocad"`, `WorkerRuntime::DotNet`, `ApplicationTarget::AutoCad`). It references **no Autodesk assemblies**. It terminates `cemp.worker.ipc` v1.0 toward the host and translates **only a closed, versioned set of capability ids** into bridge requests.
2. **Plugin** (`Cemp.AutoCad.Plugin`): a managed assembly deployed as an Autodesk **`.bundle`** (`PackageContents.xml`, loaded at AutoCAD startup). It runs a pipe server on background threads and executes every request on AutoCAD's main thread under an explicit `DocumentLock` and a single database `Transaction` per consequential operation.
3. **Bridge protocol**: JSON Lines over a Windows named pipe, same framing and size limits as M4 (default 1 MiB frame, 16 MiB hard ceiling), `deny_unknown_fields`, closed command enumeration, typed per-command argument schemas. There is **no** generic "run command/LISP/script/code" message and no code path in the plugin that converts a string into an AutoCAD command.
4. **AutoCAD is user-owned.** M5 is **attach-only**: CEMP never launches, closes, or kills AutoCAD.
5. **M4 is unchanged** unless M5.2 proves a minimal additive change necessary (see §8, item A6); any such change is documented in the M5.2 acceptance record.

## 3. Rejected alternatives (summary)

| Option | Reason rejected |
|---|---|
| A. Plugin-only with the host connecting straight to the pipe | Requires a second, non-spawned worker category in M4; M4's launcher containment, env isolation, restart/kill/reap semantics would not apply to the endpoint. |
| B1. External COM/ActiveX worker only | COM calls are rejected while AutoCAD is busy or awaiting command input (measured by the reference project); COM event handling destabilized sessions in its measurements; `GetActiveObject` is absent in .NET 8 so ROT access must be hand-written; COM command execution is an arbitrary-command surface; managed API (transactions, `DocumentLock`) is unavailable. |
| B2. COM discovery/launch + plugin | Adds COM fragility for discovery that a plugin-written instance record does not need; making COM the plugin transport would require COM registration or command strings. |
| D. `accoreconsole.exe` headless | Not a live-session integration; not present on the verified local install. May be evaluated later as a **separate** capability. |
| E. Cloud Design Automation | Network/credential dependency contradicts the local deterministic model. |
| Registry demand-loading / manual `NETLOAD` | Registry writes per version/product id; `NETLOAD` is session-only. Used only inside the M5.1 spike. |

## 4. Process ownership, lifecycle, and instance model

- The host owns and supervises the **shim** through the existing `ManagedWorkerProcess`/`WorkerRuntime` (start, handshake, health, restart bounds, graceful shutdown, kill, reap).
- The shim reaches `Ready` even when **no AutoCAD instance exists**; health reports `Degraded { reason }`/`Healthy { detail }` accordingly (M5.2 confirms host acceptance; §8 A6).
- **Instance discovery:** at plugin initialization the plugin writes an *instance record* (PID, process start time UTC, `acad.exe` image path, product/series version, hosted runtime, pipe name, plugin and bridge versions) to a per-user directory resolved with the Windows Known Folder API (the host's `env_clear()` removes `LOCALAPPDATA`). The record contains **no secrets**. The shim treats a record as valid only if the PID is alive, its start time matches, the process image path is the expected `acad.exe`, and the pipe server's PID (`GetNamedPipeServerProcessId`) equals the recorded PID. Stale records are ignored and reported, never trusted.
- **Selection:** operations carry explicit `instance_id` (PID + start time) and `document_id`. With exactly one valid instance the shim may default; with more than one it **refuses** (`AMBIGUOUS_INSTANCE`). It never guesses.
- Plugin removal/AutoCAD exit ⇒ the pipe closes ⇒ in-flight consequential operations become `Uncertain` (M4 semantics).

## 5. Security model

1. **Closed command set.** The bridge accepts only enumerated capability ids defined in this ADR's successors (M5.2/M5.3/M5.4 schemas). Unknown ids, unknown fields, oversize frames, and malformed JSON are rejected with typed errors and audited.
2. **Pipe hardening (required):** per-session random pipe name; current-user-only access control; remote clients rejected; single concurrent client; server verifies the client PID/image path against the shim installed in the CEMP trusted executable root; client verifies the server PID against the instance record; no secrets on disk.
3. **Defense in depth on approvals.** The host remains authoritative (scope, `approved`, project id/revision). The shim re-checks `approved` for consequential capabilities. The plugin independently re-verifies the **preview token** and the **drawing context** before touching the database.
4. **No arbitrary execution.** No `SendCommand`/`SendStringToExecute`/`ExecuteCommand`, LISP evaluation, script host, reflection-by-name, shell, Python, or dynamic code loading appears in the shim or plugin. A repository test greps for the forbidden API names (M5.2 negative tests).
5. **AutoCAD security settings are never modified.** CEMP never changes `SECURELOAD`, `TRUSTEDPATHS`, `DEMANDLOAD`, or registry autoload keys. If AutoCAD blocks the plugin, the failure is reported with guidance.
6. **Threat model boundary.** Same-user malicious software is out of scope (it can already automate AutoCAD through COM). The bridge defends against other users/sessions, remote access, accidental or malformed clients, and agent-supplied input.
7. **Supply chain.** Plugin and worker are Authenticode-signed in M5.5; the bundle manifest pins the supported `Series` range; Autodesk assemblies are referenced from a local directory (`CEMP_ACAD_REF_DIR`) and never committed.

## 6. Correctness and data-integrity rules

1. **Preview → approval → apply → readback** for every consequential operation. Preview is a read-only plan (`MutationPreview`). Apply (`MutationApply`) requires host-verified approval and a preview token that binds: instance identity, document identity, canonical drawing-context hash, canonical operation list, protocol version, and plugin version (same style as the M3.5.2 `sha256:<hex>` tokens).
2. **Drawing context** replaces "revision" for drawings: `{instance, document_id, full_name, insunits, edit_counter, targeted_entities_digest}`. CEMP project revision/ID preconditions remain enforced by the host exactly as today. Any context mismatch ⇒ `STALE_DRAWING_CONTEXT` with **zero** mutation.
3. **Write scope:** writes only to the active document that matches the previewed `document_id`; otherwise `ACTIVE_DOCUMENT_CHANGED`, no mutation. Reads may target any open document.
4. **Transactions:** one `DocumentLock` + one `Transaction` per apply; any exception aborts the transaction; commit is the point of no return; cancellation is honored only before commit begins.
5. **Readback and evidence:** the plugin re-reads touched entities in a new transaction and compares with the plan (worker may claim at most `ContractVerified`). Host-verified evidence comes from `autocad.drawing.export_dxf_copy`: a DXF copy written to a worker-owned **staging** directory (never over the user's drawing), then hashed and re-imported by `cemp-dxf` and compared against the plan; the **host** may then record `WorkflowVerified`. The user's drawing is **never saved implicitly**.
6. **Units:** the plugin returns raw coordinates plus declared `INSUNITS`; **unit conversion happens in Rust** using existing `cemp-units`/`cemp-dxf` mappings; unitless drawings need an explicit override; unknown units are errors.
7. **Geometry scope:** planar LINE, CIRCLE, ARC, LWPOLYLINE (matching headless). Everything else is reported with handle/type/layer as unsupported; nothing is silently flattened or dropped. Model space only until a later milestone.
8. **Identity:** every reported entity carries `{document_id, handle, type, layer}`; Rust derives collision-resistant source entity ids with the M3.5.1.1 scheme.
9. **No silent success:** failure to bind, inspect, lock, commit, read back, or export must not return a success state.

## 7. Scope boundaries and deferrals

In M5: attach-only; read-only inspection; a bounded set of mutations (create layer, create supported entities, reassign entity layer); host-verified DXF-copy export; bundle deployment; failure injection; compatibility matrix.

Explicitly **out of M5**: launching or closing AutoCAD; saving or overwriting the user's drawing; erase/purge/delete-layer (Destructive); blocks/xrefs/hatch/text/dimensions/3D/OCS; paper space writes; non-active-document writes; verticals (Civil 3D etc.) and AutoCAD LT; COM automation (any use requires a separate ADR amendment and explicit approval); SAP2000; Python; Core Console; cloud automation; workspace-root protocol changes (v1.1).

Windows Job Objects for AutoCAD grandchildren (deferred by ADR-003) are **not needed** while M5 is attach-only and the shim spawns no children; they become mandatory if launch is ever added.

## 8. Assumptions that M5.1 must confirm (ADR acceptance gate)

| # | Assumption | Fallback if false |
|---|---|---|
| A1 | A `net8.0-windows` plugin loads in the installed AutoCAD 2025 (25.0.116, hosted `net8.0` verified in `acdbmgd.runtimeconfig.json`) from a `.bundle` with default security settings | Document required TRUSTEDPATHS guidance; amend deployment (§5) |
| A2 | Main-thread execution from a pipe-driven dispatcher is reliable when AutoCAD is idle, and a typed `HOST_BUSY` refusal is achievable while a command/dialog is active | Switch dispatcher mechanism; if neither works, amend ADR (an out-of-process fallback is **not** assumed viable) |
| A3 | Managed `Database` events provide a sufficient edit signal to detect hand edits between preview and apply | Rely on `targeted_entities_digest` + DBMOD only; tighten write scope |
| A4 | The hosted runtime stays compatible for the plugin across the 2025 update stream (including a possible .NET 10 move) | Dual-target packaging or refuse-to-start diagnostic; amend ADR |
| A5 | A DXF copy from the live database imports through `cemp-dxf` with documented tolerance for supported entities | Restrict host-verified readback to entity types proven equivalent |
| A6 | `WorkerRuntime` accepts a worker that is `Ready` with `Degraded` health and zero attached instances | Minimal additive host change, documented in M5.2 |
| A7 | .NET SDK installation is approved by the user | M5 cannot start implementation; blocked state recorded |

## 9. Consequences

- **Positive:** no change to M4 trust model; AutoCAD never owned or killed by CEMP; no COM and no command strings; testable Core library; clean future path to other AutoCAD versions by swapping the plugin only.
- **Negative:** two components and one pipe to version, sign, and deploy; extra hop; Windows-only; the plugin cannot be compiled on hosted CI without proprietary Autodesk assemblies (mitigated by the Core/Adapter split in the research document §7: CI builds and tests Contracts, Core, and Worker on `windows-latest`; the Autodesk-facing adapter is built and live-tested locally).
- **Neutral:** `cemp-adapter-api` and the existing contracts stay unchanged; new capability ids and schemas are additive.

## 10. Verification plan

Per-submilestone tests are listed in [ROADMAP.md](../../ROADMAP.md) (M5.1–M5.5). The ADR is considered accepted only after the M5.1 acceptance record shows A1–A7 resolved with live evidence; M5 is complete only after M5.5 records version-scoped live results and an explicit CI status.
