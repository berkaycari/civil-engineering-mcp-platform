# M4 Acceptance Record — Versioned Worker Runtime & Process Infrastructure

**Date:** 2026-11-09  
**Status:** Completed (`M4.1`, `M4.2`, `M4.3`, and `M4.4` implemented and verified)  
**Milestone:** M4  
**Target Branch:** `main`

---

## 1. Milestone Overview

Milestone M4 establishes the versioned, language-agnostic worker protocol and host-side process supervision runtime required by future CEMP application workers (M5 AutoCAD .NET, M6 SAP2000 CSI OAPI, and M7 Python engineering workers).

M4 is strictly an infrastructure and security-boundary milestone. It does not implement live AutoCAD, SAP2000, or Python domain calculations, and it does not expose any generic process-spawning or arbitrary script-execution MCP tool.

---

## 2. Submilestone Completion Summary

| Submilestone | Scope | Status | Commit |
|---|---|---|---|
| **M4.1** | Versioned worker protocol (`cemp.worker.ipc` v1.0), `ProtocolVersion`, `ProtocolVersionRange`, `negotiate_protocol_version`, `WorkerDescriptor`, `CapabilityContract`, `negotiate_capabilities`, `WorkerMessageEnvelope`, `OperationState`, backward compatibility with M1 adapter contracts | Completed | `188f1816020fe5529e429040fab57f99bfad7e42` |
| **M4.2** | `WorkerRegistry`, `RegisteredWorkerSpec`, `EnvironmentPolicy`, `WorkerConcurrencyPolicy`, `WorkerRestartPolicy`, canonical executable & working directory containment, symlink/junction escape rejection, shell/script execution prohibition, `ManagedWorkerProcess`, bounded stdout/stderr draining, `cemp-test-worker` fixture | Completed | `0bb9bf4697655faf9d7c67e90022041e21dee2a8` |
| **M4.3** | `WorkerRuntime`, `WorkerLifecycleState` state machine, startup handshake and capability negotiation, correlation ID & operation ID routing, host permission/approval/revision enforcement, timeout & cancellation orchestration, `Uncertain` / `ReconciliationRequired` handling, `reconcile_operation` | Completed | `6086b106dc1fb8b71e18a28e9aab81bad21cce24` |
| **M4.4** | Crash/restart backoff and exhaustion hardening, `acknowledge_external_reconciliation`, multi-worker supervision isolation, frame/buffer violation tests, audit log redaction verification, ADR-003, M4 acceptance record, full debug and release quality gates | Completed | Final M4.4 commit on `main` |

---

## 3. Protocol Version, Message Schema & Compatibility Strategy

- **Protocol Identifier:** `cemp.worker.ipc` (`CURRENT_PROTOCOL_MAJOR = 1`, `CURRENT_PROTOCOL_MINOR = 0`).
- **Negotiation Rules (`negotiate_protocol_version`):**
  - Major versions must match (`host.major == worker.major`).
  - Minor version ranges `[min_minor..=max_minor]` must overlap; the highest mutually supported minor version is selected.
  - All `required_features` declared by the worker must be supported by the host (`cancel.v1`, `progress.v1`, `reconcile.v1`).
  - All protocol envelopes and payloads enforce `#[serde(deny_unknown_fields)]` and reject unsupported `required_extensions`.
- **Tagged Message Variants (`WorkerMessage`):**
  - `host_handshake`, `worker_hello`, `host_handshake_response`, `handshake_rejection`
  - `health_query`, `health_response`
  - `operation_request`, `operation_response`, `operation_progress`
  - `cancellation_request`, `cancellation_ack`
  - `operation_status_query`, `operation_status_response`
  - `shutdown_request`, `shutdown_ack`
  - `protocol_error`
- **Dual Identifiers:**
  - `correlation_id`: Unique per IPC request/response exchange.
  - `operation_id`: Required on all operation-scoped messages (`operation_request`, `operation_response`, `operation_progress`, `cancellation_request`, `cancellation_ack`, `operation_status_query`, `operation_status_response`) and enforced to be distinct from `correlation_id`.
- **Backward Compatibility:**
  - M1 types (`AdapterContract`, `Capability`, `WorkerRequest`, `WorkerResponse`, `OperationStatus`, `OperationResult<T>`) remain intact in `crates/cemp-adapter-api/src/lib.rs` with all M1 contract tests passing unchanged.

---

## 4. Worker Registry, Discovery, Executable Trust & Environment Isolation

- **Trusted Catalog (`WorkerRegistry`):**
  - Workers can only be launched by their registered `worker_id`. No MCP request can supply an executable path, command-line arguments, working directory, or environment variables.
- **Executable & Working Directory Security:**
  - Rejects relative parent traversal (`..`).
  - Canonicalizes nearest existing ancestors and target paths, verifying containment inside configured canonical `trusted_executable_roots` and `allowed_working_roots` (blocking symlink and Windows junction escapes with `WorkerRegistryError::ContainmentEscape`).
  - Rejects shell binaries (`cmd.exe`, `powershell.exe`, `pwsh.exe`, `sh`, `bash`, `zsh`, etc.) with `ShellExecutionForbidden`.
  - Rejects Windows batch/script extensions (`.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`) and requires `.exe`/`.com` on Windows or executable mode bits (`0o111`) on Unix.
  - Rejects inline code evaluation flags (`/c`, `-c`, `-Command`, `-EncodedCommand`, `--eval`, `-e`, `exec(`, `eval(`) and control characters (`\0`, `\r`, `\n`) in `fixed_args`.
