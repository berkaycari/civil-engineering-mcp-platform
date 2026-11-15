# CEMP Python Engineering Worker Runtime Architecture (M8)

**Status:** Accepted Design Baseline for M8 Implementation  
**Scope:** Reusable Python Engineering Worker Runtime, Parametric Modeling Contract, Scientific Computing Stack, and MCP Integration  
**Non-Goal Statement:** M8 provides the computational runtime foundation. It does not replace Rust authoritative engineering cores (`cemp-schedule`, `cemp-units`, `cemp-structural`, `cemp-project`), does not provide arbitrary code execution, does not automatically assign `EngineeringChecked` (Level 7), and does not make the separate DASK project production-ready.

---

## 1. Architectural Context and Design Principles

CEMP follows a Rust-first architecture where Rust owns canonical domain models, physical units, deterministic scheduling/cost engines, project revisions, artifact manifests, cryptographic provenance, workspace path containment, worker registry, and MCP protocol boundaries. Python is introduced strictly behind a typed, trusted worker runtime boundary to host specialized parametric modeling, scientific linear algebra, and future external engineering software adapters.

Key invariants:
1. **No Duplicate Domain or Protocol Infrastructure:** Reuse `cemp-adapter-api` (`cemp.worker.ipc` v1.0 wire framing, `VerificationLevel`, `PermissionScope`, `CapabilityContract`, `WorkerDescriptor`, `OperationState`) and `cemp-units` (`Dimension`, `EngineeringUnit`, `QuantityValue`).
2. **Preserve Working M6.8 RFEM Integration:** Keep `apps/cemp-mcp/src/workers/rfem.rs` and `workers/rfem-python/` intact without breaking live RFEM 6.16 workflows or tests.
3. **Graceful Degradation Without Python:** If Python or optional scientific packages are absent, `cemp-mcp` starts normally, all existing 36 Rust/AutoCAD/RFEM/Scheduling MCP tools continue operating, and Python runtime capabilities report explicit unavailability diagnostics.
4. **Fail-Closed Security:** MCP callers can never supply Python code, `eval`/`exec` expressions, shell commands, arbitrary script paths, arbitrary module names, or arbitrary interpreter executables.

---

## 2. Crate, Package, and Module Layout

### 2.1 Rust Crate: `crates/cemp-python-runtime`

`cemp-python-runtime` sits at the workspace crate layer (depending only on existing workspace crates: `cemp-adapter-api`, `cemp-units`, `cemp-project`, `serde`, `serde_json`, `thiserror`, `tokio`, `sha2`, `hex`, `chrono`, `uuid`, `schemars`):

- `src/lib.rs`: Public exports, Python version policy (`>=3.12.0, <3.14.0`; primary tested `3.12`), and protocol identifiers.
- `src/error.rs`: Typed `PythonRuntimeError` and `PythonErrorCode` enum covering all 23 runtime, discovery, dependency, protocol, lifecycle, security, numerical, and artifact error categories with safe recovery guidance and secret redaction.
- `src/discovery.rs`:
  - `PythonVersion`, `PythonRuntimeProfile` (`ManagedVenv`, `ConfiguredSystem`, `VendorProvided`, `ExplicitProject`), `PythonInterpreter`, `PythonRuntimeConfig`, `PythonRuntimeInfo`.
  - Cross-platform `InterpreterDiscovery` (Windows, Linux, macOS) using direct process execution (`-I` isolated probe via `probe.py`, no shell), Windows Store `WindowsApps` stub filtering, canonical path verification, and deterministic precedence:
    1. Explicit trusted worker configuration (`CEMP_PYTHON_EXE` or configured `PythonRuntimeConfig` path; never from MCP input).
    2. Matching managed virtual environment (`.venv` / configured venv root).
    3. Approved configured system interpreter (`python3` / `python` / Windows `py` launcher).
    4. Approved vendor interpreter (only when the worker manifest explicitly sets `allow_vendor_runtime: true`, e.g., RFEM 6.16 bundled Python 3.12.2).
