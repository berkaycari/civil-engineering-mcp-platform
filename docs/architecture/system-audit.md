# CEMP — System Architecture Audit & Engineering Status Baseline

**Document Version:** 1.0.0
**Audit Date:** 2026-11-08
**Repository Branch:** `main`
**Reference Commit:** `a0a74e26ddda646ad40c184d9ca49f20f213d695`
**Platform Version:** CEMP 0.1.0

---

## 1. Architectural Baseline & Code Audit

This audit evaluates the codebase strictly on what is written and verified in the repository.

$$\text{Implemented} \neq \text{Planned} \neq \text{Partially Implemented} \neq \text{Verified}$$

### 1.1 Detailed Codebase Audit (14 Audit Questions)

#### 1. What crates currently exist in the repository?
The project is configured as a Cargo workspace (`Cargo.toml`) containing four crates:
- `crates/cemp-units`: Library crate providing physical dimension type safety and unit conversions.
- `crates/cemp-project`: Library crate providing project identity, revision tracking, atomic workspace storage, and artifact manifest verification.
- `crates/cemp-adapter-api`: Library crate defining multi-language worker contracts, IPC protocol, capability definitions, and verification models.
- `apps/cemp-mcp`: Application and library crate implementing the Model Context Protocol (MCP) server, tool routing, and platform detection.

#### 2. What is the explicit responsibility of each crate?
- **`cemp-units` (`crates/cemp-units/src/lib.rs`):**
  Prevents raw dimensionless numbers across domain and adapter boundaries. Implements compile-time physical dimension verification using Rust associated types and trait bounds. Supports dimensional arithmetic and Serde serialization that preserves unit symbols.
- **`cemp-project` (`crates/cemp-project/src/lib.rs`, `crates/cemp-project/src/manifest.rs`):**
  Defines project identity (`Project`), revision bumping (`bump_revision`), unit presets (`UnitSystemPreset`), deterministic canonical SHA-256 hashing (`canonical_hash`), and atomic project creation with rollback (`create_new_in_workspace`). Manages artifact manifests (`ArtifactManifest`), cryptographic disk integrity (`ArtifactIntegrity`), revision freshness (`ArtifactFreshness`), and workspace containment (`resolve_safe_workspace_path`).
- **`cemp-adapter-api` (`crates/cemp-adapter-api/src/lib.rs`):**
  Establishes language-agnostic worker contracts (`AdapterContract`, `Capability`), the 7-level verification model (`VerificationLevel`), permission scopes (`PermissionScope`), and worker IPC protocols (`WorkerRequest`, `WorkerResponse`, `OperationStatus`).
- **`cemp-mcp` (`apps/cemp-mcp/src/lib.rs`, `apps/cemp-mcp/src/tools.rs`, `apps/cemp-mcp/src/main.rs`):**
  Provides the MCP server implementation using `rmcp` v0.3 over stdio JSON-RPC. Resolves and canonicalizes the project workspace directory (`resolve_workspace_dir`). Inspects the host environment and software installations (`handle_system_info`). Routes and executes MCP tools.

#### 3. What tools does the MCP server actually expose?
The server exposes three tools via `rmcp` tool macros (`apps/cemp-mcp/src/lib.rs:43-92`):
1. `cemp_system_info`: Inspects host OS, CPU architecture, workspace path, executable presence of AutoCAD (`acad.exe`) and SAP2000 (`SAP2000.exe`), .NET runtime/SDK status, and active CEMP profiles.
2. `cemp_project_init`: Initializes a new civil/structural project definition with deterministic short ID (`CEMP-XXXXXX`), revision 1, `cemp_project.json`, and initial `manifest.json`.
3. `cemp_manifest_verify`: Performs disk-level SHA-256 integrity verification and revision freshness checks on all registered artifacts in `manifest.json`.

#### 4. What are the input and output schemas for each tool?
- **`cemp_system_info`:**
  - *Input:* No arguments required (`arguments: None`).
  - *Output:* JSON object serialized from `SystemInfoReport` (`apps/cemp-mcp/src/tools.rs:53`):
    ```json
    {
      "os": "windows",
      "arch": "x86_64",
      "workspace_path": "C:\\path\\to\\workspace",
      "autocad_installed": false,
      "autocad_details": "...",
      "sap2000_installed": false,
      "sap2000_details": "...",
      "dotnet_runtime_installed": true,
      "dotnet_sdk_installed": true,
      "cemp_version": "0.1.0",
      "active_profiles": ["core", "project", "units"]
    }
    ```
