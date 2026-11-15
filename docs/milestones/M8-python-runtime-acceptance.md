# Milestone M8 Acceptance Record — Python Engineering Worker Runtime, Parametric Modeling & Scientific Stack

- **Milestone:** M8
- **Status:** Completed
- **Date:** 2026-11-15
- **Branch:** `main`
- **Repository:** `berkaycari/civil-engineering-mcp-platform`

---

## 1. Summary

Implemented a reusable, cross-platform Rust-orchestrated Python engineering worker runtime (`crates/cemp-python-runtime`), a self-contained reproducible Python package (`workers/python-runtime`, `cemp-python-worker`), and integrated runtime inspection, capability discovery, and controlled execution into `apps/cemp-mcp` while preserving Rust domain authority, M6.8 RFEM compatibility, and strict workspace separation from DASK.

---

## 2. Architecture & Deliverables

### 2.1 Rust Runtime Crate (`crates/cemp-python-runtime`)

- `src/error.rs`: Structured `PythonRuntimeError`, `PythonWorkerDiagnostic`, 23 canonical diagnostic error codes (`ERR_PYTHON_*`), and `sanitize_secrets`.
- `src/protocol.rs`: `cemp.python.worker.v1` wire payload validation on top of `cemp.worker.ipc` v1.0, `PythonWorkerLimits`, bounded JSON validation (`check_json_bounds`), canonical JSON hashing (`canonical_json_sha256`), and `PythonVerificationState` forbidding `EngineeringChecked`.
- `src/discovery.rs`: Cross-platform `InterpreterDiscovery` (`ExplicitProject` > `ManagedVenv` > `ConfiguredSystem` > gated `VendorProvided`), explicit Windows Store `WindowsApps` stub and shell binary rejection, traversal prevention, and bounded `-I` execution of `probe.py` (`env_clear()`).
- `src/registry.rs`: Static `PythonWorkerRegistry` declaring `cemp-python-core` and `cemp-python-scientific`, rejecting duplicates, arbitrary code flags, and unregistered ops.
- `src/parametric.rs`: Pre-execution `cemp-units` (`Dimension::Length`) and numeric validation plus typed schemas for `cemp.parametric.rectangular_section.v1`.
- `src/scientific.rs`: Bounded square linear system contract (`MAX_MATRIX_DIMENSION = 256`, finite checks, mandatory unit labels) for `cemp.scientific.linear_system.solve.v1`.
- `src/manager.rs`: `PythonWorkerProcess` and `PythonWorkerManager` enforcing `env_clear()`, `-I -u`, chunk-bounded stdout frame reading, bounded stderr capture, startup/execution/shutdown timeouts, warm vs fresh lifecycle modes, concurrency semaphores, crash/restart ceilings, and graceful shutdown.

### 2.2 Python Worker Package (`workers/python-runtime`)

- Package: `cemp-python-worker` (`pyproject.toml`, `requires-python = ">=3.12,<3.14"`, zero mandatory runtime dependencies).
- Reproducible lockfiles: `uv.lock`, `requirements-scientific.lock.txt`, `requirements-dev.lock.txt`.
- Modules: `probe.py`, `protocol.py`, `parametric.py` (`Decimal` prec=50, `ROUND_HALF_EVEN`, canonical SI hashing), `scientific.py` (optional NumPy/SciPy solver with `FloatingPointApproximate` semantics and residual/condition checks), `registry.py`, `host.py`, and `-I -u` entrypoint `run_worker.py`.

### 2.3 MCP Server Integration (`apps/cemp-mcp`)

- Preserves all 36 pre-existing tools and M6.8 RFEM worker discovery/launcher untouched.
- Adds 3 controlled tools (total 39 tools):
  - `cemp_python_runtime_info`
  - `cemp_python_list_capabilities`
  - `cemp_python_worker_execute`
- Degrades gracefully (`runtime.available = false`) when Python is missing on the host.

### 2.4 Documentation

- [Runtime architecture](docs/architecture/cemp-python-worker-runtime.md)
- [Worker protocol](docs/architecture/cemp-python-worker-protocol.md)
- [Parametric model contract](docs/architecture/cemp-python-parametric-model-contract.md)
- [Scientific stack](docs/architecture/cemp-python-scientific-stack.md)
- [Security model](docs/architecture/cemp-python-security.md)

---

## 3. Measured Benchmark Evidence (Release Build)

- **Host Hardware:** 13th Gen Intel(R) Core(TM) i5-13500H (12 cores / 16 logical processors)
- **Operating System:** Microsoft Windows 11 Home
- **Interpreter / Stack:** CPython 3.12.10 (`ManagedVenv`, `workers/python-runtime/.venv`), `numpy 2.5.4`, `scipy 1.18.1`
- **Build Profile:** `--release` (`cargo run --release -p cemp-python-runtime --example bench_runtime`)

| Operation | Measured Timing |
| :--- | :--- |
| Cold interpreter discovery + `-I` probe | `219.96 ms` |
| First cold op (`cemp-python-core` spawn + IPC handshake + `cemp.runtime.health.v1`) | `512.27 ms` (`op_exec_ms = 5 ms`) |
| Warm reused parametric (`cemp.parametric.rectangular_section.v1`, N=20) | `0.328 ms` avg (`0.307 ms` median, `0.242–0.590 ms`) |
| Fresh process per op parametric (N=5) | `334.45 ms` avg (~1,020x slower than warm worker reuse) |
| Scientific 10x10 solve (`cemp.scientific.linear_system.solve.v1` cold spawn+solve) | `390.81 ms` |
| Scientific 10x10 solve (warm reused worker, N=10) | `0.460 ms` avg |
| Graceful shutdown of active warm workers (`shutdown_all`) | `48.09 ms` |

---

## 4. Known Limitations & Boundaries

- Process termination uses standard cross-platform child process kill + wait (`kill_on_drop(true)`); OS-specific job objects / process-group grandchild reaping is not used, which relies on registered operations not spawning nested subprocesses.
- CEMP Python workers are strictly synchronous in-process request/response handlers (`single_flight_only = true` per worker process); horizontal concurrency across distinct requests is bounded by `max_concurrent_operations` and `max_concurrent_workers`.
- `symbolic` (`sympy`) and `data` (`pandas`) optional dependency groups are declared and lock-resolved in `uv.lock`, while M8 ships reference execution operations for `parametric` (stdlib `Decimal`) and `linear_system.solve` (NumPy/SciPy).
- Python outputs carry `VerificationLevel::ContractVerified` or `Called` on the IPC bus and `Computed` / `ValidatedInput` / `NumericallyChecked` / `RequiresEngineeringReview` in the Python contract; independent professional review or deterministic Rust verification is required for `EngineeringChecked`.
