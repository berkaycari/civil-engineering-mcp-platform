# RFEM 6 Compatibility Matrix

**Milestone:** M6.8 — Packaging, Compatibility & Reliability Acceptance  
**Worker:** `cemp-rfem` (`workers/rfem-python`, `implementation_version = "0.1.0"`)  
**IPC Protocol:** `cemp.worker.ipc v1.0` (`DEFAULT_MAX_IPC_FRAME_BYTES = 1 MiB`)  
**Policy Module:** `workers/rfem-python/compatibility.py`

## 1. Compatibility Status Semantics

CEMP evaluates every RFEM runtime environment deterministically before issuing Core API mutations, solver calls, or result extractions:

| Status | Meaning | Live Core API Behavior |
| :--- | :--- | :--- |
| `VERIFIED` | Exact match against tested baseline (`RFEM 6.16.0006.370`, `dlubal.api 2.16.6.370`, Windows x86_64, Python `3.12.2`). | Allowed |
| `SUPPORTED` | Same tested minor/API family (`RFEM 6.16.*`, `dlubal.api 2.16.*`, Python `3.12.x`–`3.13.x`, Windows x86_64). | Allowed |
| `UNVERIFIED` | Same major family (e.g., `RFEM 6.17+`) without milestone verification. | **Fail-closed** (`ERR_RFEM_VERSION_UNSUPPORTED`) unless explicitly overridden by future policy |
| `UNSUPPORTED` | Older unsupported RFEM release (`< 6.16`, e.g. RFEM 5 or 6.15) or missing required feature/add-on. | **Fail-closed** (`ERR_RFEM_VERSION_UNSUPPORTED` / `ERR_RFEM_CAPABILITY_UNSUPPORTED`) |
| `INCOMPATIBLE` | Breaking `dlubal.api` major/minor mismatch (not `2.16.*`), RFEM major mismatch, or Python `< 3.12` / `>= 3.14`. | **Fail-closed** (`ERR_RFEM_API_VERSION_INCOMPATIBLE` / `ERR_RFEM_RUNTIME_INCOMPATIBLE`) |
| `UNKNOWN` | RFEM or `dlubal.api` version could not be determined from PE FileVersion, `importlib.metadata`, or `get_application_info()`. | **Fail-closed** in live mode (`ERR_RFEM_VERSION_UNKNOWN`) |

## 2. Verified Baseline Matrix

| Component | Verified Baseline | Supported Range | Incompatible / Refused |
| :--- | :--- | :--- | :--- |
| **Dlubal RFEM** | `6.16.0006.370` | `6.16.*` | `< 6.16`, `6.17+` (unverified), `5.*`, unknown |
| **`dlubal.api` Python SDK** | `2.16.6.370` | `2.16.*` | `!= 2.16.*`, unknown in live mode |
| **Python Interpreter** | `3.12.2` | `>= 3.12.0, < 3.14.0` | `< 3.12` or `>= 3.14` |
| **Operating System (Live RFEM)** | Windows 11 (`win32`) | Windows (`win32` / `windows`) | Linux / macOS (live RFEM blocked; offline/mock CI supported) |
| **CPU Architecture** | `x86_64` / `AMD64` | `x86_64` / `AMD64` | Other architectures |
| **CEMP Worker IPC** | `cemp.worker.ipc v1.0` | Major `1`, Minor `0` | Major `!= 1` |

## 3. Feature-Level Capability Independence

Capabilities are evaluated independently so a missing dynamic add-on does not falsely block static analysis:

| Capability Key | Required Base | Add-on / Option Requirement |
| :--- | :--- | :--- |
| `static_analysis` | RFEM 6.16 + `dlubal.api 2.16` | None (Core RFEM) |
| `surfaces_and_orthotropic` | RFEM 6.16 + `dlubal.api 2.16` | None (Core RFEM 2D/orthotropic entities) |
| `modal_analysis` | RFEM 6.16 + `dlubal.api 2.16` | `MODAL` / `MODAL_ANALYSIS` add-on (`ERR_DYNAMIC_ADDON_UNAVAILABLE` / `ERR_RFEM_CAPABILITY_UNSUPPORTED` when absent) |
| `time_history_analysis` | RFEM 6.16 + `dlubal.api 2.16` | `TIME_HISTORY` / `TIME_HISTORY_ANALYSIS` add-on |
| `dynamic_result_extraction` | RFEM 6.16 + `dlubal.api 2.16` | Modal or Time-History add-on |

## 4. Fail-Closed Error Codes

| Error Code | Trigger | Retryable |
| :--- | :--- | :--- |
| `ERR_RFEM_VERSION_UNSUPPORTED` | RFEM `< 6.16` or unverified `6.17+` | `false` |
| `ERR_RFEM_API_VERSION_INCOMPATIBLE` | `dlubal.api` outside `2.16.*` or RFEM major mismatch | `false` |
| `ERR_RFEM_VERSION_UNKNOWN` | Missing RFEM / `dlubal.api` version during live preflight | `false` |
| `ERR_RFEM_RUNTIME_INCOMPATIBLE` | Python interpreter outside `3.12.0 ..< 3.14.0` | `false` |
| `ERR_RFEM_CAPABILITY_UNSUPPORTED` | Operation requires a capability whose status is `UNSUPPORTED`, `INCOMPATIBLE`, or `UNAVAILABLE` | `false` |
| `ERR_RFEM_API_QUOTA_EXHAUSTED` | Server-side `SubscriptionInfo` or gRPC reports quota exhausted | `false` |
| `ERR_RFEM_LICENSE_EXPIRED` | License expired / unavailable / entitlement revoked | `false` |
| `ERR_DYNAMIC_ADDON_UNAVAILABLE` | Modal / Time-History add-on unlicensed or revoked between preview and solve | `false` |
| `ERR_GRPC_UNAVAILABLE` / `ERR_CONNECTION_LOST` | gRPC `UNAVAILABLE`, `ConnectionRefusedError`, `ConnectionResetError`, `BrokenPipeError` | Read-only only (`false` for mutations/solver) |
| `ERR_GRPC_CANCELLED` / `ERR_GRPC_TIMEOUT` | gRPC `CANCELLED` or `DEADLINE_EXCEEDED` | Read-only timeout only (`false` for solver) |
| `ERR_API_AUTH_REJECTED` | `UNAUTHENTICATED` / `PERMISSION_DENIED` / invalid API key | `false` |