- **`cemp_project_init`:**
  - *Input:* JSON object matching `ProjectInitParams` (`apps/cemp-mcp/src/lib.rs:20`):
    - `project_name: String` (Required, 1 to 128 characters, cannot be whitespace-only).
    - `unit_preset: Option<String>` (Optional, `"SI_MM_N"` or `"SI_M_KN"`, defaults to `"SI_MM_N"`, invalid strings rejected).
  - *Output:* Success returns `ProjectInitResult` (`apps/cemp-mcp/src/tools.rs:201`):
    ```json
    {
      "success": true,
      "project_id": "CEMP-B5E34A12",
      "project_name": "Suspension Bridge 2026",
      "revision": 1,
      "unit_system": "SI_MM_N",
      "project_file": "cemp_project.json",
      "manifest_file": "manifest.json",
      "canonical_project_hash": "...",
      "canonical_manifest_hash": "..."
    }
    ```
    Failure returns `CallToolResult::error` with details (e.g., project name validation, unknown preset, or pre-existing project collision).
- **`cemp_manifest_verify`:**
  - *Input:* JSON object matching `ManifestVerifyParams` (`apps/cemp-mcp/src/lib.rs:28`):
    - `manifest_file: Option<String>` (Optional, defaults to `"manifest.json"`, subject to path containment).
  - *Output:* Success returns `ManifestVerificationReport` (`crates/cemp-project/src/manifest.rs:108`):
    ```json
    {
      "project_id": "CEMP-B5E34A12",
      "project_revision": 1,
      "is_all_valid": true,
      "total_artifacts": 1,
      "valid_count": 1,
      "modified_count": 0,
      "missing_count": 0,
      "stale_count": 0,
      "items": [
        {
          "path": "drawings/beam.dxf",
          "integrity": "Valid",
          "freshness": "Current",
          "is_deliverable": true,
          "expected_sha256": "...",
          "actual_sha256": "...",
          "size_bytes": 1024,
          "error_details": null
        }
      ]
    }
    ```

#### 5. What physical dimensions and units does the unit system support?
Supported dimensions and units in `crates/cemp-units/src/lib.rs`:
- **Length (`LengthDimension`):** `Meter` (`"m"`, base: 1.0), `Millimeter` (`"mm"`, base: 0.001)
- **Area (`AreaDimension`):** `SquareMeter` (`"m²"`, base: 1.0), `SquareMillimeter` (`"mm²"`, base: 1e-6)
- **Volume (`VolumeDimension`):** `CubicMeter` (`"m³"`, base: 1.0), `CubicMillimeter` (`"mm³"`, base: 1e-9)
- **Force (`ForceDimension`):** `Newton` (`"N"`, base: 1.0), `Kilonewton` (`"kN"`, base: 1000.0)
- **Moment (`MomentDimension`):** `NewtonMeter` (`"N·m"`, base: 1.0), `KilonewtonMeter` (`"kN·m"`, base: 1000.0), `NewtonMillimeter` (`"N·mm"`, base: 0.001)
- **Stress / Pressure (`StressDimension`):** `Pascal` (`"Pa"`, base: 1.0), `KiloPascal` (`"kPa"`, base: 1000.0), `MegaPascal` (`"MPa"`, base: 1e6)

#### 6. How is compile-time dimensional safety enforced?
Enforced in `crates/cemp-units/src/lib.rs`:
- **Marker Traits & Associated Types:**
  ```rust
  pub trait PhysicalDimension: Copy + Clone + PartialEq + Eq + fmt::Debug + 'static { ... }
  pub trait Unit: Copy + Clone + PartialEq + fmt::Debug + 'static {
      type Dimension: PhysicalDimension;
      fn to_base_factor() -> f64;
  }
  ```
- **PhantomData Parameterization:**
  `Quantity<U: Unit>` encapsulates `value: f64` and `_marker: PhantomData<U>`.
- **Compile-Time Trait Bound on Conversion:**
  ```rust
  pub fn to<Target>(&self) -> Quantity<Target>
  where
      Target: Unit<Dimension = U::Dimension>,
  ```
  Attempting to convert across mismatched dimensions (e.g., `let f: ForceN = length.to();`) generates a compile error (`compile_fail` doc-test verified at `lib.rs:352`).
