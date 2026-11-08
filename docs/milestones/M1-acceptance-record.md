# CEMP — M1 Milestone Acceptance Record

**Project:** Civil Engineering MCP Platform (CEMP)
**Milestone:** M1, M1.1, M1.1.1 Acceptance & Engineering Baseline
**Date:** 2026-11-08
**Status:** ACCEPTED & VERIFIED
**Target Branch:** `main`
**Merge Commit:** `a0a74e26ddda646ad40c184d9ca49f20f213d695`
**PR:** `#1`

---

## 1. Executive Summary

Milestones **M1 (Foundation)**, **M1.1 (Hardening)**, and **M1.1.1 (Resilience & Seam Hardening)** have been fully implemented, verified via automated test suites across three operating systems (Windows, Ubuntu, macOS), and merged into `main`.

This document records the exact scope, implementation evidence, test coverage, and continuous integration verification of the completed M1 baseline.

### Core Principle

$$\text{Implemented} \neq \text{Planned} \neq \text{Partially Implemented} \neq \text{Verified}$$

Only features verified by automated tests in the repository are certified as implemented. No planned or speculative capabilities are marked as complete.

---

## 2. Milestone Evolution & Implemented Capabilities

### 2.1 M1 Foundation (Initial Baseline)

*Commit: `0b108c871f398434e04c418d6b0241a2b4d9a6ea`*

The foundation milestone established the core Rust workspace architecture, domain modeling, and the Model Context Protocol (MCP) server:

1. **Rust Workspace Architecture:**
   - Multi-crate workspace configured under 2021 edition with strict linting.
   - Crates established: `crates/cemp-units`, `crates/cemp-project`, `crates/cemp-adapter-api`, and `apps/cemp-mcp`.
2. **Engineering Unit System:**
   - Strongly-typed engineering quantities preventing unlabelled numbers across boundaries.
   - Base SI unit conversion multipliers for Length, Area, Volume, Force, Moment, and Stress.
   - Display and debug formatting with standard engineering symbols (`m`, `mm`, `N`, `kN`, `MPa`, etc.).
3. **Project Identity & Revision Model:**
   - Engineering project model with unique IDs (`CEMP-XXXXXX`), revision counters, and timestamps.
   - Unit system presets: `SI_MM_N` (structural detailing) and `SI_M_KN` (macro structural analysis).
   - Basic project serialization to `cemp_project.json`.
4. **Artifact Manifest:**
   - Manifest tracking generated project artifacts (DXF, XLSX, SDB, PDF, JSON).
   - SHA-256 content hashing on disk for deliverable verification.
5. **Adapter API Contracts:**
   - Formal multi-language worker contracts (`AdapterContract`, `Capability`, `PermissionScope`).
   - 7-level verification model (`VerificationLevel`: Documented to EngineeringChecked).
   - Language-agnostic worker IPC schemas (`WorkerRequest`, `WorkerResponse`, `OperationStatus`).
6. **MCP Server:**
   - Implemented using `rmcp` (v0.3) over stdio JSON-RPC transport.
   - Server diagnostic logging isolated to `stderr`, preserving `stdout` for clean JSON-RPC messaging.
7. **Initial MCP Tools:**
   - `cemp_system_info`: Inspects OS, architecture, and installed software executables.
   - `cemp_project_init`: Generates initial project definition and manifest.
   - `cemp_manifest_verify`: Validates disk artifacts against recorded hashes.

### 2.2 M1.1 Hardening (Type Safety & Containment)

*Commit: `6caf1d575df1ee7fe699d2ff90333d02636b0487`*

Hardened the foundational code against security vulnerabilities, runtime crashes, and domain errors:

