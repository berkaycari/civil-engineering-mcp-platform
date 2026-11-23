# Milestone H1 — Core Security, Trust Boundaries, Manifest Locking, Persistent Runtime & Host Discovery Acceptance Record

- **Milestone:** `H1` (Post-M8 Hardening Phase 1, per `CEMP_HARDENING_ROADMAP.md`)
- **Date:** 2026-11-15
- **Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
- **Base H1 Commit:** `ccf0899aad95dd8c3007f95cd4040d932a32dce7`
- **Closure Commit:** `fix(hardening): close H1 atomic durability and roadmap consistency gaps` (`main` HEAD)
- **Status:** Accepted on Windows (`win32`) with atomic durability, crash recovery, multi-process lock contention tests, and `ROADMAP.md` synchronization closed; live GitHub Actions verification for Linux/macOS CI runs on push of the closure commit (`live AutoCAD 2027 GUI interactive pipe round-trips` and `live RFEM 6` E2E remain deferred to `H3`/`H5`/`H8`).

---

## 1. Implemented Deliverables

| Audit ID | Scope | Primary Files / Components |
| :--- | :--- | :--- |
| `SEC-001` | Python runtime trust boundaries: ignore untrusted workspace-local `<workspace>/workers/python-runtime` and `<workspace>/.venv` environments, enforce symlink/junction containment, and support SHA-256 script/package manifest integrity verification | `crates/cemp-python-runtime/src/{lib.rs, discovery.rs, manager.rs}`, `apps/cemp-mcp/src/workflows/python_runtime.rs`, `apps/cemp-mcp/tests/python_runtime_mcp_test.rs` |
| `SEC-002` | Unified fail-closed approval token security (`cemp.ptok.v1` HMAC-SHA256 + TTL bounds + payload digest + project/revision binding + persistent `.cemp/*.json` single-use nonce replay ledgers) across Excel, DXF quantity, AutoCAD, and RFEM mutations | `crates/cemp-project/src/{lib.rs, security.rs}`, `crates/cemp-project/tests/security_test.rs`, `apps/cemp-mcp/src/{tools.rs, workers/rfem.rs}`, `apps/cemp-mcp/src/workflows/{autocad.rs, dxf_quantity.rs}`, `apps/cemp-mcp/tests/{autocad_mutation_test.rs, dxf_quantity_workflow_test.rs}`, `workers/autocad-dotnet/src/Cemp.AutoCad.Core/Mutation/PreviewTokenHelper.cs` |
| `SEC-003` | Cross-process + intra-process OS advisory file locking (`acquire_advisory_lock`), transactional atomic persistence (`write_file_atomically` / `write_file_atomically_with_ops`), SHA-256 verified pre-replace backup staging, deterministic crash recovery (`recover_interrupted_write`), and centralized locking across manifest, nonce ledgers, Excel, DXF, RFEM, verification, and AutoCAD workflows | `crates/cemp-project/{Cargo.toml, src/{lib.rs, security.rs, manifest.rs}}`, `crates/cemp-project/tests/security_test.rs`, `apps/cemp-mcp/src/{tools.rs, workers/rfem.rs}`, `apps/cemp-mcp/src/workflows/{autocad.rs, rfem.rs, verification.rs}` |
| `PY-001` | Cross-platform OS process-tree containment (`ProcessContainmentGuard`, `prepare_std_command` — Windows Job Objects with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` / Unix process groups) wired into both CEMP worker process hosts and the Python runtime manager | `crates/cemp-adapter-api/src/{lib.rs, containment.rs}`, `crates/cemp-adapter-api/Cargo.toml`, `crates/cemp-python-runtime/src/manager.rs`, `apps/cemp-mcp/src/workers/process.rs` |
| `CORE-002` | Persistent `autocad_runtime: PersistentWorkerSlot` and `rfem_runtime: PersistentWorkerSlot` lifecycle on `CempServer` (`ScopedWorkerRuntime`, `ensure_worker_ready`, `shutdown_workers`) preserving `operation_ledger` and `WorkerAuditLog` across sequential MCP tool calls while preserving standalone `*_workflow` signatures | `apps/cemp-mcp/src/{lib.rs, tools.rs}`, `apps/cemp-mcp/src/workers/runtime.rs`, `apps/cemp-mcp/src/workflows/{autocad.rs, rfem.rs}`, `apps/cemp-mcp/tests/rfem_worker_test.rs` |
| `PLAT-001` & `ACAD-002` | Drive-agnostic Windows host discovery (`C:\`..`Z:\` via `EnvironmentDetector::windows_drive_roots()`, `CEMP_*_EXE` / `CEMP_*_INSTALL_DIR` / `DOTNET_ROOT` overrides) covering AutoCAD 2025–2027 (`R26.0`, verified with `D:\Autocad\AutoCAD 2027\acad.exe`), RFEM 6.16 (`D:\Dlubal\RFEM 6.16\bin\RFEM6.exe`), Microsoft Excel (`EXCEL.EXE`), Primavera P6, SAP2000, and .NET | `apps/cemp-mcp/src/{tools.rs, workers/rfem.rs, workflows/autocad.rs}`, `apps/cemp-mcp/tests/tools_test.rs` |
| `CORE-003` & `DASK-001` | Synchronized `ROADMAP.md` (`H1–H8` lifecycle, authoritative `H2` Canonical Core / Units Parity / Large-Payload IPC Transport / Worker Convergence, `H5` RFEM 6, `H3`/`H8` AutoCAD 2027, link to `CEMP_HARDENING_ROADMAP.md`) and documented the stable `target\release\cemp-mcp.exe` release launcher path | `ROADMAP.md`, `CEMP_HARDENING_ROADMAP.md`, `docs/milestones/security-runtime-hardening-acceptance-h1.md`, `target\release\cemp-mcp.exe` |

### 1.1 H1 Closure Additions (`SEC-003` Durability & `ROADMAP.md` Consistency)

1. **Transactional `write_file_atomically` (`crates/cemp-project/src/security.rs`):**
   - Resolves and canonicalizes target parent directory, validates non-directory / non-symlink / non-readonly targets, and stages payloads in collision-resistant same-directory `create_new` temporary files (`.{name}.cemp-tmp-{pid}-{uuid}`), followed by `write_all`, `flush`, `sync_all`, and Unix permission preservation.
   - Before modifying an existing destination, writes and verifies (SHA-256 + byte length) a synced recoverable backup `.{name}.cemp-bak` via synced backup staging `.{name}.cemp-bak-tmp-{pid}-{uuid}` and parent directory synchronization.
   - Replaces targets without an intentional delete-before-rename missing-target window using `fs::rename` on Unix and `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` on Windows (with bounded retry on transient `ERROR_ACCESS_DENIED` / `ERROR_SHARING_VIOLATION` / `ERROR_LOCK_VIOLATION` under concurrent Windows readers).
   - Automatically restores `.cemp-bak` if replacement or post-commit directory synchronization fails, preserves `.cemp-bak` if restoration itself fails, and exposes `recover_interrupted_write(&Path)` for deterministic crash recovery and safe stale artifact cleanup without deleting the only valid copy.
   - Serializes per-target writes through leaf OS advisory locks under `<temp_dir>/cemp-atomic-locks/<sha256>.lock` (strictly ordered after caller `.cemp/*.lock` guards).
2. **Caller Unification (`apps/cemp-mcp`):**
   - `apps/cemp-mcp/src/workers/rfem.rs` (`AnalysisLedger::read_and_update`), `apps/cemp-mcp/src/workflows/rfem.rs` (`persist_and_verify_result_bundle`, `verify_persisted_result_bundle_on_disk`), and `apps/cemp-mcp/src/workflows/verification.rs` (`verify_structural_model_workflow`) migrated from custom temp/unlocked JSON writes to `cemp_project::write_file_atomically`, `cemp_project::ArtifactManifest::register_artifact_with_lock`, and `.cemp/manifest.lock` advisory locking.
   - `apps/cemp-mcp/src/tools.rs` replaced its duplicate in-process `ACTIVE_WORKBOOK_LOCKS` table with non-blocking OS advisory locking (`cemp_project::acquire_advisory_lock(..., Duration::ZERO)`).
3. **Adversarial & Cross-Process Test Matrix (`crates/cemp-project/tests/security_test.rs`):**
   - Added 8 new tests covering first-time create, overwrite & permission/readonly enforcement, deterministic `AtomicFileOps` failure injection (`open_new_file`, `write_all`, `sync_file`, backup verification tamper, clean & missing-target `replace_file` failures, `sync_dir` rollback, double-failure backup preservation), `recover_interrupted_write` state machine, path-safety & lock-release-after-error checks, continuous reader consistency under concurrent writers, intra-process concurrent nonce/manifest/project contention, and real OS multi-process contention via child subprocesses (`counter`, `manifest`, and `SignedApprovalToken::verify_and_consume` replay race).
4. **Roadmap Alignment:**
   - Updated `ROADMAP.md` (`H1–H8` / `H2–H8`, `H2` authoritative title, `H5` RFEM attribution, `H3`/`H8` AutoCAD 2027) so no section contradicts `CEMP_HARDENING_ROADMAP.md`.

---

## 2. Verification & Quality Gate Results (Post-Final-Edit)

All Rust, C#, Python, and repository hygiene checks below were executed after the final code modification on Windows (`main`):

| Check Command | Outcome | Notes |
| :--- | :--- | :--- |
| `cargo fmt --check` | Passed (exit `0`) | Zero formatting diffs |
| `cargo check --workspace --all-targets` | Passed (exit `0`) | Zero errors across all 12 workspace members |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed (exit `0`) | Zero compiler or Clippy warnings |
| `cargo test --workspace --all-targets` | Passed (`460 passed, 0 failed, 0 ignored` across `69` test-result blocks) | Includes `10/10` tests in `cemp-project/tests/security_test.rs` with multi-process OS locking |
| `cargo test --workspace --release` | Passed (`462 passed, 0 failed, 0 ignored` across `80` test-result blocks, including doctests) | Full optimized release build + fail-closed `#[cfg(not(debug_assertions))]` checks |
| `cargo build --release -p cemp-mcp` | Passed (exit `0`) | Built `target\release\cemp-mcp.exe` (`29,829,632` bytes) |
| `dotnet build workers\autocad-dotnet\Cemp.AutoCad.sln -c Release --nologo` + `Cemp.AutoCad.Tests.exe` | Passed (`0` warnings, `0` errors; `18/18` suites passed) | Verified C# `.NET` (`net10.0` / `net10.0-windows`) contracts, core, plugin, and `PreviewTokenHelper` |
| `workers\python-runtime\.venv\Scripts\ruff.exe check workers\python-runtime` | Passed (`All checks passed!`) | Python lint gate clean |
| `workers\python-runtime\.venv\Scripts\pytest.exe workers\python-runtime\tests -q` | Passed (`16 passed in 0.84s`) | Core, parametric, and scientific Python worker tests |
| `workers\python-runtime\.venv\Scripts\pytest.exe workers\rfem-python\tests -q` | Passed (`92 passed in 7.37s`) | RFEM Python worker regression suite |
| `git diff --check` | Verified cleanly prior to commit | Zero whitespace / conflict marker issues |

### Host Binary Discovery Evidence (Local Windows Machine)

Observed via `cemp-mcp` / PowerShell host inspection:
- `D:\Autocad\AutoCAD 2027\acad.exe` present (`True`)
- `D:\Dlubal\RFEM 6.16\bin\RFEM6.exe` present (`True`)
- `C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE` registered (`HKLM\SOFTWARE\Microsoft\Office\16.0\ClickToRunStore\Applications\Excel`)
- `C:\Program Files\dotnet\dotnet.exe` present

### DASK Workspace Separation

- `C:\Users\Berkay\Desktop\dask yarışma` remained strictly read-only throughout H1 and the H1 closure work (no writes, moves, analyses, or model edits).

---

## 3. Known Limitations & Unverified Scope

- **Windows Directory `fsync` OS Constraint:** On Unix (`ubuntu-latest` / `macos-latest`), `platform_sync_dir` calls `File::open(dir)?.sync_all()` (`fsync`/`F_FULLFSYNC`), ignoring only descriptor-unsupported filesystem errors while failing closed on real I/O or permission errors. On Windows, standard non-elevated user processes cannot call `FlushFileBuffers` (`sync_all`) on a directory handle (`ERROR_ACCESS_DENIED`); therefore Windows durability relies on `tmp_file.sync_all()`, SHA-256 verified `bak_file.sync_all()`, and `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`.
- **Windows Concurrent Reader Sharing Window:** Because `std::fs::read` on Windows opens files without `FILE_SHARE_DELETE`, `MoveFileExW` retries transiently (`<= 16 * 5 ms`) on `ERROR_ACCESS_DENIED` / `ERROR_SHARING_VIOLATION` / `ERROR_LOCK_VIOLATION` before failing cleanly; an external Windows process keeping an unshared handle indefinitely still fails replacement while preserving the original file intact.
- **Cross-platform CI (Linux / macOS):** Windows quality gates passed locally after final edits; `ubuntu-latest` and `macos-latest` CI matrix validation runs in GitHub Actions (`.github/workflows/rust-ci.yml`) after pushing the H1 closure commit to `origin/main`.
- **Live Host Application GUI Sessions:** AutoCAD 2027 GUI named-pipe round-trips and live RFEM 6.16 COM/gRPC solver execution with a running interactive host window were not executed during H1 (live engine/GUI E2E hardening belongs to `H3`, `H5`, and `H8`).
- **Release Signing Key Requirement:** By design (`crates/cemp-project/src/security.rs`), programmatic test-key injection is disabled at compile time in release builds (`cfg(not(debug_assertions))`); release binaries (`target\release\cemp-mcp.exe`) require `CEMP_APPROVAL_KEY` (or legacy `CEMP_RFEM_APPROVAL_KEY`, `>= 32` bytes) in the process environment for any state-mutating workflow.