- **Algebraic Operator Overloading:**
  Explicit `Mul` and `Div` implementations enforce physical laws at compile time:
  - `Quantity<Newton> / Quantity<SquareMillimeter> -> Quantity<MegaPascal>`
  - `Quantity<Meter> * Quantity<Kilonewton> -> Quantity<KilonewtonMeter>`
  - `Quantity<Meter> * Quantity<Meter> -> Quantity<SquareMeter>`
  Unsupported combinations (e.g. adding Length to Force) fail to compile due to missing trait implementations.

#### 7. How is the project manifest created and verified?
- **Creation (`crates/cemp-project/src/lib.rs:133`, `crates/cemp-project/src/manifest.rs:122`):**
  Initialized via `Project::create_new_in_workspace` with `manifest_version: "1.1.0"`, project ID, and revision 1. Artifacts are registered via `add_artifact_from_file`, which resolves the relative path, computes the SHA-256 hash, determines file size, and sets `source_revision = project_revision`.
- **Verification (`crates/cemp-project/src/manifest.rs:237`):**
  `verify_on_disk` reads every registered artifact entry, resolves the safe workspace path, checks disk presence, verifies it is a file (not a directory), and recalculates its SHA-256 hash.

#### 8. How does hashing and artifact freshness logic work?
- **Deterministic Canonical Hashing:**
  Volatile timestamps (`created_at`, `updated_at`) are excluded from canonical hashing.
  - In `Project::canonical_hash` (`crates/cemp-project/src/lib.rs:228`), only `id`, `name`, `revision`, and `unit_system` are serialized and hashed with SHA-256.
  - In `ArtifactManifest::canonical_hash` (`crates/cemp-project/src/manifest.rs:192`), entries are sorted alphabetically by path, volatile timestamps are excluded, and the normalized JSON is hashed with SHA-256.
- **Freshness vs. Integrity Separation:**
  - `ArtifactIntegrity`: `Valid` (hash matches), `Modified` (hash mismatch/tampered), `Missing` (file not found), `InvalidPath` (security escape or directory).
  - `ArtifactFreshness`: `Current` (source revision == current project revision), `Stale` (source revision < current project revision).
  - `is_deliverable`: Boolean that is `true` **strictly if** `integrity == Valid` AND `freshness == Current`. A file with matching hash but outdated revision is marked `is_deliverable: false`.

#### 9. What attack scenarios does workspace path containment defend against?
Implemented in `crates/cemp-project/src/manifest.rs` (`resolve_safe_workspace_path`, `normalize_rel_path_str`):
- **Path Traversal Attacks:** Blocks relative paths containing `..` or `.` components.
- **Absolute Path Injection:** Blocks Unix root paths (`/etc/passwd`), double-slash network paths (`//share`), Windows absolute paths (`C:\Windows\...`), and UNC paths (`\\server\share`).
- **Symlink & Windows Junction Escapes:** Resolves canonical paths (`canonicalize()`) for existing files as well as the nearest existing ancestor for not-yet-created targets. If the canonical path does not start with the canonical workspace root, it is rejected with `ManifestError::WorkspaceEscape`.
- **Directory Masquerading:** Blocks directories registered where files are expected (`ManifestError::IsADirectory`).
- **Concurrency Boundary Note:** The codebase explicitly documents that canonicalization is not an OS-level race-free directory handle; concurrent filesystem mutation by untrusted processes during resolution must be prevented at the OS process boundary.

#### 10. What contracts does the Adapter API define?
Defined in `crates/cemp-adapter-api/src/lib.rs`:
- `AdapterContract`: Specifies adapter name, version, runtime (`Rust`, `Python`, `DotNet`, `ExternalProcess`), target application (`AutoCad`, `HeadlessDxf`, `Sap2000`, `Excel`, `Generic`), supported platforms, and capabilities.
- `Capability`: Name, description, permission scope, approval requirement, preview support.
- `PermissionScope`: `ReadOnly`, `MutationPreview`, `MutationApply`, `Destructive`, `AnalysisRun`, `DeliverableExport`.
- `VerificationLevel`: 7-level hierarchy (1: `Documented`, 2: `Discovered`, 3: `Called`, 4: `ApiSuccess`, 5: `ContractVerified`, 6: `WorkflowVerified`, 7: `EngineeringChecked`).
- `WorkerRequest` & `WorkerResponse`: Language-agnostic JSON-RPC IPC schemas with correlation IDs, revision preconditions, timeouts, and verification metadata.
- `OperationStatus`: `Success`, `Failed`, `UncertainTimeout` (timeout during external mutation requiring state reconciliation).