- **Environment Isolation (`EnvironmentPolicy`):**
  - `inherit_parent_env = true` is rejected by validation.
  - Child processes always start with `cmd.env_clear()` and receive only minimal OS runtime defaults (when enabled), explicitly allowlisted parent variables (`allowlisted_parent_vars`), and `fixed_env`.
  - Dynamic loader and runtime hook variables (`LD_PRELOAD`, `LD_LIBRARY_PATH`, `DYLD_INSERT_LIBRARIES`, `PYTHONPATH`, `PYTHONSTARTUP`, `DOTNET_STARTUP_HOOKS`, etc.) are forbidden.
  - `EnvironmentPolicy` redacts `fixed_env` values in `Debug` output.

---

## 5. IPC Framing, Handshake, Capability Negotiation & Lifecycle States

- **Bounded JSON Lines Transport (`ManagedWorkerProcess`):**
  - `read_bounded_line` enforces `max_frame_bytes` (default 1 MiB, max 16 MiB) while reading from `BufReader<ChildStdout>` before allocating full strings, preventing memory exhaustion on newline-free streams.
  - `stderr` is drained concurrently into a bounded ring buffer (`max_stderr_lines`, default 256, max 4096) so the child process can never block on a full `stderr` pipe and diagnostic output never pollutes `stdout`.
- **Startup Handshake & Capability Intersection (`WorkerRuntime::start_worker`):**
  - Verifies `WorkerHello` correlation ID, protocol range, worker ID, `WorkerRuntime`, `ApplicationTarget`, and `PlatformConstraint`.
  - Computes effective capabilities via `negotiate_capabilities`, rejecting duplicate capabilities, unregistered capabilities, permission escalation, approval weakening, and schema mismatches.
  - Transitions the worker to `Ready` only after `HostHandshakeResponse` is sent. On any handshake error or timeout, sends best-effort `HandshakeRejection`, force-kills and reaps the child process, and transitions to `Faulted` or `Crashed`.
- **Worker Lifecycle States (`WorkerLifecycleState`):**
  - `Unavailable`, `Stopped`, `Starting`, `Handshaking`, `Ready`, `Busy`, `Stopping`, `Crashed`, `Faulted`, `ReconciliationRequired`.
  - Enforced by `WorkerLifecycleState::can_transition_to`.

---

## 6. Permission Authority, Timeout, Cancellation, Uncertainty & Reconciliation

- **Permission & Precondition Enforcement (`WorkerRuntime::execute_operation`):**
  - Enforces `permission_scope_satisfies(granted, required)`.
  - Enforces `approved == true` whenever `capability.requires_approval` is true (`MutationApply`, `Destructive`, `DeliverableExport`).
  - Validates workspace `cemp_project.json` project ID and `expected_revision` preconditions when supplied in `OperationContext`.
  - Rejects worker responses claiming `VerificationLevel::WorkflowVerified` or `EngineeringChecked`.
- **Timeout & Cancellation Semantics:**
  - On operation timeout, the host sends `CancellationRequest` and waits up to `cancellation_grace_timeout_ms` for `CancellationAck`.
  - If cancellation is not acknowledged within the grace period, the worker process is terminated and reaped (`force_kill_and_reap`).
  - For `ReadOnly` capabilities (`timeout_produces_uncertainty() == false`), an acknowledged clean cancellation produces `OperationState::Cancelled`, while an unacknowledged timeout produces `OperationState::TimedOut`.
  - For mutating or analysis capabilities (`timeout_produces_uncertainty() == true`), any timeout without clean rollback confirmation or any mid-operation crash produces `OperationState::Uncertain` (`reconciliation_required = true`) and transitions the worker to `WorkerLifecycleState::ReconciliationRequired`.
  - No timed-out or crashed operation is ever automatically retried.
- **Reconciliation (`reconcile_operation` & `acknowledge_external_reconciliation`):**
  - Queries a still-running worker via `OperationStatusQuery` using the original `operation_id`.
  - Requires a valid 64-hex `evidence_sha256` digest before accepting `OperationState::Succeeded` for a mutation.
  - Preserves `OperationState::Uncertain` (`resolved = false`) if the worker process terminated or cannot provide evidence.
  - Provides `acknowledge_external_reconciliation` for recording independent host/operator verification after a crash.

---

## 7. Audit Events, Crash/Restart Bounds & Resource Limits

- **Structured Audit (`WorkerAuditLog`):**
  - Bounded ring buffer (default 1024 events) recording `WorkerDiscovery`, `WorkerStartup`, `HandshakeSucceeded`, `HandshakeFailed`, `CapabilityNegotiated`, `OperationAccepted`, `OperationStarted`, `OperationCompleted`, `OperationFailed`, `CancellationRequested`, `CancellationAcknowledged`, `OperationTimedOut`, `OperationUncertain`, `ReconciliationResult`, `WorkerCrashed`, `WorkerShutdown`, `WorkerRestartScheduled`, and `WorkerRestartExhausted`.
  - Never records raw request payloads, secrets, or file contents.
