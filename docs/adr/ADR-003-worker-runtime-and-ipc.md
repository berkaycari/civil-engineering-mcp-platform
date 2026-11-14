# ADR-003: Versioned Worker Runtime and Process IPC Boundary

**Status:** Accepted for M4 (`M4.1`, `M4.2`, `M4.3`, `M4.4`)  
**Date:** 2026-11-09  
**Target:** M4 Worker Runtime and Process Infrastructure (Foundation for M5 AutoCAD .NET, M6 SAP2000 CSI OAPI, and M7 Python Engineering Workers)  
**Roadmap Alignment Note (2026-11-14):** Subsequent roadmap revisions assigned **M6** to RFEM 6 (see [ADR-005](ADR-005-rfem-6-integration-strategy.md)), **M7** to Rust-first Primavera P6 & CPM Scheduling (see [ADR-006](ADR-006-primavera-p6-and-schedule-domain-strategy.md), zero Python worker dependency), **M8** to the Python Engineering Worker Runtime, **M9** to CSI SAP2000, and **M10** to CSI ETABS. The M4 worker runtime decisions below remain unchanged.

---

## 1. Context

CEMP's Rust core owns the engineering domain model, physical units, geometry, DXF/XLSX workflows, project revisions, artifact manifests, and MCP tool surface. Future milestones integrate platform- and runtime-specific engineering environments:

- **M5:** AutoCAD native C#/.NET Windows worker.
- **M6:** SAP2000 CSI OAPI C#/.NET 8 (or Python `comtypes`) Windows worker.
- **M7:** Isolated Python scientific/engineering worker.

Embedding Python, .NET CLR, or COM apartment threading directly inside the `cemp-mcp` host process would couple the deterministic Rust server to external runtime crashes, STA message-pump deadlocks, environment pollution, and arbitrary script execution risks. Conversely, spawning external processes without a formal contract, trusted registry, or state reconciliation model risks silent state corruption when a worker hangs or crashes mid-mutation.

---

## 2. Decision

### 2.1 Crate and Module Boundary

1. **`crates/cemp-adapter-api` (`cemp_adapter_api::protocol`):**
   - Owns the language-agnostic, versioned protocol data structures, capability contracts, handshake negotiation logic, operation state model, and JSON Lines frame validation.
   - Depends **only** on `serde`, `serde_json`, and `thiserror`. It has zero dependencies on `tokio`, OS process handles, COM, .NET, Python, or CAD/CAE SDKs.
   - Preserves the M1 baseline types (`AdapterContract`, `Capability`, `WorkerRequest`, `WorkerResponse`, `OperationStatus`) for backward serialized compatibility while requiring the M4 versioned envelopes (`WorkerMessageEnvelope`) for all live worker IPC.
2. **`apps/cemp-mcp/src/workers/`:**
   - Owns the host-side runtime (`WorkerRegistry`, `ManagedWorkerProcess`, `WorkerRuntime`, `WorkerAuditLog`).
   - Uses existing workspace dependencies (`tokio`, `serde`, `serde_json`, `thiserror`, `chrono`, `uuid`) without introducing any new third-party crates.
   - No generic MCP process-spawning, shell-execution, or arbitrary worker payload tool is exposed on `CempServer`. Future application-specific MCP tools (M5–M7) will invoke `WorkerRuntime` internally through bounded domain adapters.

### 2.2 Versioned JSON Lines Protocol (`cemp.worker.ipc` v1.0)

- **Framing:** UTF-8 JSON Lines over child `stdin` and `stdout` (`\n`-delimited, one complete `WorkerMessageEnvelope` per line).
- **Strict Stream Separation:** `stdout` is reserved exclusively for `WorkerMessageEnvelope` JSON Lines frames. `stderr` is drained asynchronously into a bounded ring buffer (`max_stderr_lines`) for diagnostics and never mixed with `stdout`.
- **Bounded Allocation:** The host line reader (`read_bounded_line`) enforces `max_frame_bytes` (default 1 MiB, hard ceiling 16 MiB) during incremental buffer reads before string conversion or JSON parsing, preventing unbounded memory allocation from a misbehaving child process that writes data without newlines.
- **Version Negotiation:**
  - Every envelope carries `ProtocolVersion { protocol_id: "cemp.worker.ipc", major, minor, patch, revision_meta }`.
  - Handshake negotiates `ProtocolVersionRange { protocol_id, major, min_minor, max_minor }`. Major versions must match (`1 == 1`), minor ranges must overlap (selecting the highest mutually supported minor version), and all worker `required_features` must be supported by the host.
  - Core protocol structures use `#[serde(deny_unknown_fields)]`. Unknown required extensions (`required_extensions`) are rejected before capability execution, while optional `extensions` are preserved as non-semantic metadata.