#### 11. Which integrations are genuinely implemented in code?
- **CEMP MCP Server:** Full stdio JSON-RPC protocol lifecycle (`apps/cemp-mcp/src/lib.rs`).
- **Host & Environment Detection:** Detection of OS, architecture, .NET runtime/SDK directory presence (`apps/cemp-mcp/src/tools.rs`).
- **Executable File Presence Check:** Probing for `acad.exe` and `SAP2000.exe` binaries on Windows disk paths (`apps/cemp-mcp/src/tools.rs`).
- **Manifest & Deliverables Verification:** Disk verification and SHA-256 calculation for project artifacts (`crates/cemp-project/src/manifest.rs`).

#### 12. Which integrations are purely planned or conceptual?
- **AutoCAD Integration:** Not implemented. The repository contains zero COM or .NET code interacting with AutoCAD.
- **SAP2000 Integration:** Not implemented. The repository contains zero CSI OAPI, COM, or Python worker code interacting with SAP2000.
- **Excel / XLSX Integration:** Not implemented. No XLSX reading or writing code exists.
- **Headless DXF Engine:** Not implemented (M2 target).
- **Python Worker Runtime:** Not implemented (M4/M5 target).
- **C# / .NET Worker Runtime:** Not implemented (M4 target).

#### 13. What behaviors do existing tests verify?
35 automated tests across 4 crates verify:
- Compile-time type rejection of invalid dimensional conversions.
- Mathematical accuracy of physical dimension arithmetic and conversion factors.
- Determinism of canonical project and manifest hashes.
- Atomic creation of project files and rollback on collision or write failure.
- Manifest integrity validation matrix (`Valid`, `Modified`, `Missing`, `Stale`).
- Path traversal, symlink, and Windows junction escape rejection.
- Prevention of false positives in software detection (ignoring vendor folders lacking executables).
- Full MCP JSON-RPC protocol lifecycle over in-memory duplex streams.

#### 14. What operating systems does CI run on?
Configured in `.github/workflows/rust-ci.yml`:
- Matrix: `windows-latest`, `ubuntu-latest`, `macos-latest` (3 runners).
- CI runs format check, workspace cargo check, test suites (including Windows-specific PowerShell junction test on Windows runner), and clippy with `-D warnings`.

---

## 2. Multi-Language Architecture Status

CEMP is designed as an authoritative Rust core governing multi-language workers. The following table establishes the boundary between what is implemented, what is an architectural decision, and what is future work.

| Component | Language | Current Status | Implemented in Repo | Architectural Role & Responsibilities |
|---|---|---|---|---|
| **Platform Core & MCP Server** | Rust | **Implemented & Verified** | Yes (`crates/*`, `apps/cemp-mcp`) | Engineering domain model, unit safety, geometry, revision tracking, validation, MCP server, worker supervision, permission enforcement, audit trails. |
| **Scientific Computing & Prototyping Worker** | Python (3.10+) | **Architectural Decision (Planned)** | **No** (0 lines in repo) | First-class worker for NumPy, SciPy, pandas, Shapely, parametric modeling, and SAP2000 `comtypes` compatibility fallback. |
| **Windows Application Workers** | C# / .NET 8 | **Architectural Decision (Planned)** | **No** (0 lines in repo) | Windows-native worker for SAP2000 CSI OAPI (preferred) and AutoCAD .NET API for COM automation. |
| **Application Layer & Web UI** | TypeScript | **Future Vision (Planned)** | **No** (0 lines in repo) | Future web management panel, project dashboard, and result visualizer (deferred beyond M4). |

### Mandatory Security Rule: No Unbounded Python `exec`
- **Security Principle:** Python being a first-class worker runtime **does not** give AI agents arbitrary script execution rights.
- **Tool Surface Policy:** CEMP's MCP tool interface exposes only typed, allowlisted, bounded operations.
- **Prohibition:** No `exec`, `eval`, arbitrary shell invocation, or raw Python code strings shall be exposed via MCP tools.
- **Process Isolation:** When Python workers are introduced in later milestones, they will operate as isolated OS child processes communicating exclusively via structured JSON IPC over stdio/named pipes with explicit timeout and cancellation contracts.

---

## 3. Integration Status Matrix: AutoCAD, SAP2000, Excel

