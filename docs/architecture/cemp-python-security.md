# CEMP Python Worker Runtime Security Model

- **Status:** Accepted (M8)
- **Threat Boundary:** Rust CEMP Host (`cemp-python-runtime`, `apps/cemp-mcp`) $\leftrightarrow$ Supervised Python Worker Child Process (`workers/python-runtime`)

---

## 1. Explicit Prohibitions

The CEMP Python runtime is NOT a general-purpose scripting sandbox and strictly forbids:

1. Arbitrary code execution (`eval`, `exec`, inline code strings, client-supplied modules or `.py` paths).
2. Shell execution (`cmd.exe`, `powershell.exe`, `sh`, `bash`, `.bat`, `.ps1`, `.sh`) during discovery or launch.
3. Client-supplied interpreter executable paths (`interpreter`, `python_executable`, `python_path`, `script`, `code`, `module`, `command`, `shell` rejected at both MCP serde schema boundary via `deny_unknown_fields` and Rust runtime guard `ERR_PYTHON_ARBITRARY_EXECUTION_FORBIDDEN`).
4. Windows Store execution alias stubs (`WindowsApps\python.exe`) accepted by filename alone.
5. Parent environment leakage (`PYTHONPATH`, `PYTHONHOME`, `PYTHONSTARTUP`, API keys, tokens, passwords).
6. Auto-promotion of Python computation results to `VerificationLevel::EngineeringChecked`.

---

## 2. Isolation & Process Launch Controls

1. **Direct Process Execution:** `tokio::process::Command::new(&canonical_exe)` with explicit argument vector `["-I", "-u", canonical_entrypoint, "--worker-id", worker_mode]`. Never invokes a shell.
2. **Python Isolated Mode (`-I`):** Disables user-site directories, ignores `PYTHONPATH` / `PYTHONSTARTUP`, and prevents CWD sys.path injection while still resolving virtualenv site-packages for `.venv` interpreters. `run_worker.py` inserts only its own `os.path.dirname(os.path.realpath(__file__))`.
3. **Environment Scrubbing:** Calls `.env_clear()` on every probe and worker process, passing only minimal platform OS variables (`SystemRoot`/`SYSTEMROOT`/`WINDIR`/`TEMP`/`TMP` on Windows; `TMPDIR`/`LANG`/`LC_ALL` on Unix) plus `PYTHONUTF8=1`, `PYTHONIOENCODING=utf-8`, `PYTHONDONTWRITEBYTECODE=1`.
4. **Canonical Path Containment:** Entrypoint `run_worker.py` and `probe.py` are canonicalized and verified inside the trusted `worker_root`; candidates containing `..` parent traversal are rejected (`ERR_PYTHON_PATH_POLICY_VIOLATION`).
5. **Profile Enforcement:** Vendor-provided runtimes (`VendorProvided`) are never evaluated unless `allow_vendor_runtime = true` AND the target worker's trusted `PythonWorkerSpec.allowed_profiles` explicitly permits `VendorProvided` (`cemp-python-scientific` disallows vendor profiles by default).

---

## 3. Bounded Execution & Resource Safeguards

| Guard | Default Limit | Failure / Action |
| :--- | :--- | :--- |
| Max IPC Frame Size | 1 MiB (configurable up to 16 MiB) | `ERR_PYTHON_OUTPUT_TOO_LARGE` / `ERR_PYTHON_REQUEST_INVALID` (chunk-bounded stdout reader prevents unbounded line buffering) |
| Max JSON Depth | 32 levels | `ERR_PYTHON_REQUEST_INVALID` / `ERR_PYTHON_MALFORMED_RESPONSE` |
| Max Collection / String Len | 4,096 items / 65,536 chars | `ERR_PYTHON_REQUEST_INVALID` |
| Probe / Startup Timeout | 5s / 10s | Child killed & reaped (`ERR_PYTHON_PROBE_FAILED` / `ERR_PYTHON_WORKER_START_TIMEOUT`) |
| Execution / Shutdown Timeout | 15s / 3s | Worker killed cleanly on timeout (`ERR_PYTHON_EXECUTION_TIMEOUT`); broken worker never reused |
| Max Stderr Capture | 256 KiB, max 200 ring-buffer lines | Pipe continues draining so child never deadlocks; buffer capped (`stderr_truncated = true`) |
| Max Concurrent Ops / Workers | 8 ops / 4 workers | Fail-fast `ERR_PYTHON_CONCURRENCY_LIMIT_EXCEEDED` |
| Secret Redaction | `api_key`, `token`, `secret`, `password`, `Bearer` | Masked to `[REDACTED]` in Rust (`sanitize_secrets`) and Python (`redact_secrets`) diagnostics/stderr |

---

## 4. Platform Caveats

- Process spawning uses `kill_on_drop(true)` and awaits explicit `kill()` + `wait()` on timeouts/crashes/drop.
- Standard cross-platform `tokio::process::Child::kill()` terminates the Python worker process reliably; nested grandchild trees on Unix/Windows without OS job objects/process groups remain a documented limitation (mitigated because M8 registered operations are pure in-process Python computations that do not spawn child processes).