### 2.3 Dual Identifier Model (`operation_id` vs `correlation_id`)

- `operation_id`: Stable identity of a logical engineering operation across request, progress notifications, cancellation, and post-timeout status reconciliation.
- `correlation_id`: Unique identity of an individual IPC request/response exchange (e.g., `OperationRequest` -> `OperationResponse`, `CancellationRequest` -> `CancellationAck`, `OperationStatusQuery` -> `OperationStatusResponse`).
- Envelopes for operation-scoped messages must include both IDs, and validation rejects envelopes where `operation_id == correlation_id` or where `operation_id` is missing.

### 2.4 Trusted Registry, Containment, and Environment Isolation

- **Registry-Only Spawning:** `ManagedWorkerProcess` and `WorkerRuntime` can only launch workers registered in `WorkerRegistry`.
- **Path Containment:** Executable paths and working directories must resolve inside canonical `trusted_executable_roots` and `allowed_working_roots`. Relative path traversal (`..`) and symlink/Windows junction escapes (`ContainmentEscape`) are rejected.
- **No Shell or Script Invocation:** Worker processes are spawned directly via `tokio::process::Command` with a fixed argument vector (`fixed_args`). Shell binaries (`cmd.exe`, `powershell.exe`, `sh`, `bash`, etc.), Windows batch/script extensions (`.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`), and inline evaluation flags (`/c`, `-c`, `-Command`, `-EncodedCommand`, `--eval`, `exec(`, `eval(`) are forbidden.
- **Environment Isolation:** `cmd.env_clear()` is always called before spawning. `EnvironmentPolicy` rejects `inherit_parent_env = true` and blocks dynamic-loader/startup-hook variables (`LD_PRELOAD`, `DYLD_INSERT_LIBRARIES`, `PYTHONPATH`, `DOTNET_STARTUP_HOOKS`, etc.). Values in `fixed_env` are redacted in `Debug` formatting and never written to audit logs.

### 2.5 Capability Intersection, Permission Authority, and Verification Ceiling

- During handshake, the effective capability set is computed as the intersection of:
  1. The host registry's `allowed_capabilities`.
  2. The worker's advertised `capabilities` in `WorkerHello`.
  3. The current host `PlatformConstraint` (`os`/`arch`).
- Any unregistered capability, duplicate capability, permission escalation, approval weakening, schema mismatch, or retry-policy weakening in `WorkerHello` aborts the handshake and faults the worker.
- Before dispatching an operation, the host verifies `permission_scope_satisfies`, mandatory `approved == true` for consequential scopes (`MutationApply`, `Destructive`, `DeliverableExport`), and workspace `cemp_project.json` revision/ID preconditions.
- Workers cannot self-report `VerificationLevel::WorkflowVerified` or `VerificationLevel::EngineeringChecked`; those levels require host disk readback verification or independent engineering review.

### 2.6 Timeout, Cancellation, Uncertainty, and Reconciliation

- When an operation exceeds `timeout_ms`, the host sends `CancellationRequest` and waits up to `cancellation_grace_timeout_ms` for `CancellationAck`.
- If a worker times out, ignores cancellation, or crashes while executing a capability that may mutate external state or run an analysis (`timeout_produces_uncertainty() == true`), the operation outcome is recorded as `OperationState::Uncertain` (`reconciliation_required = true`), and the worker slot transitions to `WorkerLifecycleState::ReconciliationRequired`.
- While a worker is in `ReconciliationRequired`, new operations and automatic restarts are blocked until the uncertain operation is resolved via `reconcile_operation` (which requires a 64-hex `evidence_sha256` digest for mutations claiming `Succeeded`) or explicit `acknowledge_external_reconciliation`.
- No timed-out or crashed operation is ever automatically replayed.

---

## 3. Known Limitations

1. **Grandchild Process Trees:** `ManagedWorkerProcess` supervises, terminates, and reaps the direct child worker process (`child.kill()` + `child.wait()` + `kill_on_drop(true)`). OS-specific job objects (Windows Job Objects) or process groups (`setpgid` on Unix) for grandchild processes spawned by third-party CAD/CAE applications are deferred to M5/M6/M9 packaging.
2. **Application-Specific State Inspection:** In M4, `reconcile_operation` queries the worker's operation status ledger over IPC or preserves uncertainty if the worker process terminated. Application-specific drawing/model readback reconciliation for live AutoCAD and SAP2000 instances belongs to M5 and M6.