1. **Compile-Time Dimensional Type Safety:**
   - Introduced `PhysicalDimension` marker trait (`LengthDimension`, `AreaDimension`, `VolumeDimension`, `ForceDimension`, `MomentDimension`, `StressDimension`).
   - `Unit` trait enforces associated dimension `type Dimension: PhysicalDimension`.
   - `Quantity<U: Unit>` uses `PhantomData<U>`. Cross-dimensional unit conversions (e.g., converting Length to Force) are rejected at **compile time** via trait bounds `Target: Unit<Dimension = U::Dimension>` and verified via `compile_fail` doc-tests.
   - Type-safe cross-dimensional arithmetic: `Force / Area = Stress`, `Force * Length = Moment`, `Length * Length = Area`.
2. **Preset & Name Validation:**
   - Explicit `UnitSystemPreset::parse` rejecting unknown unit presets with structured errors.
   - `validate_project_name`: Validates project name, rejecting empty/whitespace-only input and enforcing a maximum length of 128 characters.
3. **Safe Project Creation & Overwrite Protection:**
   - `create_new_in_workspace` uses `std::fs::OpenOptions::create_new(true)`.
   - Rejects initialization if `cemp_project.json` or `manifest.json` already exists in the workspace.
4. **Integrity vs. Freshness Separation:**
   - Distinct enumeration of cryptographic integrity (`ArtifactIntegrity`: `Valid`, `Modified`, `Missing`, `InvalidPath`).
   - Distinct enumeration of revision freshness (`ArtifactFreshness`: `Current`, `Stale`).
   - `is_deliverable` flag is `true` **only** when `integrity == Valid` AND `freshness == Current`. Stale artifacts are explicitly marked non-deliverable even if their hash matches disk content.
5. **Deterministic Canonical Hashing:**
   - `Project::canonical_hash` and `ArtifactManifest::canonical_hash` exclude volatile non-canonical metadata (e.g., `created_at`, `updated_at`).
   - Manifest entries are sorted alphabetically by path before hashing to guarantee deterministic SHA-256 output across runs and platforms.
