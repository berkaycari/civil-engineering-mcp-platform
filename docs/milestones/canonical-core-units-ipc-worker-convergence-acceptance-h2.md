# Milestone H2 — Canonical Core Unification, Units Parity, Large-Payload IPC Transport & Worker Convergence Acceptance Record

- **Milestone:** `H2` (Post-M8 Hardening Phase 2, per `CEMP_HARDENING_ROADMAP.md`)
- **Date:** 2026-11-16
- **Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
- **Base H1 Commit:** `461fb352773f4aa9803ae986ade5ba2a871242ea`
- **Base H2 Commit:** `bbbab753ca133df86b1a9c6a9e5e9da528ed0220` (`Rust CI` Run `43753779354` passed on `macos-latest` `1m44s`, `ubuntu-latest` `3m47s`, and `windows-latest` `8m24s`)
- **H2 Closure Commit:** `214bb406cc06a86aa6e0331df241212ed2ef345a` (`fix(hardening): complete shared M4/M8 supervision convergence (H2)`)
- **Closure CI Run:** [`43880672920`](https://github.com/berkaycari/civil-engineering-mcp-platform/actions/runs/43880672920) — **Success** across `windows-latest` (`6m25s`), `ubuntu-latest` (`3m44s`), and `macos-latest` (`1m38s`)
- **Status:** Accepted — local Windows quality gates, M4/M8 supervision parity suites, and 3-OS GitHub Actions CI (`43880672920`) all completed successfully (`H3`–`H8` remain deferred).

---

## 1. Implemented Deliverables

| Audit ID | Scope | Primary Files / Components |
| :--- | :--- | :--- |
| `CORE-001` & `CORE-004` | Vendor-neutral `AnalysisProvenanceRecord` (`cemp.analysis.provenance.v2` with `solver_name`, `solver_version`, `api_version`, `solver_extensions` and legacy `cemp.analysis.provenance.v1` `rfem_*` serde compat), expanded `ArtifactType` (`ModelRf6`, `DrawingDwg`, `ScheduleXer`, `SchedulePmxml`, `AnalysisResultJson`, `ScientificResultJson`), reusable `CrossArtifactEntityIdMap<K>`, `CanonicalEntityIdMap`, and `CrossArtifactProvenanceChain` lifted from `cemp-dask` into `cemp-project` | `crates/cemp-project/src/{lib.rs, manifest.rs, cross_artifact.rs}`, `crates/cemp-project/tests/manifest_test.rs`, `crates/cemp-dask/src/{converter.rs, extended_mapping.rs, id_map.rs, provenance_chain.rs}`, `crates/cemp-dask/tests/verification_e2e_workflow_tests.rs`, `crates/cemp-geometry/src/vector.rs` |
| `UNIT-001`, `UNIT-002` & `UNIT-003` | Expanded `Dimension` and typed `Quantity<U>` units (`Pressure`, `SecondMomentOfArea`, `Temperature`, `ThermalExpansion`, `RayleighMassCoeff`, `RayleighStiffnessCoeff`, `PoissonRatio`, `FiniteFactor`, `NonNegativeFactor`, `DampingRatio`); implemented `EngineeringUnit::algebraic_si_exponents_and_scale` (rejecting affine `DegC`); enforced `A * x = b` compound unit-triple validation in `validate_linear_system_payload`; migrated raw `f64` structural fields to typed quantities + `TranslationalDofBehavior`/`RotationalDofBehavior` with `typed_serde` backward compatibility | `crates/cemp-units/src/{lib.rs, engineering.rs}`, `crates/cemp-units/tests/units_test.rs`, `crates/cemp-python-runtime/src/scientific.rs`, `crates/cemp-structural/src/{lib.rs, dynamic.rs, results.rs, surfaces_and_connections.rs, typed_serde.rs, verification.rs}`, `crates/cemp-structural/tests/*.rs`, `apps/cemp-mcp/tests/{rfem_worker_test.rs, structural_verification_test.rs}` |
| `DASK-002` | `cemp.worker.ipc` v1.1 Large-Payload Artifact Transport (`FEATURE_ARTIFACT_TRANSPORT_V1 = "cemp.artifact_transport.v1"`, `ArtifactFileRef`, `AuthorizedOutputSlot`, `ArtifactTransportSession`, SHA-256 + byte-length verification, symlink/traversal rejection, stale staging cleanup, and v1.0 fallback) verified across Rust host `WorkerRuntime`, `cemp-python-runtime` manager, M8 Python worker, and RFEM Python worker (6 MiB round-trips) | `crates/cemp-adapter-api/src/{lib.rs, protocol.rs, transport.rs}`, `crates/cemp-adapter-api/tests/adapter_api_test.rs`, `crates/cemp-python-runtime/src/{protocol.rs, manager.rs}`, `crates/cemp-python-runtime/tests/python_runtime_test.rs`, `apps/cemp-mcp/src/workers/{runtime.rs, test_worker_bin.rs}`, `apps/cemp-mcp/tests/worker_runtime_test.rs`, `workers/python-runtime/cemp_python_worker/{protocol.py, host.py}`, `workers/python-runtime/tests/test_python_worker.py`, `workers/rfem-python/{protocol.py, client.py, cemp_rfem_worker.py}`, `workers/rfem-python/tests/test_worker.py` |
| `CORE-002` & `RFEM-003` | True single-authority convergence of M4 (`WorkerRuntime`) and M8 (`PythonWorkerManager`) onto `cemp_adapter_api::supervision::{ConvergedWorkerSlotState, WorkerRestartPolicy, WorkerLifecycleState, WorkerAuditEvent, WorkerAuditEventKind, WorkerAuditLog, BoundedStderrBuffer, read_bounded_line}` — eliminating duplicate M4 `WorkerRestartPolicy`, duplicate `VecDeque` audit buffer/mirroring, and parallel M4 slot lifecycle/restart/timeout/reconciliation policy; migrated `workers/rfem.rs` onto `InterpreterDiscovery::discover_vendor_only` and `validate_contained_python_script` with `-I` isolated mode | `crates/cemp-adapter-api/src/supervision.rs`, `crates/cemp-adapter-api/tests/adapter_api_test.rs`, `crates/cemp-python-runtime/src/{discovery.rs, manager.rs, registry.rs}`, `crates/cemp-python-runtime/tests/python_runtime_test.rs`, `apps/cemp-mcp/src/workers/{audit.rs, process.rs, registry.rs, rfem.rs, runtime.rs}`, `apps/cemp-mcp/tests/{worker_runtime_test.rs, rfem_worker_test.rs}` |

---

## 2. Shared M4/M8 Supervision Architecture

### 2.1 Shared Supervision Authority (`cemp-adapter-api::supervision`)

Both M4 (`apps/cemp-mcp/src/workers/runtime.rs`) and M8 (`crates/cemp-python-runtime/src/manager.rs`) embed `ConvergedWorkerSlotState` directly inside their worker slot structs (`ManagedWorkerSlot.supervision` and `WorkerSlot.supervision`) and delegate all common supervision decisions to the same shared methods:

- **Lifecycle Transitions:** `ConvergedWorkerSlotState::transition_to` / `WorkerLifecycleState::can_transition_to`.
- **Restart Policy & Exhaustion:** `cemp_adapter_api::supervision::WorkerRestartPolicy` (`apps/cemp-mcp/src/workers/registry.rs` re-exports it directly; duplicate enum removed) and `ConvergedWorkerSlotState::decide_restart` (enforcing `unreconciled_operation_id` lockout, bounded exponential backoff, `RestartScheduled` events, and `Faulted` exhaustion).
- **Crash, Timeout & Cancellation Policy:** `ConvergedWorkerSlotState::record_crash`, `record_operation_timeout`, and `record_cancellation_outcome` (using `CapabilityContract::timeout_produces_uncertainty()` uniformly; `PythonOperationSpec::to_capability_contract` maps mutating scopes to `NonIdempotentMutation` / `NonIdempotentAnalysis`).
- **Reconciliation & Recovery:** `ConvergedWorkerSlotState::resolve_reconciliation` and `reset_faulted`.
- **Shutdown:** `ConvergedWorkerSlotState::begin_shutdown` and `complete_shutdown`.

### 2.2 Single Authoritative Audit Core

- `apps/cemp-mcp/src/workers/audit.rs` re-exports `cemp_adapter_api::supervision::{sanitize_audit_text, WorkerAuditEvent, WorkerAuditEventKind, WorkerAuditLog, DEFAULT_MAX_AUDIT_EVENTS}` with zero duplicate `VecDeque` buffers or event mirroring.
- `cemp_adapter_api::supervision::WorkerAuditEvent` preserves M4 and M8 compatibility evidence (`permission_scope`, `verification_level`, `evidence_sha256`, `lifecycle_transition`, `exit_code`, `outcome_state`, `stderr_tail`, and `metadata`) with bounded retention and secret redaction.

### 2.3 Intentionally Separate Process & Transport Adapters

- **M4 (`ManagedWorkerProcess` in `apps/cemp-mcp/src/workers/process.rs`):** Spawns trusted OS/native/COM/Python worker specs, enforces `EnvironmentPolicy`, attaches `ProcessContainmentGuard`, and drives async JSONL stdio `OperationRequest` / `OperationStatusQuery` / `CancellationRequest` frames.
- **M8 (`PythonWorkerProcess` in `crates/cemp-python-runtime/src/manager.rs`):** Enforces `-I` Python interpreter isolation, `verify_worker_tree_containment`, `check_json_bounds`, and `cemp.python.worker.v1` request/response framing with `ProcessContainmentGuard`.

---

## 3. Verification & Quality Gate Results (H2 Closure)

Executed locally on Windows (`main`) after final closure edits:

| Check Command | Outcome | Scope / Notes |
| :--- | :--- | :--- |
| `cargo fmt --all -- --check` | Passed (exit `0`) | Zero formatting diffs across all workspace crates |
| `cargo check --workspace --all-targets` | Passed (exit `0`) | All 12 workspace members, binaries, and tests compile cleanly |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed (exit `0`) | Zero compiler or Clippy warnings across all targets |
| `cargo test --workspace --all-targets` | Passed (`514 passed, 0 failed, 0 ignored` across `80` test-result blocks) | Includes `adapter_api_test` (`25/25`), `python_runtime_test` (`23/23` incl. M8 recovery/timeout/reconciliation/redaction parity), `worker_runtime_test` (`19/19` incl. M4 shared supervisor & evidence parity), `rfem_worker_test` (`53/53`), and `units_test` (`24/24`) |
| `cargo test --workspace --release` | Passed (`519 passed, 0 failed, 0 ignored` across `91` test-result blocks) | Includes `5` `compile_fail` dimensional & strong-ID doctests (`cemp-units`, `cemp-schedule`) |
| `workers\python-runtime\.venv\Scripts\python.exe -m ruff check workers/python-runtime` | Passed (`All checks passed!`) | M8 Python worker lint gate clean |
| `workers\python-runtime\.venv\Scripts\python.exe -m pytest workers/python-runtime -q` | Passed (`20 passed in 3.16s`) | M8 Python worker v1.0/v1.1 and scientific/parametric suite |
| `workers\python-runtime\.venv\Scripts\python.exe -m pytest workers/rfem-python -q` | Passed (`94 passed in 8.46s`) | RFEM Python worker v1.0/v1.1 regression suite |
| `dotnet run --project workers/autocad-dotnet/tests/Cemp.AutoCad.Tests/Cemp.AutoCad.Tests.csproj -c Release --nologo` | Passed (`18/18` suites) | Verified C# `.NET` AutoCAD worker contracts, bridge, and core suites |
| `git diff --check` | Verified cleanly prior to commit | Zero conflict markers or trailing whitespace errors |

### DASK Workspace Separation

- `C:\Users\Berkay\Desktop\dask yarışma` remained strictly read-only throughout H2 and the H2 closure fix (no writes, moves, analyses, or model edits performed).

---

## 4. Scope Boundaries & Remaining Work (`H3`–`H8`)

- **Out of H2 Scope (Deferred per `CEMP_HARDENING_ROADMAP.md`):**
  - `H3`: AutoCAD 2027 & headless DXF entity expansion (`TEXT`/`MTEXT`/blocks/dimensions/transforms/plot) and live AutoCAD 2027 COM/pipe execution.
  - `H4`: Non-destructive Excel (`openpyxl`) patching & formula/COM recalculation.
  - `H5`: `ExtendedStructuralModel` MCP wiring, `cemp-dask` MCP exposure, `rfem.dynamic_results.extract`, and live RFEM 6.16 dynamic/surface execution.
  - `H6`: Primavera P6 hardening, PDF-to-Schedule worker, and offline SAP2000 `.NET` contract.
  - `H7`–`H8`: MCP tool consolidation/profiles and end-to-end DASK competition orchestration.
- **Cross-Platform CI (`windows-latest`, `ubuntu-latest`, `macos-latest`):**
  - Base H2 commit (`bbbab753ca133df86b1a9c6a9e5e9da528ed0220`): `Rust CI` Run `43753779354` passed across all 3 platforms (`windows-latest`, `ubuntu-latest`, `macos-latest`).
  - H2 closure commit (`214bb406cc06a86aa6e0331df241212ed2ef345a`): `Rust CI` Run [`43880672920`](https://github.com/berkaycari/civil-engineering-mcp-platform/actions/runs/43880672920) completed successfully:
    - `Validate (windows-latest)` — **Success** (`6m25s`)
    - `Validate (ubuntu-latest)` — **Success** (`3m44s`)
    - `Validate (macos-latest)` — **Success** (`1m38s`)
  - Note: `.NET` AutoCAD tests (`Cemp.AutoCad.Tests`) run on `windows-latest` only; `ubuntu-latest` and `macos-latest` execute the Rust workspace gates.