| Integration | Current Status | Implemented Features | Missing Features | Next Step |
|---|---|---|---|---|
| **AutoCAD** | **Executable Detection Only** (No integration) | `detect_autocad_windows` checks if `acad.exe` exists under `C:\Program Files\Autodesk\AutoCAD *`. | • DXF read/write parser/generator.<br>• Entity extraction (lines, arcs, polylines).<br>• Layer/block table management.<br>• Drawing validation & topology checks.<br>• Live AutoCAD COM/.NET bridge. | Implement headless DXF read/write and validation in pure Rust (M2). Live AutoCAD COM adapter remains deferred. |
| **SAP2000** | **Executable Detection Only** (No integration) | `detect_sap2000_windows` checks if `SAP2000.exe` exists under `C:\Program Files[\ (x86)]\Computers and Structures\SAP2000 *`. | • CSI OAPI / COM attachment & launch.<br>• Model creation & unit definition.<br>• Frame/shell geometry & property assignment.<br>• Load pattern, case, & combo definition.<br>• Analysis execution & status tracking.<br>• Joint displacement & frame force extraction.<br>• Function evidence registry. | Perform on-machine feasibility spike comparing .NET 8 CSI OAPI vs Python `comtypes` against installed SAP2000 runtime (M4). |
| **Excel** | **Type Definition Only** (No integration) | `ArtifactType::ScheduleXlsx` defined in manifest model. | • XLSX file reader & writer.<br>• Typed table & named range extraction.<br>• Quantity takeoff schedule generation.<br>• Formula preservation & calculation status tracking.<br>• Cross-reconciliation with project model. | Select pure-Rust XLSX library (e.g., `calamine` / `rust_xlsxwriter`) and implement quantity schedule export (M3). |

### Explicit Technical Distinctions
1. **Installed Software $\neq$ Working Integration:** Probing that `acad.exe` or `SAP2000.exe` exists on the disk does not verify that API assemblies are registered, license is active, or COM/OAPI calls succeed.
2. **Researched Reference $\neq$ Integrated Code:** The research repositories (`U-C4N/Autocad-MCP` and `fcocarrascob/Skills_SAP`) provide valuable API patterns and workflow requirements, but zero code from them has been merged into CEMP.
3. **Planned Worker $\neq$ Running Worker:** Multi-language worker schemas exist in `cemp-adapter-api`, but no child worker processes exist.

---

## 4. Technical Debt & Risk Inventory

| Risk Item | Impact | Probability | Current Mitigation | Proposed Solution | Priority |
|---|---|---|---|---|---|
| **Filesystem TOCTOU Race Condition** | High | Low | Path canonicalization and safe ancestor checks reduce traversal risks. | Use file descriptors or OS directory handles where supported; enforce workspace trust boundary. | Medium |
| **Cleanup Failure on Disk Error** | Medium | Low | Rollback tests verify original error is preserved if cleanup fails. | Introduce structured orphaned file audit log in manifest verification. | Low |
| **Cross-Platform Junction / Symlink Nuances** | High | Low | Windows PowerShell junction test run in CI; Unix symlink tests run on Linux/macOS. | Continue strict canonical root prefix validation on all platforms. | Medium |
| **Software Detection False Positives** | Low | Low | Checks specific binary filenames (`acad.exe`, `SAP2000.exe`), ignoring empty directories. | Add version query or COM CLSID registry probe during M4 spike. | Low |
| **COM Apartment Threading in Future Workers** | High | High | Documented requirement for serialized single-threaded apartment (STA) queue. | Implement strict worker process boundary with dedicated single-threaded message pump in C#/Python workers. | High (M4) |
| **Operation Timeout Outcome Uncertainty** | High | Medium | Defined `OperationStatus::UncertainTimeout` in `cemp-adapter-api`. | Enforce application reconciliation step before allowing subsequent mutations. | High (M4) |
| **Lack of Headless Geometry Engine** | High | High | M1.1 dimensional units are ready to support coordinate calculations. | Implement `cemp-geometry` and DXF parser in M2. | High (M2) |
| **XLSX Recalculation Engine Absence** | Medium | Medium | Documented limitation that writing formulas does not recalculate values. | Report explicit recalculation status metadata in manifest. | Medium (M3) |

---

## 5. Engineering Safety & Professional Liability Boundary

> [!CAUTION]
> **Professional Engineering Notice:**
> CEMP is an engineering automation platform designed for deterministic computation, data exchange, and auditable evidence generation.
> Outputs produced by CEMP (including drawing files, structural model files, analysis tables, and quantity schedules) **do not constitute certified engineering designs**.
> The platform does not replace the professional judgment, code compliance verification, or formal stamping of a licensed professional engineer (PE / SE / İMO).
> All calculations, assumptions, and deliverables must undergo independent verification prior to fabrication, construction, or permitting.