- `src/registry.rs`:
  - `PythonWorkerSpec`, `PythonWorkerManifest`, `PythonWorkerCapability`, `PythonOperationSpec`, `PythonWorkerRegistry`, `DependencyRequirement`.
  - Static/trusted registration only; rejects duplicate worker IDs, duplicate operation IDs, shell binaries/flags, untrusted paths, and unapproved vendor runtime usage.
  - Built-in trusted worker definitions: `cemp-python-core` (parametric & runtime diagnostics, zero third-party deps) and `cemp-python-scientific` (NumPy/SciPy numerical operations, optional deps).
- `src/protocol.rs`:
  - Integrates `cemp.worker.ipc` v1.0 (`cemp-adapter-api::WorkerMessageEnvelope`) as the outer stdio NDJSON transport framing.
  - Defines the versioned `cemp.python.worker.v1` structured operation contract (`PythonWorkerRequest`, `PythonWorkerResponse`, `PythonWorkerHandshakeInfo`, `PythonWorkerLimits`, `PythonWorkerDiagnostic`, `PythonProvenance`, `PythonVerificationState`).
  - Enforces request/response byte limits, JSON depth limits, array/matrix bounds, string bounds, request ID correspondence, and `EngineeringChecked` non-auto-certification invariant.
- `src/parametric.rs`:
  - Reusable parametric modeling contract (`ParametricModelSpec`, `ParametricModelRequest`, `ParametricParameter`, `ParameterDefinition`, `ParameterConstraint`, `ParameterSet`, `ParametricModelOutput`, `ParametricModelResult`, `ParametricModelDiagnostic`, `ParametricModelProvenance`).
  - Pre-execution Rust validation of parameter names, types, constraints, finite values, and explicit physical units via `cemp_units::EngineeringUnit::parse_for_dimension`.
  - Deterministic canonical SHA-256 input and output hashes (timestamps excluded from content hashes).
  - Reference model spec: `cemp.parametric.rectangular_section.v1`.
- `src/scientific.rs`:
  - Numerical semantics model (`NumericalSemantics::ExactDecimal` vs `NumericalSemantics::FloatingPointApproximate`), solver metadata, residual/conditioning bounds.
  - Reference operation contract: `cemp.scientific.linear_system.solve.v1` with bounded matrix/vector limits, finite checks, and explicit unit metadata.
- `src/manager.rs`:
  - `PythonWorkerProcess` and `PythonWorkerManager` managing child processes with `tokio::process::Command`, `env_clear()`, allowlisted environment variables, Python `-I -u` isolated execution, separate stdout/stderr pipes, bounded frame reader, bounded sanitized stderr ring buffer, startup/operation/shutdown timeouts, concurrency limits, controlled reuse vs fresh-spawn execution modes, crash exit-code reporting, and bounded restart policy.

### 2.2 Python Worker Package: `workers/python-runtime`

- `pyproject.toml` + `requirements-scientific.lock.txt`: `requires-python = ">=3.12,<3.14"`, zero mandatory runtime dependencies (`dependencies = []`), optional dependency groups (`scientific`, `symbolic`, `data`, `dev`).
- `run_worker.py`: Trusted entrypoint launched with `python -I -u run_worker.py --worker-id <id>`, inserting only its own canonical parent directory into `sys.path`.
- `cemp_python_worker/`:
  - `probe.py`: Read-only interpreter & dependency inspector.
  - `protocol.py`: `cemp.worker.ipc` v1.0 + `cemp.python.worker.v1` NDJSON framing, strict stdout reservation, stderr-only logging, input size/depth checks.
  - `registry.py`: Trusted static operation catalog & dependency capability gating.
  - `parametric.py`: High-precision `decimal.Decimal` implementation of `cemp.parametric.rectangular_section.v1`.
  - `scientific.py`: Optional NumPy/SciPy implementation of `cemp.scientific.linear_system.solve.v1` with singularity/ill-conditioning/residual diagnostics.
  - `host.py` / `__main__.py`: Worker lifecycle loop (handshake, health check, execute, cancel, graceful shutdown).
- `tests/`: Deterministic offline `unittest` suite.

### 2.3 MCP Server Integration: `apps/cemp-mcp`

