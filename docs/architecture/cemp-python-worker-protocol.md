# CEMP Python Worker Protocol (`cemp.python.worker.v1`)

- **Status:** Accepted (M8)
- **Transport Envelope:** `cemp.worker.ipc` v1.0 (`crates/cemp-adapter-api/src/protocol.rs`), NDJSON over stdio (`stdin`/`stdout`)
- **Python Extension Version:** `cemp.python.worker.v1`
- **Diagnostic Probe Schema:** `cemp.python.probe.v1`

---

## 1. Transport Layer (`cemp.worker.ipc` v1.0)

Every frame between the Rust `PythonWorkerManager` and `workers/python-runtime/run_worker.py` uses `WorkerMessageEnvelope`:

- `protocol_version`: `{ "protocol_id": "cemp.worker.ipc", "major": 1, "minor": 0, "patch": 0 }`
- `correlation_id`: Unique exchange identifier (`corr-*`)
- `operation_id`: Distinct logical operation identifier (`op-*`, never equal to `correlation_id`)
- `extensions`: Optional extension map; during `WorkerHello`, the worker advertises `extensions["cemp.python.worker.v1"]` containing Python version, package inventory, runtime profile, `isolated_mode`, and available operation IDs.

Stdout is dedicated strictly to single-line NDJSON frames (bounded by `max_frame_bytes`, default 1 MiB, hard max 16 MiB). All diagnostics, startup banners, and trace output from Python go strictly to `stderr`.

---

## 2. Handshake Flow

1. **Host -> Worker (`host_handshake`)**:
   Host specifies `expected_worker_id` (`cemp-python-core` or `cemp-python-scientific`), `host_protocol_range`, and `max_frame_bytes`.
2. **Worker -> Host (`worker_hello`)**:
   Worker replies with `WorkerDescriptor` (`runtime: "Python"`, `capabilities`, `protocol_range`) and `extensions["cemp.python.worker.v1"]`.
3. **Rust Host Verification**:
   - Negotiates `cemp.worker.ipc` version via `negotiate_protocol_version`.
   - Intersects capabilities strictly via `negotiate_capabilities` (rejecting unregistered capabilities or schema/permission tampering).
   - Verifies `extensions["cemp.python.worker.v1"].worker_protocol_version == "cemp.python.worker.v1"`.
   - Verifies interpreter profile is permitted by `PythonWorkerSpec.allowed_profiles`.
4. **Host -> Worker (`host_handshake_response` or `handshake_rejection`)**:
   On failure, the host sends `handshake_rejection` and terminates the child process.

---

## 3. Operation Request & Response (`cemp.python.worker.v1`)

Inside `OperationRequestPayload.payload`:

```json
{
  "protocol_version": "cemp.python.worker.v1",
  "request_id": "req-0123456789abcdef",
  "operation_id": "cemp.parametric.rectangular_section.v1",
  "payload": { }
}
```

Inside `OperationResponsePayload.data` (and `error.details` on domain failures):

```json
{
  "protocol_version": "cemp.python.worker.v1",
  "request_id": "req-0123456789abcdef",
  "operation_id": "cemp.parametric.rectangular_section.v1",
  "status": "success",
  "result": { },
  "diagnostics": [
    {
      "code": "PARAMETRIC_EVALUATED",
      "severity": "info",
      "message": "...",
      "field": null,
      "recovery_hint": null
    }
  ],
  "provenance": {
    "protocol_version": "cemp.python.worker.v1",
    "input_sha256": "...",
    "output_sha256": "...",
    "engineering_certified": false,
    "executed_at_utc": "2026-11-15T00:00:00Z"
  },
  "verification_state": "NumericallyChecked"
}
```

---

## 4. Verification State Contract

Allowed worker-emitted `verification_state` values:

- `Computed`
- `ValidatedInput`
- `NumericallyChecked`
- `RequiresEngineeringReview`

Any worker attempt to return `EngineeringChecked` or `engineering_certified: true`, or IPC `verification_level >= WorkflowVerified`, is rejected with `ERR_PYTHON_VERIFICATION_LEVEL_FORBIDDEN`.

---

## 5. Graceful Shutdown

The host sends `shutdown_request` (`grace_period_ms`), awaits `shutdown_ack` and child exit, and enforces `kill()` + reap fallback if the worker does not exit within the configured timeout.