- **Crash & Restart Policy (`WorkerRestartPolicy`):**
  - Supports `Never` and `Bounded { max_restarts, initial_backoff_ms, max_backoff_ms }` (hard cap `MAX_ALLOWED_RESTART_ATTEMPTS = 5`).
  - Blocks automatic restart when `unreconciled_operation_id.is_some()`.
  - Transitions the worker to `Faulted` (`RestartLimitExhausted`) once `max_restarts` is exceeded.

---

## 8. Regression Test Matrix & Quality Gate Evidence

### Automated Test Suites

- **`crates/cemp-adapter-api/tests/adapter_api_test.rs` (10 tests):**
  - Legacy M1 contract round-trips and verification level hierarchy.
  - Protocol version range negotiation, major/minor mismatch rejection, unknown required feature rejection.
  - Capability contract validation, host allowlist intersection, platform filtering, duplicate capability rejection, unregistered capability rejection, permission escalation rejection.
  - `WorkerDescriptor` validation (blocking non-Windows claims for live AutoCAD/SAP2000 targets).
  - JSON Lines serialization round-trips for all 16 `WorkerMessage` variants.
  - Rejection of missing `operation_id`, identical `operation_id == correlation_id`, self-reported `WorkflowVerified`, oversized frames, and unknown JSON fields.
  - `OperationState` timeout-to-uncertain vs timeout-to-timed-out classification.
- **`apps/cemp-mcp/tests/worker_runtime_test.rs` (12 tests):**
  - Registry validation: unknown worker, missing executable, untrusted executable path, `..` traversal, invalid working directory.
  - Security blocks: shell binary prohibition (`cmd.exe`, `powershell.exe`, `sh`, `bash`), disallowed inline eval arguments (`/c`, `-c`, `-Command`, `-EncodedCommand`, `--eval`, `exec(`), Windows `.bat` script rejection, Windows directory junction escape rejection (and Unix symlink escape rejection on Unix).
  - Environment isolation: `inherit_parent_env = true` rejection, loader hijack variable rejection (`LD_PRELOAD`, `DYLD_INSERT_LIBRARIES`, `PYTHONPATH`, `DOTNET_STARTUP_HOOKS`), parent secret exclusion in spawned child, allowlisted variable pass-through, `Debug` secret redaction.
  - Platform and runtime prerequisite availability checks.
  - Process launch, 500-line noisy `stderr` ring-buffer draining without `stdout` corruption, graceful shutdown, forced kill after shutdown timeout, startup crash exit-code capture.
  - End-to-end handshake matrix: valid handshake, incompatible major/minor, spoofed worker ID, wrong runtime/target, duplicate capability, unregistered capability, permission escalation, unknown required feature, malformed JSON, oversized handshake, unexpected stdout, startup crash, startup hang timeout.
  - Operation execution: read-only echo with progress events, duplicate `operation_id` rejection, permission denial, missing approval rejection, project revision mismatch rejection, approved mutation with valid revision, worker domain error, mismatched correlation ID rejection, duplicate response rejection.
  - Timeout, cancellation, uncertainty, and reconciliation: read-only timeout with cancel ack (`Cancelled`), mutation timeout with uncertain ack + live `reconcile_operation` resolution (`Succeeded` with SHA-256 evidence), mutation timeout with ignored cancel -> forced kill + `Uncertain` preservation.
  - Crash recovery and multi-worker isolation: bounded restarts with exponential backoff (`10ms`, `20ms`), exhaustion transition to `Faulted`, unreconciled mutation crash blocking restart until `acknowledge_external_reconciliation`, concurrent multi-worker isolation (`worker-alpha` fault does not affect `worker-beta`), malformed/oversized operation frame handling, audit log payload redaction, and lifecycle state transition matrix.

### Quality Gate Results (Local Windows `x86_64` Verification)

- `cargo fmt --check` — **Passed**
- `cargo check --workspace --all-targets` — **Passed**
- `cargo test --workspace --all-targets` — **Passed**
- `cargo test --workspace --release` — **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings` — **Passed**
- `git diff --check` — **Passed**
- **Cross-Platform CI Status:** Local execution verified on Windows (`x86_64-pc-windows-msvc`), including the Windows directory junction escape tests. Linux (`ubuntu-latest`) and macOS (`macos-latest`) runners are configured in `.github/workflows/rust-ci.yml` and triggered upon push to `origin/main`.

---

## 9. Remaining Limitations & Deferred Work

- M4 provides the generic worker runtime and test worker fixture (`cemp-test-worker`) only; live AutoCAD .NET (M5), SAP2000 CSI OAPI (M6), and Python engineering workers (M7) remain future milestones.
- OS-level process-tree job objects / process groups for grandchild processes spawned by third-party CAD/CAE executables remain deferred to M5/M6/M9.