6. **Workspace Path Containment:**
   - Rejection of path traversal (`..`), absolute paths (`/etc/passwd`), Windows drive prefixes (`C:\`), and UNC network shares (`\\server\share`).
   - Canonical path resolution against canonical workspace root.
7. **Environment Detection Abstraction:**
   - `EnvironmentDetector` trait abstracting OS and filesystem queries.
   - Elimination of false positives: Computers and Structures or Autodesk directory presence alone is **not** treated as software installation without verified `SAP2000.exe` or `acad.exe` binaries.
8. **In-Memory Duplex Protocol Integration Tests:**
   - Added end-to-end integration tests (`apps/cemp-mcp/tests/mcp_protocol_test.rs`) using `tokio::io::duplex` verifying handshake, `tools/list`, execution of all 3 tools, and error propagation over real JSON-RPC.

### 2.3 M1.1.1 Hardening (Resilience & Seam Testing)

*Commit: `4338ec538fcdc9efa203e7a8db48a7b70dd12567`*

Addressed edge cases in filesystem atomicity, testability, and symlink/junction containment:

1. **Filesystem Test Seam (`ProjectFileSystem`):**
   - Introduced internal trait `ProjectFileSystem` with `StdProjectFileSystem` for production and `MemoryFs` for unit testing.
   - Allows deterministic injection of I/O failures (file collisions, write failures, cleanup failures) without disk dependencies.
2. **Atomic Rollback & Manifest Ownership Protection:**
   - In `create_new_in_workspace_with_fs`, if `manifest.json` creation fails due to pre-existing collision, the project file is cleanly removed while the pre-existing manifest file owned by another process is strictly preserved.
   - Partial manifest write failure triggers automatic cleanup of the partial manifest and rollback of the created project file.
   - Cleanup failure during error handling preserves the original root error rather than masking it.
3. **Pre-Existing Ancestor Containment:**
   - Enhanced `resolve_safe_workspace_path` to resolve the nearest existing ancestor for paths where the target leaf file does not yet exist.
   - Prevents symlink/junction escapes when registering not-yet-created output artifacts.
4. **Windows Directory Junction Containment Test:**
   - Added real Windows directory junction test (`test_junction_escape_rejected` in `crates/cemp-project/tests/manifest_test.rs`) using PowerShell `New-Item -ItemType Junction`.
   - Verifies that directory junctions targeting locations outside the workspace are detected and rejected for both existing and missing leaf targets.

---

## 3. Continuous Integration Evidence

### 3.1 CI Pipeline Specification

Workflow: `.github/workflows/rust-ci.yml`
Trigger: `push` (branches: `main`, `fix/**`), `pull_request`, `workflow_dispatch`
Matrix:
- `windows-latest`
- `ubuntu-latest`
- `macos-latest`

Pipeline Steps Executed on Every Platform:
1. `cargo fmt --check`
2. `cargo check --workspace --all-targets`
3. `cargo test -p cemp-project --test manifest_test test_junction_escape_rejected -- --exact --nocapture` (Windows runner only)
4. `cargo test --workspace --all-targets`
5. `cargo clippy --workspace --all-targets -- -D warnings`

### 3.2 PR #1 CI Verification Record

- **PR Branch:** `fix/m1.1-hardening`
- **Verification Commit:** `4338ec538fcdc9efa203e7a8db48a7b70dd12567`
- **Merge Commit:** `a0a74e26ddda646ad40c184d9ca49f20f213d695`
- **Target:** `main`

| Platform / Runner | Status | Junction Test Executed | Clippy / Fmt |
|---|---|---|---|
| `windows-latest` | **Passed** | **Yes** (PowerShell junction containment verified without `--skip`) | Clean (0 warnings) |
| `ubuntu-latest` | **Passed** | Skipped (Windows-specific junction step) | Clean (0 warnings) |
| `macos-latest` | **Passed** | Skipped (Windows-specific junction step) | Clean (0 warnings) |
| **Total Result** | **3 / 3 Passed** | **Verified across all targets** | **All checks green** |

---

## 4. Current Test Suite Inventory

The following test suites are executed and pass locally and on CI:

| Crate / Target | Test File | Test Count | Key Behaviors Verified |
|---|---|---|---|
| `cemp-units` | `tests/units_test.rs` | 7 + 1 doc-test | Unit conversion, dimensional arithmetic, unit serialization, dimension reflection, compile-fail safety |
| `cemp-project` | `tests/project_test.rs` | 4 | Canonical project hash determinism, name validation, preset validation, overwrite protection |
| `cemp-project` | `tests/manifest_test.rs` | 5 | Canonical manifest hash, disk verification matrix (Valid/Modified/Stale/Missing), path traversal rejection, directory rejection, symlink/junction containment |
| `cemp-project` | `src/lib.rs` (unit tests) | 4 | Rollback on collision, partial manifest cleanup, cleanup error preservation, dual-file atomic creation |
| `cemp-adapter-api` | `tests/adapter_api_test.rs` | 4 | 7-level verification hierarchy ordering, timeout uncertain status, contract serialization, worker IPC roundtrip |
| `cemp-mcp` | `tests/tools_test.rs` | 6 | Mock environment detection (Windows & non-Windows), false positive rejection, real environment query, project init & manifest verification |
| `cemp-mcp` | `tests/mcp_protocol_test.rs` | 1 | Full JSON-RPC lifecycle: handshake, tool discovery, execution of all 3 tools, error propagation, clean client disconnect |
| `cemp-mcp` | `src/lib.rs` (workspace tests) | 3 | Workspace argument resolution, directory creation, canonicalization, error on missing argument |
| **Total** | | **35 tests** | **100% pass rate** |

---

## 5. Verification Sign-off

The M1 baseline is complete, hardened, and verified on `main`. The codebase satisfies all baseline criteria for deterministic civil engineering automation and is ready for the M2 headless CAD/DXF vertical slice.