- `apps/cemp-mcp/src/workflows/python_runtime.rs`: Thin orchestration over `cemp-python-runtime`.
- `apps/cemp-mcp/src/lib.rs`: Adds 3 tools alongside the existing 36 tools (39 total):
  1. `cemp_python_runtime_info` (read-only)
  2. `cemp_python_list_capabilities` (read-only)
  3. `cemp_python_worker_execute` (registered trusted operations only)

---

## 3. Worker Protocol & Lifecycle Model

1. **Wire Envelope (`cemp.worker.ipc` v1.0):** Host and worker exchange single-line UTF-8 JSON (`\n`-delimited) `WorkerMessageEnvelope` frames over dedicated child `stdin`/`stdout`. `stderr` is drained asynchronously into a bounded ring buffer and sanitized before surfacing in diagnostics.
2. **Handshake:** Host sends `HostHandshake`; worker replies with `WorkerHello` containing `WorkerDescriptor`, `CapabilityContract`s, and `cemp.python.worker.v1` startup metadata (`PythonWorkerHandshakeInfo`: worker ID/version, Python version/impl, platform/arch, supported operations + schema versions, required/optional dependencies + installed versions, runtime profile, and capability availability). Incompatible protocol versions or missing required worker identity abort startup.
3. **Operation Execution:** Host validates the operation ID, payload bounds, JSON depth, units, and parametric/scientific preconditions in Rust before sending `OperationRequest` wrapping `PythonWorkerRequest` (`protocol_version: "cemp.python.worker.v1"`, `request_id`, `operation_id`, `payload`). Worker executes the registered handler and returns `OperationResponse` wrapping `PythonWorkerResponse` (`protocol_version`, `request_id`, `status`, `result`, `diagnostics`, `provenance`, `verification_state`).
4. **Timeout, Crash & Shutdown:** Startup and execution use bounded `tokio::time::timeout`. On timeout or cancellation, the host sends `CancellationRequest`, waits up to the cancellation grace period, and forcibly terminates the child process if unresponsive. Non-idempotent operations are never automatically retried. Graceful shutdown sends `ShutdownRequest`, closes stdin, waits up to `graceful_shutdown_timeout_ms`, and terminates/reaps if needed.

---

## 4. Trust Boundaries & Security Model

- **No Arbitrary Execution:** `eval`, `exec`, dynamic `importlib` from client strings, `-c`/`-e` CLI flags, shell wrappers (`cmd.exe`, `sh`, `bash`, `powershell`), and client-supplied script/interpreter paths are rejected at both the MCP and Rust runtime layers.
- **Process & Environment Isolation:** Direct executable invocation with `env_clear()`, explicit allowlist of minimal OS variables (`SystemRoot`/`TEMP`/`TMP` on Windows; `TMPDIR`/`LANG`/`LC_ALL` on Unix), Python `-I -u` isolated mode (ignoring `PYTHONPATH`, `PYTHONSTARTUP`, `PYTHONINSPECT`, user site-packages, and working directory `sys.path[0]`).
- **Filesystem Security:** Workers do not write files directly to the workspace; any future artifact persistence flows back to Rust to execute through `cemp-project`'s canonical workspace-containment APIs.
- **Verification Ceiling:** Python workers can emit `Computed`, `ValidatedInput`, `NumericallyChecked`, or `RequiresEngineeringReview`, and can never emit or promote `EngineeringChecked`.
- **Cross-Platform Resource Limits:** Payload bytes, JSON depth, matrix/collection sizes, string lengths, concurrent worker slots, execution timeouts, and stderr ring buffers are enforced by Rust/Python runtime bounds. OS-level memory/CPU cgroups or network sandboxing are explicitly **not** claimed unless enforced by the host OS.

---

## 5. RFEM 6 Backward Compatibility Strategy

- `apps/cemp-mcp/src/workers/rfem.rs`, `apps/cemp-mcp/src/workflows/rfem.rs`, and `workers/rfem-python/` remain untouched and preserve all M6.1–M6.8 live RFEM 6.16 solver, quota, provenance, and Level 7 verification behaviors.
- Python 3.12 compatibility (`>=3.12.0, <3.14.0`) aligns with RFEM 6.16's bundled Python `3.12.2` (`workers/rfem-python/compatibility.py`).
- `cemp-rfem` may optionally register as a `VendorProvided` profile worker in future hardening phases without altering its existing launcher or safety gates during M8.
