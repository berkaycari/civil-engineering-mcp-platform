# CEMP Post-M8 Full-Platform Hardening Roadmap

**Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
**Baseline Commit:** `ece0f604739c4b442678f0ff7cf6c4a21be62286` (M8 completed)
**Audit Execution Date:** 2026-11-15
**Audit Scope:** Complete — **Audit A** (Core Platform & Architecture) + **Audit B** (Applications & Reference Repos) + **Audit C** (DASK End-to-End Readiness, Strictly Read-Only)
**Document Status:** Authoritative Post-M8 Hardening Roadmap (Single Source of Truth)

> [!IMPORTANT]
> This roadmap captures verified engineering evidence across source code, test suites, MCP tool registrations, worker runtimes, host binaries, client configurations, and the DASK workspace (strictly read-only). Zero source code, runtime behavior, test files, CI workflows, or DASK project files were modified during this audit. Implementation will execute sequentially in bounded `H1..H8` hardening milestones under separate explicit authorizations.

---

## 1. Executive Summary

CEMP after M8 (`ece0f604739c4b442678f0ff7cf6c4a21be62286`) comprises **12 Rust workspace crates/binaries** (443 Rust unit and integration tests observed across `--all-targets --list`), **39 MCP tools** in `apps/cemp-mcp`, a **C# .NET 10.0 AutoCAD 2027 (`R26.0`) plugin and worker shim** (`workers/autocad-dotnet`, 18/18 simulated test suites), a **Python RFEM 6.16 gRPC worker** (`workers/rfem-python`, 92 test functions), and an **M8 Python engineering worker runtime** (`crates/cemp-python-runtime`, `workers/python-runtime`, 16 test functions), with all 3 GitHub Actions OS matrices (`windows-latest`, `ubuntu-latest`, `macos-latest`) green.

However, executing all three audit passes against real source code and real DASK competition deliverables (`C:\Users\Berkay\Desktop\dask yarışma`, e.g., `11-orgu_avlu` R04) proves that **CEMP is NOT yet end-to-end production-ready for DASK or multi-discipline engineering automation**. Eight systemic blockers govern hardening priority:

1. **Workspace Python RCE / Trust Bypass (`SEC-001`, CRITICAL):** `apps/cemp-mcp/src/workflows/python_runtime.rs` searches `<workspace>/workers/python-runtime/run_worker.py` BEFORE binary-adjacent installation paths and auto-enrolls `<workspace>/.venv`.
2. **Stale Live Antigravity MCP Wiring (`DASK-001`, HIGH):** `C:\Users\Berkay\.gemini\config\mcp_config.json` binds `"cemp-yildirim-tower"` to **`target\m6.6-release\release\cemp-mcp.exe`** (28 legacy tools; missing M7 scheduling and M8 Python runtime tools).
3. **Broken M6.7 End-to-End Wiring (`DASK-003`, CRITICAL):** `crates/cemp-dask` and `workers/rfem-python` implement `ExtendedStructuralModel` (surfaces, orthotropic timber, modal, KYH1/KYH2 accelerograms, time-history), yet **`apps/cemp-mcp` omits `cemp-dask`**, `RfemModelPreviewParams` accepts **only 1D `StructuralModel`**, and `rfem.dynamic_results.extract` is unregistered in `workers/rfem.rs`.
4. **1 MiB IPC Frame Ceiling vs Real DASK Payloads (`DASK-002`, CRITICAL):** `DEFAULT_MAX_IPC_FRAME_BYTES` (`1,048,576` B) in `cemp-adapter-api`/`workers/autocad.rs`/`workers/rfem.rs`/`cemp-python-runtime` is overwhelmed by `Orgu_Avlu_R04_Model.json` (`3.31 MB`, `2,758` nodes, `1,139` parts, `2,258` joints) and `Pafta.dxf` (`3.90 MB`, `37,209` `LINE` + `1,623` `TEXT` + `543` `CIRCLE` across `1,161` layers), alongside `MAX_BATCH_OPERATIONS = 1000`.
5. **Security, Lock & Lifecycle Asymmetries (`SEC-002`, `SEC-003`, `CORE-002`, `PY-001`, HIGH):** Unkeyed SHA-256 tokens in Excel/DXF-quantity; unlocked concurrent `manifest.json` updates and raw `fs::write` in `Project::save_to_file`; orphan POSIX `create_new` lockfiles on SIGKILL; ephemeral `WorkerRuntime::new` per MCP call discarding audit ledgers; no Windows Job Objects / POSIX `setpgid` child-tree termination.
6. **Severe Application Coverage Gaps (`ACAD-001`, `EXCEL-001`, `RFEM-001..002`, `P6-002`, HIGH):** AutoCAD inspects/mutates only 4 primitives (failing on DASK's 1,623 `TEXT`s, blocks, dims, layouts, saves); `cemp-excel` preservation blocks ANY styled/formula/image workbook (rejecting DASK's 27-sheet, 21-drawing `Orgu_Avlu_R04.xlsx`); `rfem.inspect_model` is blind to 2D surfaces/dynamic entities while live Modal/Time-History remains unverified; M7 lacks a PDF-to-Schedule extraction worker.
7. **Core Fragmentation & Unit Gaps (`CORE-001`, `UNIT-001..003`, `PLAT-001`, HIGH):** Five disconnected domain models, RFEM-specific `AnalysisProvenanceRecord`, missing stress/inertia/temp/ratio units + raw `f64` structural fields, unchecked linear solver units, and `cemp_system_info` falsely reporting `D:\Autocad\AutoCAD 2027` as uninstalled.
8. **External Unavailability & Scaling (`SAP-001` `BLOCKED`, `MCP-002`, MEDIUM):** SAP2000 is not installed locally (`BLOCKED` live); 39 flat MCP tools need consolidation + `CEMP_MCP_PROFILES` + search discovery to scale cleanly beyond 200+ operations.

Accordingly, this roadmap organizes all verified corrective work into **8 dependency-ordered milestones (`H1`–`H8`)**, keeping M8 runtime safety and live RFEM/AutoCAD/P6 verification boundaries honest.

---

## 2. Current Architecture & Workspace Inventory

### 2.1 Cargo Workspace Crates & Binary Targets

| Component | Path | Core Responsibility | Rust Tests Observed (`--list`) | Status / Audit Note |
| :--- | :--- | :--- | :---: | :--- |
| `cemp-units` | `crates/cemp-units` | Compile-time physical units (`Quantity<U>`), `EngineeringUnit`, `EngineeringTable` | 21 | Active; `EngineeringUnit` lacks Stress/Pressure/MomentOfInertia/Temp |
| `cemp-geometry` | `crates/cemp-geometry` | 2D planar primitives (`Point2`, `LineSegment2`, `Circle2`, `Arc2`, `Polyline2`), tolerances | 25 | Active; strictly 2D XY planar only |
| `cemp-dxf` | `crates/cemp-dxf` | Headless DXF inspection, import/export, atomic workflow | 23 | Active; planar subset + layer filters; no full block/OCS/3D edits |
| `cemp-excel` | `crates/cemp-excel` | XLSX read (`calamine`), write (`rust_xlsxwriter`), OOXML preservation, quantity takeoff | 41 | Active; cannot calculate formulas; refuses workbooks with non-CEMP sheets |
| `cemp-project` | `crates/cemp-project` | `Project`, revisions, `ArtifactManifest`, path containment, `AnalysisProvenanceRecord` | 14 | Active; `AnalysisProvenanceRecord` hardcodes RFEM fields |
| `cemp-adapter-api` | `crates/cemp-adapter-api` | Worker IPC v1.0 framing, `CapabilityContract`, `PermissionScope`, `VerificationLevel` | 10 | Active; shared by M4, M5, M6, M8 |
| `cemp-structural` | `crates/cemp-structural` | Vendor-neutral 3D static/dynamic FE schemas, solver FSM, 12-check Level 7 verification | 60 | Active; still mixes raw `f64` in several stiffness/angle/damping fields |
| `cemp-dask` | `crates/cemp-dask` | DASK `engineering-v1` (1.0–1.4) converter, `DaskEntityIdMap`, extended mapping, provenance | 15 | **Orphaned from MCP** (`apps/cemp-mcp/Cargo.toml` does not depend on it) |
| `cemp-schedule` | `crates/cemp-schedule` | Integer-tick (`i64` s) CPM, calendars, `ExactDecimal` cost/FX/cash-flow, extraction gate | 45 | Active; uses independent `ScheduleModel`/`ProjectId` disconnected from `cemp-project` |
| `cemp-primavera` | `crates/cemp-primavera` | Read-only XER parser/audit/mapper, XER & PMXML exporter (`15.2`..`25.12`) | 23 | Active (`PARTIAL` live P6 GUI/DB round-trip & Oracle `.xsd` unverified) |
| `cemp-python-runtime` | `crates/cemp-python-runtime` | M8 Python discovery, registry, bounded IPC manager, parametric & linear system contracts | 15 | Active; parallel to M4 `WorkerRuntime` |
| `cemp-mcp` | `apps/cemp-mcp` | `rmcp` stdio MCP server (39 tools), M4 `WorkerRuntime`, M3/M5/M6/M7/M8 workflows | 151 | Active; hosts all 39 tools (`CempServer`) |
| **Total Rust Workspace** | **12 packages** | | **443** | (`0 ignored` via `cargo test --list` on 2026-11-15) |

### 2.2 Multi-Language Workers & Host Environment Snapshot (Verified 2026-11-15)

| Asset / Application | Repository Path / Host Binary Path | Observed State | Evidence |
| :--- | :--- | :--- | :--- |
| **AutoCAD Worker (.NET 10)** | `workers/autocad-dotnet/` | Builds & passes offline CI (`10` async suites observed in `Program.cs`; `18/18` cited in `ROADMAP.md:84`) | Solution files + `dist/` artifacts present |
| **AutoCAD Host Desktop** | `D:\Autocad\AutoCAD 2027\acad.exe` | **INSTALLED** (`FileVersion: R26.0.60.0.0`, `accoremgd.dll` present) | Missed by `detect_autocad_windows` (`C:\Program Files\...` only) |
| **RFEM 6 Python Worker** | `workers/rfem-python/` | 92 offline test functions (`test_worker.py` + `test_rfem_integration.py`) | Passed in CI with mocks (`PROCESS_NOT_RUNNING` live check today) |
| **RFEM 6 Host Desktop** | `D:\Dlubal\RFEM 6.16\bin\RFEM6.exe` | **INSTALLED** (`6.16.6.370`), **not running** during initial probe | Verified via `diagnose_rfem.py --json` (`grpc.reachable: false`) |
| **Microsoft Excel Host** | `C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE` | **INSTALLED** | Verified on disk; zero live COM/Excel bridge in CEMP |
| **SAP2000 Desktop** | `C:\Program Files\Computers and Structures`, `D:\Sap2000` | **NOT INSTALLED** (`D:\Sap2000` empty) | Live SAP2000 tests/verification `BLOCKED` |
| **Primavera P6 Host** | Documented as P6 Pro `25.12.0` in `primavera-p6-interoperability-final-acceptance-m7.8.md` | Desktop path inspection scheduled in Audit B | M7.8 live GUI/DB import `UNVERIFIED` |
| **M8 Python Runtime Worker** | `workers/python-runtime/` (`C:\...\Python312\python.exe` 3.12.10) | **INSTALLED** (`16` test functions in `test_python_worker.py`) | `Probe`, core parametric, optional `numpy`/`scipy`/`sympy`/`pandas` locks |

### 2.3 M1–M8 Milestone Audit Matrix

| Milestone | Scope | Documented Claim | Audit A Source/Runtime Reality | Real Verdict |
| :--- | :--- | :--- | :--- | :--- |
| **M1 (M1–M1.2)** | Rust core, units, project, manifest, baseline MCP | Completed (`project-foundation-acceptance-m1.md`) | `cemp-units`, `cemp-project`, `cemp-adapter-api`, containment tests intact; `Project::save_to_file` non-atomic (`lib.rs:251`); `system_info` hardcoded to `C:\` | **VERIFIED (with gaps)** |
| **M2 (M2.1–M2.4.2)** | Headless 2D geometry (`cemp-geometry`) & DXF workflows | Completed | 2D planar primitives & DXF read/export/atomic workflow intact; `manifest.json` registration lacks cross-process lock; no 3D/block editing | **VERIFIED (planar subset)** |
| **M3 (M3.1–M3.5.5)** | Excel inspection, quantity takeoff, DXF→XLSX preview/apply | Completed | Preservation check intentionally blocks any workbook with unmanaged sheets/formulas; `preview_token` is unkeyed SHA-256 without replay ledger | **VERIFIED (managed-only)** |
| **M4 (M4.1–M4.4)** | Versioned IPC (`cemp.worker.ipc` v1.0), host registry, launcher, FSM | Completed | Well-tested launcher/FSM, **not reused as singleton in `CempServer`** (`workflows/rfem.rs` & `autocad.rs` construct ephemeral instances); no Job Object | **PARTIALLY_VERIFIED (runtime integration gap)** |
| **M5 (M5.1–M5.5.1)** | AutoCAD .NET plugin + worker shim | Completed (AutoCAD 2025 verified) | Builds in CI; live AutoCAD 2027 (`R26.0`) compatibility unverified and broken in `cemp_system_info` path scan (`tools.rs:518`); deep Audit B pending | **PARTIALLY_VERIFIED** |
| **M6 (M6.0–M6.8.7)** | RFEM 6 adapter, solver, results, Level 7 verification, DASK schemas | Completed (`M6.5` documented limitations; `M6.8` verified) | Live RFEM 6.16 `ApplicationInfo`/solver/readback evidenced in M6.8 records; offline today; `cemp-dask` disconnected from MCP; `AnalysisProvenanceRecord` hardcoded to RFEM | **PARTIALLY_VERIFIED** |
| **M7 (M7.1–M7.8)** | Schedule domain, CPM, cash flow, XER/PMXML, 6 MCP tools | `PARTIAL` (`primavera-p6-interoperability-final-acceptance-m7.8.md`) | Deterministic core + 6 genuine P6 `.xer` reads + 25.12 offline exports verified; 6 MCP tools lack `cemp_` prefix & `cemp_project` manifest links; live P6 GUI/DB & Oracle `.xsd` unverified | **PARTIALLY_VERIFIED** |
| **M8** | Python runtime (`cemp-python-runtime`, `workers/python-runtime`, 3 MCP tools) | Completed (`python-runtime-acceptance-m8.md`) | 3 MCP tools & isolated `-I -u` worker exist; **contradicted by stale `ROADMAP.md:1294-1295`**; dual worker manager vs M4; workspace-local worker hijack & `.venv` auto-trust; no Job Objects | **PARTIALLY_VERIFIED (hardening gaps)** |

---

## 3. Core Platform Architecture Audit (Audit A)

### 3.1 Canonical Domain Model Assessment (The 10 Core Questions)

| # | Architectural Question | Source-Verified Answer | Evidence Citation |
| :---: | :--- | :--- | :--- |
| **1** | **Does CEMP have a single canonical engineering project model across DXF, Excel, AutoCAD, RFEM, SAP2000, Primavera?** | **No.** Five disconnected models exist (`Project`, `GeometryModel`, `StructuralModel`/`ExtendedStructuralModel`, `EngineeringTable`, `ScheduleModel`), bound together only loosely by file paths inside `ArtifactManifest` or custom `cemp-dask` DTOs. | `cemp-project/src/lib.rs`, `cemp-geometry/src/lib.rs`, `cemp-structural/src/lib.rs`, `cemp-units/src/engineering.rs`, `cemp-schedule/src/` |
| **2** | **What does `cemp-project::Project` actually own?** | Strictly `id` (`CEMP-XXXXXXXX`), `name`, `revision`, `created_at`/`updated_at`, and `unit_system` (`SiMmN` or `SiMKn`), alongside separate `ArtifactManifest` file hashes and RFEM-coupled `AnalysisProvenanceRecord`. Zero engineering entities, geometry, structural nodes, WBS, or quantities. | `crates/cemp-project/src/lib.rs`, `crates/cemp-project/src/manifest.rs:45-103` |
| **3** | **How are physical quantities, materials, sections, elements, loads, boundary conditions, schedules, costs, and results modeled?** | Fragmented per crate: quantities in `cemp-units`; 2D entities in `cemp-geometry`; 3D structural FE entities/supports/loads/surfaces/dynamic results in `cemp-structural`; tabular takeoff in `cemp-units::EngineeringTable` + `cemp-excel`; WBS/activities/calendars/`ExactDecimal` costs/FX in `cemp-schedule`. Several `cemp-structural` parameters remain raw `f64` (springs, hinges, angles, ν, α, damping, load factors). | `crates/cemp-structural/src/lib.rs:215-380`, `dynamic.rs:18-68`, `crates/cemp-schedule/src/cost.rs` |
| **4** | **Are stable cross-application entity IDs modeled consistently?** | **No.** `cemp-geometry` uses optional AutoCAD hex handles/EntityMetadata strings; `cemp-structural` uses `u32` IDs; `cemp-schedule` uses typed `ActivityId`/`WbsId`/`ProjectId`; `cemp-excel` uses row ID strings (`__cemp_row_id`). Only `crates/cemp-dask/src/id_map.rs` (`DaskEntityIdMap`) implements deterministic cross-entity mapping — exclusively for DASK schemas and disconnected from MCP. | `crates/cemp-dask/src/id_map.rs`, `apps/cemp-mcp/Cargo.toml` |
| **5** | **Can one structural model cleanly serve RFEM 6, SAP2000, ETABS, and Python workers?** | **Partially.** `StructuralModel` / `ExtendedStructuralModel` are conceptually vendor-neutral for 3D frames, isotropic/orthotropic materials, surfaces, nodal/member loads, hinges, and modal/time-history settings, **but** live gaps remain: `AnalysisProvenanceRecord` hardcodes `rfem_*` and `dlubal_api_version`; hinge/support springs & section catalogs lack SAP2000 OAPI/frame release mappings; and `cemp-python-runtime` does not yet ingest `StructuralModel`. | `crates/cemp-project/src/manifest.rs:79-103`, `crates/cemp-structural/src/lib.rs` |
| **6** | **Can geometry (`cemp-geometry`) and structural geometry (`cemp-structural`) reconcile bidirectionally?** | **No.** `cemp-geometry` is strictly 2D planar (`Point2`, `LineSegment2`, `Circle2`, `Arc2`, `Polyline2` in `m`); `cemp-structural` is 3D (`x,y,z` `LengthMeter` nodes, `StructuralLine`, `StructuralSurface`). Neither crate depends on the other; bridging exists only conceptually inside `cemp-dask` custom JSON specs. | `crates/cemp-geometry/src/entity.rs`, `crates/cemp-structural/src/lib.rs` |
| **7** | **Can DXF entities link back to quantities, Excel cells, and schedule tasks?** | **One-directional partial link only:** DXF entities map to `GeometryMeasurement` (`compute_source_entity_id`) and write `__cemp_metadata` source coordinates into managed Excel worksheets (`SourceCoordinate`). There is zero link from DXF/Excel/Structural quantities to `cemp-schedule` tasks/BOQ or Primavera costs. | `crates/cemp-excel/src/takeoff.rs`, `crates/cemp-excel/src/lib.rs:73-97` |
| **8** | **Is revision/stale tracking unified across all artifact types?** | **No.** `ArtifactManifest` tracks `source_revision` vs `project_revision` only for artifacts explicitly registered by DXF/Excel/RFEM provenance tools. `export_primavera_file` writes XER/PMXML atomically without registering into `cemp_project::ArtifactManifest`; `cemp_python_worker_execute` writes nothing to `cemp-project`; `ScheduleModel` manages an isolated `ScheduleRevision`. | `apps/cemp-mcp/src/workflows/scheduling/primavera.rs`, `python_runtime.rs`, `crates/cemp-project/src/manifest.rs` |
| **9** | **What belongs in Rust core vs application adapters vs Python runtime?** | **Boundary violated in places:** Rust core owns schemas, units, validation, manifests, CPM; adapters own vendor SDKs (C# AutoCAD, Python `dlubal.api`, future SAP OAPI). However, orchestration/state management is split: `AnalysisProvenanceRecord` leaks RFEM into `cemp-project`, while M8 Python duplicated worker orchestration (`PythonWorkerManager`) outside M4 `WorkerRuntime`. | `crates/cemp-project/src/manifest.rs:79`, `crates/cemp-python-runtime/src/manager.rs`, `apps/cemp-mcp/src/workers/runtime.rs` |
| **10** | **Is `cemp-dask` domain-specific DASK code or reusable platform architecture?** | Currently **DASK-specific (`engineering-v1` 1.0–1.4) and orphaned** (`apps/cemp-mcp` has zero dependency on `cemp-dask`). Its patterns (`DaskEntityIdMap`, `provenance_chain`) belong refactored into core `cemp-project`/`cemp-structural` linking layers so any multi-story timber/steel/RC project benefits. | `crates/cemp-dask/src/schema.rs`, `id_map.rs`, `provenance_chain.rs` |

### 3.2 Units, Numerical Precision & Verification Findings Scope

- `cemp-units` (`crates/cemp-units/src/lib.rs`, `engineering.rs`):
  - Compile-time strong typing covers `LengthMeter`, `ForceN`, `MomentNm`, `StressPa`, `SecondMomentOfAreaM4`, `ForcePerLengthNM`, `FrequencyHz`, `AccelerationMps2`, `MassKg`, `TimeS`, `DensityKgM3`, `SpecificWeightNM3`.
  - However, `EngineeringUnit` (`crates/cemp-units/src/engineering.rs:6-41`, used by `EngineeringTable`, `cemp-excel`, `VerificationEngine`) only contains 33 variants and **excludes `Stress` (`Pa`/`kPa`/`MPa`), `Pressure`/`AreaLoad` (`N/m²`, `kN/m²`), `SecondMomentOfArea`, `Temperature` (`C`/`K`), and `Dimensionless`/`Ratio`**.
  - `cemp-units/src/lib.rs` still retains legacy panicking `Div` traits alongside checked `try_*` APIs (`UNIT-001`).
- `cemp-structural` (`lib.rs`, `dynamic.rs`, `surfaces_and_connections.rs`, `verification.rs`):
  - Several physical parameters remain un-unit-wrapped `f64` (`rotation_angle_rad`, `poisson_ratio`, `thermal_expansion_coefficient`, `SupportSpring::Spring(f64)`, `HingeRelease::Spring(f64)`, `self_weight_factor`, `LoadCombinationItem::factor`, `inertia_*_kg_m2`, damping coefficients, `effective_mass_factor_*`). Spring stiffnesses lack explicit translational (`N/m`) vs rotational (`N·m/rad`) typed wrappers (`UNIT-002`).
- `cemp-python-runtime` (`scientific.rs`, `parametric.rs`):
  - Parametric (`rectangular_section`) enforces `Decimal` (precision 50, `ROUND_HALF_EVEN`) and validates metric length units via `cemp-units` (`Dimension::Length`).
  - Conversely, `validate_linear_system_payload` (`crates/cemp-python-runtime/src/scientific.rs:205-230`) accepts arbitrary non-empty unit strings (`<= 64` chars) without parsing via `EngineeringUnit` or verifying dimensional compatibility (`matrix_unit * solution_unit == rhs_unit`) (`UNIT-003`).
- `cemp-schedule` (`time.rs`, `cost.rs`, `fx.rs`):
  - Benchmark discipline across CEMP: `ScheduleDuration(i64)` in exact integer seconds (`1 tick = 1 s`), zero implicit workday-hour defaults, `ExactDecimal` (`mantissa: i128`, `scale <= 12`) forbidding floats for currency/cost/FX.

### 3.3 Security, Integrity & Trust Boundary Summary

- **Strong Foundations:** `resolve_safe_workspace_path` rejects `..`, absolute paths, symlinks, and Windows junctions escaping canonical workspace root (`manifest_test` verified on Windows CI); `-I -u` + `env_clear()` on Python workers; ZIP bomb caps (`100 MB`, `10,000` entries) in `cemp-excel::preservation`; non-bypassable `PythonVerificationState` blocking `EngineeringChecked`.
- **Verified Gaps:** Detailed in Findings `SEC-001` through `SEC-006`, `PY-001`, `PLAT-001` below.

### 3.4 MCP Tool Inventory & Governance Baseline (39 Verified Tools)

Independently verified from `apps/cemp-mcp/src/lib.rs:66-888` (`CempServer`):

| Domain | Count | Verified Tool Names (`lib.rs`) | Audit Classification / Issue |
| :--- | :---: | :--- | :--- |
| **Core / Project** | 3 | `cemp_system_info`, `cemp_project_init`, `cemp_manifest_verify` | `cemp_system_info` incomplete & misses non-`C:` AutoCAD |
| **DXF / Quantity** | 4 | `cemp_dxf_inspect`, `cemp_dxf_workflow`, `cemp_dxf_quantity_preview`, `cemp_dxf_quantity_apply` | `apply` token is unkeyed SHA-256; no manifest lock |
| **Excel** | 4 | `cemp_excel_inspect`, `cemp_excel_read_table`, `cemp_excel_table_preview`, `cemp_excel_table_apply` | Read/write managed tables only; unkeyed SHA-256 token; no recalc |
| **AutoCAD** | 5 | `cemp_autocad_status`, `cemp_autocad_drawing_inspect`, `cemp_autocad_drawing_preview_change`, `cemp_autocad_drawing_apply_change`, `cemp_autocad_drawing_export_dxf_copy` | Live COM/.NET bridge `PARTIALLY_VERIFIED`; AutoCAD 2027 unverified |
| **RFEM / Structural** | 14 | `cemp_rfem_health`, `cemp_rfem_application_info`, `cemp_rfem_inspect_model`, `cemp_model_preview`, `cemp_model_apply`, `cemp_rfem_model_preview`, `cemp_rfem_model_apply`, `cemp_rfem_analysis_preview`, `cemp_rfem_analysis_run`, `cemp_rfem_analysis_reconcile`, `cemp_rfem_results_preview`, `cemp_rfem_results_extract`, `cemp_structural_verify`, `cemp_rfem_analysis_provenance` | **`cemp_rfem_model_preview`/`_apply` are duplicate aliases** delegating to `cemp_model_preview`/`_apply` (`lib.rs:549-568`) |
| **Scheduling / Primavera** | 6 | `build_and_calculate_schedule`, `validate_schedule_model`, `export_primavera_file`, `read_and_audit_schedule`, `simulate_what_if_scenario`, `compare_schedules` | **Missing `cemp_` namespace prefix**; disconnected from `cemp-project` |
| **Python Runtime** | 3 | `cemp_python_runtime_info`, `cemp_python_list_capabilities`, `cemp_python_worker_execute` | Workspace `.venv`/worker precedence security risk (`SEC-001`) |
| **Total Registered** | **39** | **(37 distinct operations + 2 duplicate aliases)** | **0 DASK tools; 0 SAP2000 tools** |

### 3.5 Cross-Platform Support & Test Matrix (Verified 2026-11-15)

- **CI Pipeline (`.github/workflows/rust-ci.yml`):** Executes on `windows-latest`, `ubuntu-latest`, and `macos-latest`.
- **Cross-Platform Crates (`windows` + `linux` + `macos`):** `cemp-units` (21), `cemp-geometry` (25), `cemp-dxf` (23), `cemp-excel` (41), `cemp-project` (14), `cemp-schedule` (45), `cemp-primavera` (23), `cemp-structural` (60), `cemp-adapter-api` (10), `cemp-dask` (15), `cemp-python-runtime` (15), `cemp-mcp` core/DXF/Excel/schedule/Python tests (151 total in crate), plus Python M8 unit tests (16) and RFEM offline mock tests (92).
- **Windows-Only Live Application Integrations:** AutoCAD .NET worker (`workers/autocad-dotnet`), RFEM 6 gRPC (`RFEM6.exe` + `dlubal.api`), future Excel COM recalculation, future CSI SAP2000 OAPI, interactive Primavera P6 GUI/DB.

---

## 4. Application Integration Audits & Candidate Capabilities

### 4.1 AutoCAD & Headless DXF (`workers/autocad-dotnet`, `crates/cemp-dxf`)

#### Verified Implementation Baseline
- **Runtime Baseline Mismatch (`ROADMAP.md:1336` vs Actual Code):** `docs/architecture/autocad-compatibility-matrix.md:10-23` targets **AutoCAD 2027 (`R26.0`, `.NET 10.0`, `SeriesMin="R26.0" SeriesMax="R26.0"`)**, matching host `D:\Autocad\AutoCAD 2027\acad.exe` (`R26.0.60.0.0`). `ROADMAP.md:1336` is stale ("AutoCAD 2025 verified; 2026/2027 unverified").
- **Architecture:** Topology C (`ADR-004`): Rust MCP (`apps/cemp-mcp`) spawns `Cemp.AutoCad.Worker` over stdio NDJSON (`cemp.worker.ipc` v1.0) -> named pipe (current-user ACL) -> in-process `Cemp.AutoCad.Plugin` inside `acad.exe`.
- **External Autodesk Bundle (`AutoCAD-MCP-Server-2027.bundle` `26.0.386.3319`):** Evaluated in `docs/research/AUTOCAD-MCP-EVALUATION.md` as read/query/canvas-only (4 tools: `discoverAutoCADTypes`, `queryAutoCADObjects`, `checkAutoCADObjects`, `manipulateDrawingCanvas`); not a dependency of CEMP and lacks unit/revision/transaction guarantees.
- **AutoCAD Plugin Supported Operations (`AutoCadInspector.cs`, `AutoCadDrawingMutator.cs`, `MutationModels.cs`):**
  - *Inspection:* Document identity/path/`$INSUNITS`/`DBMOD`, Layer table names, and **only 4 entity types** (`LINE`, `CIRCLE`, `ARC`, `LWPOLYLINE`).
  - *Mutation:* `CreateLayer`, `CreateLine`, `CreateCircle`, `CreateArc`, `CreatePolyline`, `ReassignLayer` inside a previewed HMAC-signed single AutoCAD `Transaction` with post-commit readback verification, plus `ExportDxfCopy` (`db.DxfOut(..., 16, DwgVersion.Current)`).
- **Headless DXF Engine (`crates/cemp-dxf`):** Bounded read (`ImportPolicy`), unit normalization (`$INSUNITS`), geometry conversion (`LINE`, `CIRCLE`, `ARC`, `LWPOLYLINE` + `POLYLINE`), deterministic DXF write (`write_to_file`), and quantity-takeoff preview/apply workflow (`dxf_quantity.rs`) linked to `cemp-excel`.

#### Capability Gap Matrix (Live AutoCAD vs Headless DXF)

| Capability Domain | Current CEMP State | Target Engineering Requirement | Priority |
| :--- | :--- | :--- | :--- |
| **2D Geometry Creation/Inspection** | `LINE`, `CIRCLE`, `ARC`, `LWPOLYLINE` only | Add `SPLINE`, `ELLIPSE`, `HATCH`, `REGION`, `POINT`, `RAY`/`XLINE`, `SOLID` | `HIGH` |
| **Annotations & Documentation** | **None** | `TEXT`, `MTEXT`, `LEADER`/`MLEADER`, Linear/Aligned/Angular/Radial `DIMENSION`, Title-block attributes | `HIGH` |
| **Blocks, Inserts & Attributes** | **None** (unsupported blocks ignored/rejected) | Block definition (`BlockTableRecord`) inspect/create, `BlockReference` (`INSERT`) placement, attribute read/edit, dynamic block properties | `HIGH` |
| **Existing Entity Editing** | `ReassignLayer` only | Handle-addressed `Move`, `Copy`, `Rotate`, `Scale`, `Mirror`, `Offset`, `Erase`/`Delete`, `Trim`/`Extend`/`Fillet`, `SetProperties` (color/linetype/lineweight) | `HIGH` |
| **Filtered Query & Selection** | Full dump of 4 entity types | Spatial bounding-box query, layer/type/property filter query, block-instance BOM extraction, handle lookup | `MEDIUM` |
| **Layer Management** | `CreateLayer` + name listing | Layer properties (`Color`, `Linetype`, `Lineweight`, `Frozen`, `Locked`, `Off`), `DeleteLayer`/`RenameLayer` | `MEDIUM` |
| **Document, Layout & Plot Lifecycle** | Read active DWG + `ExportDxfCopy` only | Workspace-contained `Open`, atomic backup + `Save`/`SaveAs`, PaperSpace `Layout`/`Viewport` config, `PLOT`/PDF export, `PURGE`/`AUDIT`, `XREF` inspection | `HIGH` |
| **3D Solids / Structural Wireframes** | Planar 2D only (`cemp-geometry` = 2D) | `3DPOLY`, 3D `Line`/node extraction with `$INSUNITS` for CAD-to-FEM structural centerlines | `MEDIUM` |
| **Queue Pump & IPC Latency** | `CEMP_AUTOCAD_WAIT_REQUESTS` manual poll / main-thread drain + per-call ephemeral `WorkerRuntime::new` | Persistent AutoCAD session pool in `CempServer`, async `Idle`/`ExecuteInCommandContextAsync` wakeup without manual command stalls, persistent HMAC+nonce replay ledger | `HIGH` |

---

### 4.2 Microsoft Excel Integration (`crates/cemp-excel`, Host Office 16)

#### Verified Implementation Baseline
- **Current Engine (`crates/cemp-excel`):** Pure-Rust reader (`calamine`) + writer (`rust_xlsxwriter`), strict OOXML preservation validator (`preservation.rs`), structured `EngineeringTable` bidirectional mapper (`__cemp_metadata` + `__cemp_row_id` header protocol), and DXF-to-Excel quantity takeoff schedule builder (`takeoff.rs`).
- **Critical Limitation Observed in `crates/cemp-excel/src/preservation.rs:280-517` & `lib.rs:425`:**
  - `formula_recalculation_supported` is hardcoded `false`.
  - `assess_workbook_preservation` **rejects any `.xlsx`** that contains: custom `numFmt`, ANY non-default `cellXfs` style (fonts, fills, borders, alignments), custom `cellStyle != "Normal"`, conditional formatting (`dxfs`/`conditionalFormatting`), `<f>` formula cells, `<mergeCells>`, hyperlinks, `<drawing>` (charts/images), `<dataValidations>`, `<tableParts>` (Excel structured tables), pivot caches, worksheet extensions, or unmanaged worksheets not generated by CEMP.
  - Because `rust_xlsxwriter` builds new `.xlsx` ZIPs from scratch, CEMP **cannot update individual cells or append a sheet inside a real user/competition engineering workbook** without either failing preservation checks or destroying formulas, charts, and styling!

#### Capability Gaps & Architecture Options
1. **Sheet/Range-Targeted Preservation-Safe Editing (`openpyxl` Python M8 Worker):** Add a registered `cemp-python-excel` worker capability using pinned `openpyxl` (no `xlwings`/`eval` script execution) to inspect formulas (`data_only=False` + cached `data_only=True`), styles, merged ranges, named ranges, and patch specific named tables/cells while preserving unrelated sheets, styles, charts, and formulas intact.
2. **Formula Evaluation & Engineering Recalculation Verification:** Pair structural checks in Rust (`cemp-excel`) with either deterministic formula evaluation / cached-vs-evaluated discrepancy checks, or an opt-in **Windows Excel COM Automation Bridge** (using local `C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE`) behind `cemp.worker.ipc` when genuine Excel recalculation or chart/PDF export is requested.
3. **Flexible Engineering Table Recognition:** Support real-world multi-row headers, merged title blocks, named tables (`ListObject`), and explicit unit header inference (`mm`, `m`, `kN`, `kg`) without requiring artificial `__cemp_metadata` hidden rows when reading external engineering sheets.

---

### 4.3 RFEM 6 Integration (`workers/rfem-python`, `docs/milestones/M6.*`)

#### Verified Live vs Offline-Mock Reality

| RFEM 6.16 Feature Group | Live RFEM 6.16 Verified? | Evidence & Current Gap Details |
| :--- | :--- | :--- |
| **Diagnostics, Quota & Compatibility** | **YES** (`M6.8.1–M6.8.2`, read-only during Audit A) | `diagnose_rfem.py` detects `6.16.0006.370` (`PROCESS_NOT_RUNNING` currently); `CoreRequestMeter` tracks `dlubal_subscription` calls cleanly. |
| **Model Create, Readback & Cleanup** | **YES** (`M6.8.3`, `1D` portal & cantilever) | Creates isolated model via `create_object_list`, reads back 13 core object types, safely closes CEMP-owned GUIDs. |
| **Linear Static Solver & Superposition** | **YES** (`M6.8.4–M6.8.5`, `LC`/`CO`) | Fixed `LoadCombination.items` vs `combination_rule_str` bug; verified cantilever analytical parity & `CO1`/`CO2` superposition + `AnalysisProvenanceRecord`. |
| **Static Result Extraction** | **YES** (`M6.5`, 3 core tables) | Extracts `nodal_displacements`, `support_reactions`, `member_internal_forces` with SI normalization (`columns_meta` observed empty -> default SI scale `1.0`). |
| **`inspect_model` on 2D/Orthotropic/Dynamic** | **NO (`GAP`)** | `workers/rfem-python/client.py:2217-2270` inspects **only the 13 base 1D object types**! Existing `Surface`, `Opening`, `OrthotropicMaterial`, `Thickness`, `LineSupport`, `ModalAnalysisSettings`, `Accelerogram`, `TimeHistoryCase` in an open `.rf6` model are invisible to `cemp_rfem_inspect_model`! |
| **Orthotropic + Surface/Opening Creation** | **OFFLINE MOCK ONLY** (`M6.7.4`) | Implemented in `client.py:3364-3465`, untested live against `RFEM6.exe` (subject to `CEMP_TEST_MOCK_MODEL_CREATE`). |
| **Modal & Time-History Solver + Extraction** | **OFFLINE MOCK ONLY / `UNKNOWN`** (`M6.7.4`, `M6.8`) | `packaging-compatibility-reliability-acceptance-m6.8.md:214` explicitly records Modal and Time History add-on entitlements as `UNKNOWN` on local `6.16` and live dynamic execution as unexecuted. |
| **Surface/Area Loads, Line Loads, 2nd-Order/Buckling, Design Add-ons, Exports** | **NOT IMPLEMENTED** | Missing `SurfaceLoad`, `LineLoad`, `TemperatureLoad`, P-Delta (`SECOND_ORDER`), buckling (`RF-STABILITY`), response spectrum, timber/steel/concrete design add-ons, FE mesh inspect/settings, surface stress/strain & mode-shape vector tables, and DXF/IFC/Excel/Printout-Report export RPCs (`application.proto:144-147`). |
| **Worker Runtime Isolation & Duplicate Tools** | **DUPLICATED** (`RFEM-004`, `RFEM-005`) | Separate `rfem-python` launcher (`diagnostics.py`) bypasses `cemp-python-runtime` M8 interpreter security; duplicate MCP tools `cemp_model_preview`/`_apply` mirror `cemp_rfem_model_*`. |

---

### 4.4 SAP2000 Integration Feasibility (`SAP-001`, `SAP-002`)

- **Local Execution Status:** **`BLOCKED`** — CSI SAP2000 is not installed (`C:\Program Files\Computers and Structures` absent; `D:\Sap2000` empty). Currently zero SAP2000 worker implementation exists in the repo (`AdapterTarget::Sap2000` & `ArtifactType::ModelSdb` placeholders only).
- **Adapter Technology Trade-Off:**
  - *Option A — C# `.NET` COM OAPI Worker (`SAP2000v1.dll`, recommended for M9 production):* Native strong typing for CSI OAPI's heavy `ref`/`out` array COM signatures, reuses `workers/autocad-dotnet` .NET 8/10 build/IPC pipeline (`cemp.worker.ipc` v1.0).
  - *Option B — Python `comtypes` Worker (`cemp-python-runtime`, useful only if explicitly gated):* Rapid prototyping aligned with `SAPy2000`, but brittle with COM `ByRef` marshaling unless statically wrapped in typed capability modules (never LLM-generated Python scripts!).
- **Core vs Extended Canonical Schema Decision:**
  - `crates/cemp-structural` must stay the single vendor-neutral IR, upgraded cleanly (`UNIT-002` typed angles/ratios/springs + `SurfaceLoad` + `LineLoad` + explicit section inertias `Iy`/`Iz`/`J` + `SecondOrder`/`ResponseSpectrum`/`TimeHistory` cases).
  - SAP2000-specific concepts (rigid/semi-rigid diaphragms, frame cardinal/insertion points, end-length offsets, P-Delta iteration settings, `DatabaseTables` interactive table dumps, AISC/Eurocode/ACI design checks) live in typed `sap2000_extensions` metadata modules inside `cemp-structural` rather than polluting RFEM models.

---

### 4.5 Primavera P6 (`crates/cemp-primavera`, `crates/cemp-schedule`) & PDF-to-Schedule Contract

#### Verified Implementation Baseline
- Deterministic integer-tick (`1s`) calendar & CPM engine (`cemp-schedule`), exact integer decimal costing & FX engine, M7.4 `ExtractionBatch` provenance + cryptographic `HumanReviewRecord` authorization, read/audit on 9-token `ERMHDR` `.xer` files (smoke-verified read-only on 6 genuine P6 `15.2`/`23.12`/`25.12` exports), and deterministic `.xer` + Oracle `<APIBusinessObjects>` PMXML exporters.

#### Explicit Capability Gaps & `M7.8 PARTIAL` Limits
1. **Unverified Live P6 Round-Trip & Absent Oracle XSD (`M7.8`):** Although Oracle Primavera P6 Professional `25.12.0.54843` (`PM.exe`) is installed locally, P6 lacks an unattended headless CLI/DB-free API; importing CEMP-generated `.xer`/`.pmxml` into live P6 GUI and validating P6-re-exported round-trip fidelity (plus official copyrighted `p6apibo.xsd` schema validation) remain **`UNVERIFIED`**, and synthetic exports use `ChecksumStatus::NotGeneratedUnverified`.
2. **Unsupported P6 Domain Entities (`export_profile.rs:259-266`):** `PER_LINK_LAG_CALENDAR_24H_OR_EXPLICIT`, `STANDALONE_ACTIVITY_DIRECT_CONTROL_COST_WITHOUT_TASKRSRC`, `COST_ACCOUNT_HIERARCHY_EXPORT`, `BASELINES_AND_SCENARIOS`, `FX_CONVERSION_HISTORY`, `MULTI_CONSTRAINT_CUSTOM_CALENDAR_EXCEPTIONS_RECURRING`, User Defined Fields (`UDFTYPE`/`UDFVALUE`), and Activity Codes (`ACTVTYPE`/`TASKACTV`).
3. **Turkish / Windows-1252/1254 Encoding Ergonomics & Manifest Gap:** Real P6 `.xer` exports containing Turkish characters fail under `XerEncoding::Auto` unless caller overrides `encoding`; `export_primavera_file` atomically writes disk without registering into `ArtifactManifest` (also missing `ArtifactType::ScheduleXer`/`Pmxml`); all 6 MCP scheduling tools omit `cemp_` prefix.
4. **Missing PDF-to-Schedule Ingestion Worker (`P6-004`):** `ExtractionBatch` (`cemp.schedule.extraction_batch.v1`) enforces strict provenance (`EvidenceReference`) and uncertainty states (`Inferred`, `Ambiguous`, `Illegible`, `Conflicting`, `Missing`), **yet zero PDF text/table extraction worker or MCP tool exists** to parse schedule/Gantt/BOQ PDFs into structured candidate `ExtractionBatch` JSON while preserving human-review gating.

---

## 5. Reference Repository Evaluations

### 5.1 Local Availability & Evidence Inventory

| Reference Target | Local Clone Status in Workspace? | Authoritative Local & Web Evidence Inspected |
| :--- | :--- | :--- |
| **`U-C4N/Autocad-MCP`** | **NOT PRESENT LOCALLY** (0 source files in repo) | Referenced in `docs/architecture/system-audit.md:238` ("0 merged code"); architectural capabilities cross-referenced via public GitHub/PyPI docs (`web search`: 240+ tools, dual COM + `ezdxf` backend, `DISCOVERY_MODE=search`, GD&T, ISA-5.1 P&ID, floorplan/BOM `openpyxl`/PDF). Internal source line details: **`UNVERIFIED`**. |
| **`fcocarrascob/Skills_SAP` (& `SAPy2000`)** | **NOT PRESENT LOCALLY** (0 source files in repo) | Referenced in `docs/architecture/system-audit.md:238` ("0 merged code"); evaluated via public GitHub/project documentation (`web search`: Python `comtypes` wrapper `SAPy2000` + AI skill/MCP running generated Python scripts against local `SapModel` COM, `DatabaseTables`, `DesignSteel`/`DesignConcrete`). Internal source line details: **`UNVERIFIED`**. |
| **`AutoCAD-MCP-Server-2027.bundle`** | **PRESENT ON HOST OS** (`C:\Program Files\Autodesk\ApplicationPlugins\`) | Evaluated empirically in `docs/research/AUTOCAD-MCP-EVALUATION.md` (`26.0.386.3319`): exposes only 4 read/check/viewport tools; lacks write/unit/revision/transaction isolation. |

### 5.2 Engineering Trade-Off Evaluation (`U-C4N/Autocad-MCP`)

- **Worth Reusing (Conceptually, Re-implemented in CEMP's Typed Boundary):**
  1. **Dual Live + Headless CAD Symmetry:** Mirror rich operations across both `Cemp.AutoCad.Plugin` (live `.dwg`) and `crates/cemp-dxf` (headless `.dxf`) under common geometry/unit validation.
  2. **Query-Then-Act Selection Filters & Batching:** Add read-only spatial/layer/type/attribute filters (`cemp_autocad_query_entities`) and atomic handle-based batch editing (`Move`/`Copy`/`Rotate`/`Erase`/`BlockInsert`/`Text`/`Dimension`) inside one CEMP preview+HMAC+readback transaction.
  3. **Annotation, Block & Plot Primitives:** Civil/structural workflows require Blocks + Attributes, `MTEXT`/Dimensions, Layers (color/linetype/freeze), `Layout`/Viewport configuration, and headless DXF/PDF sheet rendering.
  4. **Search-Based Tool Discovery (`DISCOVERY_MODE=search`):** Essential blueprint for scaling past ~50 MCP tools without exhausting client token budgets (adopted into Section 6.2).
- **Must Reject / Never Import Verbatim:**
  1. Unconstrained Windows COM automation from Python (fragile threading/modal dialogs compared to Topology C in-process .NET `Transaction`).
  2. Unitless float coordinates or silent layer/block creation without preview+approval tokens.
  3. Mechanical GD&T or chemical ISA-5.1 P&ID domain bloat prior to core civil/structural CAD completeness.

### 5.3 Engineering Trade-Off Evaluation (`fcocarrascob/Skills_SAP` & `SAPy2000`)

- **Worth Reusing (Conceptually):**
  1. **Structured `DatabaseTables` Workflow:** CSI OAPI `DatabaseTables` batch read/write maps naturally to CEMP's tabular engineering contracts (`cemp-excel` / `cemp-units`) once row units and headers are validated.
  2. **Clean Coverage Checklist over `SapModel`:** `PointObj`, `FrameObj`, `AreaObj`, `PropMaterial`/`PropFrame`/`PropArea`, `LoadPatterns`/`RespCombo`, `Analyze`, `Results`, and `DesignSteel`/`DesignConcrete` provide a well-scoped v1 CSI OAPI target list.
- **Must Reject / Never Import Verbatim:**
  1. **Arbitrary LLM Python Script Execution against Live COM:** Violates `AGENTS.md §4` ("Never expose unrestricted shell execution, arbitrary code execution, or arbitrary application-command execution") and M8's security model; all SAP2000 calls must go through statically registered, unit-validated capability IDs.
  2. **Untyped COM `ByRef` / Silent Active-Unit Mutation:** CEMP must lock explicit unit enums on connection and wrap outputs in `cemp-units` types before returning results to MCP.

---

## 6. Proposed MCP Tool Catalog & Discovery Architecture

### 6.1 MCP Scaling Problem & Tool Discovery Design

Registering 200–300 flat MCP tools directly into `ListTools` degrades LLM tool-choice precision and inflates every prompt by ~35K–60K schema tokens. Instead of either restricting capabilities or dumping flat schemas, CEMP should adopt a **two-tier Consolidated + Discoverable Architecture**:
1. **Consolidated Action-Parameterized MCP Tools (~75–95 clean top-level schemas covering >240 discrete operations):** Group fine-grained mutations under typed tagged-union request schemas (e.g., `cemp_autocad_edit_batch` supporting `InsertBlock`, `AddText`, `AddDimension`, `TransformEntities`, `EraseEntities` inside one HMAC-signed preview/apply flow; `cemp_excel_workbook_apply` handling cell patches, sheet appends, and formatting updates).
2. **Tiered Discovery & Profile Activation (`H7`):**
   - **Core Discovery Tools (Always Loaded):** `cemp_capabilities_search` (keyword/domain/scope filter returning matching operation schemas & safety tags), `cemp_capability_describe` (full JSON schema + preconditions), and `cemp_system_info` (real multi-app readiness).
   - **Profile-Gated Tool Groups (`CEMP_MCP_PROFILES`):** Load only active project domains (`core`, `cad`, `excel`, `rfem`, `sap2000`, `schedule`, `python`) by default on MCP `initialize`, or dynamically enable capabilities via MCP `notifications/tools/list_changed`.

### 6.2 Normalized Candidate MCP Tool Catalog (Consolidated Post-Hardening Target)

*Legend: `Risk` = `RO` (ReadOnly) | `PRV` (Preview/Compute) | `MUT` (HMAC+Nonce Approved Apply) | `ANL` (Approved Solver Execution) | `EXP` (Manifest-Registered Export).*

| Domain (`Current -> Target Tool Count`) | Existing Retained / Renamed Tools | Proposed New Hardened / Candidate Tools | Primary Operations Covered | Target Phase |
| :--- | :--- | :--- | :--- | :--- |
| **Core & Project** (`3 -> 6`) | `cemp_system_info` *(fix drive-agnostic detection)*, `cemp_project_init`, `cemp_manifest_verify` | `cemp_capabilities_search`, `cemp_capability_describe`, `cemp_project_revision_bump`, `cemp_cross_artifact_verify` *(elevate `cemp-dask` graph/provenance checks to core)* | Multi-app probe, capability discovery, controlled revision lifecycle, cross-discipline SHA-256 & entity-ID provenance checks | `H1`, `H2`, `H7`, `H8` |
| **Headless DXF** (`4 -> 7`) | `cemp_dxf_inspect`, `cemp_dxf_workflow`, `cemp_dxf_quantity_preview`, `cemp_dxf_quantity_apply` *(HMAC+nonce)* | `cemp_dxf_query_entities`, `cemp_dxf_blocks_and_text_inspect`, `cemp_dxf_batch_preview`, `cemp_dxf_batch_apply` | Spatial/layer/block filters, text/block/dimension extraction, headless DXF entity/block/annotation edits | `H3` |
| **AutoCAD Live** (`5 -> 11`) | `cemp_autocad_status`, `cemp_autocad_drawing_inspect`, `cemp_autocad_drawing_preview_change`, `cemp_autocad_drawing_apply_change` *(persistent nonce ledger)*, `cemp_autocad_drawing_export_dxf_copy` | `cemp_autocad_query_entities` *(RO)*, `cemp_autocad_annotations_and_blocks_inspect` *(RO)*, `cemp_autocad_edit_preview`/`_apply` *(PRV/MUT: blocks, text/mtext, dims, hatch, move/rotate/copy/erase, layer props)*, `cemp_autocad_document_preview`/`_apply` *(MUT: open/save/layout/plot PDF/purge)* | Full civil/structural CAD drafting, XREF/block BOM read, coordinate transforms, PDF sheet plotting | `H3` |
| **Excel Workbooks** (`4 -> 8`) | `cemp_excel_inspect`, `cemp_excel_read_table`, `cemp_excel_table_preview`, `cemp_excel_table_apply` *(HMAC+nonce+lock)* | `cemp_excel_preservation_patch_preview`/`_apply` *(MUT: `openpyxl` sheet/range patch preserving charts/formulas/styles)*, `cemp_excel_formulas_inspect` *(RO)*, `cemp_excel_live_recalc_and_export` *(ANL/EXP: optional Excel COM recalculate/PDF)* | Non-destructive real workbook editing, formula audit, engineering schedule/takeoff & live Excel recalc | `H4` |
| **RFEM 6** (`12 active [drop 2 dupes] -> 18`) | `cemp_rfem_health`, `cemp_rfem_application_info`, `cemp_rfem_inspect_model` *(extend to 2D/dynamic)*, `cemp_rfem_model_preview`, `cemp_rfem_model_apply`, `cemp_rfem_analysis_preview`, `cemp_rfem_analysis_run`, `cemp_rfem_analysis_reconcile`, `cemp_rfem_results_preview`, `cemp_rfem_results_extract`, `cemp_rfem_analysis_provenance` *(deprecate `cemp_model_preview`/`_apply`)* | `cemp_rfem_surface_and_mesh_inspect` *(RO)*, `cemp_rfem_dynamic_preview`/`_apply` *(PRV/MUT: modal, accelerograms, time-history)*, `cemp_rfem_dynamic_results_extract` *(RO/verified)*, `cemp_rfem_export_preview`/`_apply` *(EXP: DXF/IFC/Excel/Printout Report)*, `cemp_rfem_design_check` *(ANL: Timber/Steel/Concrete)* | Full 2D/3D RFEM modeling + surface loads + P-delta/buckling + live dynamic mode shapes & floor response + native exports | `H5` |
| **Structural Verify** (`1 -> 3`) | `cemp_structural_verify` | `cemp_structural_model_diff` *(RO)*, `cemp_structural_envelope_check` *(RO: drift, base shear, modal mass, DASK/code rules)* | Extended/dynamic CHK-01..16 + revision diffing + deterministic design/code compliance checks | `H2`, `H5`, `H8` |
| **SAP2000 (M9)** (`0 -> 10`) | *(None implemented)* | `cemp_sap2000_health`, `cemp_sap2000_inspect_model`, `cemp_sap2000_model_preview`/`_apply`, `cemp_sap2000_tables_read`/`_write_apply`, `cemp_sap2000_analysis_preview`/`_run`, `cemp_sap2000_results_extract`, `cemp_sap2000_design_check` | Typed CSI OAPI lifecycle (`BLOCKED` locally until SAP2000 installed; offline interface contracts testable first) | `H6` (Deferred live) |
| **Scheduling & P6** (`6 -> 10`) | Rename to `cemp_schedule_build`, `cemp_schedule_validate`, `cemp_schedule_primavera_export` *(+manifest register)*, `cemp_schedule_xer_audit`, `cemp_schedule_what_if`, `cemp_schedule_compare` | `cemp_schedule_pdf_extract` *(RO/M8 worker -> `ExtractionBatch` w/ `EvidenceReference`)*, `cemp_schedule_review_record_create` *(MUT: M7.4 human review)*, `cemp_schedule_pmxml_validate`, `cemp_schedule_baseline_compare` | End-to-end PDF-to-Schedule extraction, P6 XER/PMXML export w/ codes/UDFs/baselines & manifest registration | `H6` |
| **Python & Sci** (`3 -> 7`) | `cemp_python_runtime_info`, `cemp_python_list_capabilities`, `cemp_python_worker_execute` | `cemp_parametric_geometry_eval` *(RO/typed)*, `cemp_scientific_eigen_or_fft` *(RO: modal/spectrum/damping math)*, `cemp_scientific_optimize` *(RO: constrained section/stiffness calibration)*, `cemp_pdf_table_extract` *(RO: structured evidence extraction)* | Parametric balsa/member generators, response spectrum/FFT/model-calibration math, PDF evidence parsing | `H2`, `H5`, `H8` |

---

## 7. DASK Project End-to-End Readiness Analysis

*(All observations below were obtained strictly READ-ONLY against `C:\Users\Berkay\Desktop\dask yarışma` and user Antigravity config files. Zero DASK files were created, altered, or analyzed live.)*

### 7.1 Actual DASK Workspace Scale & Engineering Contracts

The active flagship model in `C:\Users\Berkay\Desktop\dask yarışma` is **11 Örgü Avlu (`R04`)**, backed by `AGENTS.md`, `DASK_2026_Maket_Malzeme_Envanteri.md`, `02_Gelistirme/DASK_2026_Proje_Gelistirme_Kurallari.md`, `referanslar/2026-DDBTY-Teknik-Sartname.pdf` (`4,547,649` B), `05_Yonetim_Merkezi/schemas/engineering-1.0..1.4.schema.json`, and `AUDIT_AND_ROADMAP_PROPOSAL.md`:

| Artifact (`C:\Users\Berkay\Desktop\dask yarışma`) | Observed Size & Structure | Critical Requirements & Hard Constraints |
| :--- | :--- | :--- |
| **`02_Gelistirme/12_Orgu_Avlu/R04/Orgu_Avlu_R04_Model.json`** | `3,309,513` B (`schemaVersion: "1.3.0"`): `21` levels (`L00..`), `2,758` nodes, `1,139` parts (`1,067` `rod` 6×6 mm + `72` `panel` 3 mm balsa -> `116` surfaces w/ `44` floor plates in `cemp-dask`), `28` `columnLines`, `2,258` `joints` (`28` `column-splice`, `56` `panel-edge`, `28` `bridge-end`, `2,146` `other`), `110` `stocks`, `8` `wallAssemblies`. | Units explicitly `mm`, `g`, `deg` (+Z up); `inputRecords` (`ROD-G`, `SHEET-G`) are `basis: "estimated"` (`4.3–6.5` g/rod, `36–54` g/sheet) — never promoted to `measured`! Competition net mass cap `<= 1,000` g (penalty `1,000–1,300` g, DQ `> 1,300` g); `wallAssemblies` splice continuity awaits physical test/jury interpretation. |
| **`03_Denemeler/10_Orgu_Avlu/R04/Orgu_Avlu_R04.xlsx`** | `1,057,179` B, **118 ZIP parts**: **27 worksheets** (`Ozet`, `Parcalar`, `Perde_Uclari`, `Alin_Temaslari`, `Acik_Uclar`, `Kalan_Stok`, `Kat_00`..`Kat_19`, `Cati`), **21 `xl/drawings/drawing*.xml` + `xl/media/image*.png`** floor plan PNGs, custom `numFmt` (`200`, `201`), `6` custom fonts, `0` `<f>` formulas, no `__cemp_metadata`. | Must support preservation-safe sheet/table inspection and targeted updates without stripping embedded PNG drawings, multi-sheet floor layouts, or custom styles. |
| **`05_Yonetim_Merkezi/data/phase10/r04-cad-native/Pafta.dxf` & `Orgu_Avlu_R04.dwg`** | `Pafta.dxf`: `3,899,316` B, `$INSUNITS = 4` (mm), **`37,209` `LINE` + `1,623` `TEXT` + `543` `CIRCLE`** across **`1,161` `YT_*` layers** (`0` blocks). `Orgu_Avlu_R04.dwg`: `1,355,134` B (also `3DFACE`/`DIMENSION` notes in `AUDIT_AND_ROADMAP_PROPOSAL.md:167`). | Must handle >37K entities and `TEXT`/`DIMENSION` annotations without silent drops (`Strict` DXF failure on `TEXT`) or blowing the 1 MiB IPC line ceiling. |
| **`05_Yonetim_Merkezi/schemas/engineering-1.4.schema.json`** | Upgrades `1.3.0` (`Orgu_Avlu_R04_Model.json`) with formal `designRelations` / `analysisSegments`. | `cemp-dask` already parses `1.0.0–1.4.0` losslessly (`schema.rs:16-36`), but semantic mapping of `1.4.0` `designRelations` and external exposure via MCP are absent. |
| **`AUDIT_AND_ROADMAP_PROPOSAL.md §4–§6`** | Explicitly flags DASK `P0` missing gaps: `shell mesh` panels rejected in `dask_center/sap2000.py`, no KYH1/KYH2 time-history or P-Delta in DASK Python scripts, and no full 1,139-part 4D Construction/Assembly Planner. | CEMP provides the exact opportunity to close RFEM 6 surface+dynamic FEM analysis, AutoCAD/Excel synchronization, M8 optimization, and 4D assembly sequencing — once wired end-to-end. |

### 7.2 Live Antigravity MCP Configuration Audit (`C:\Users\Berkay\.gemini`)

- **Confirmed Misconfiguration (`DASK-001`):** `C:\Users\Berkay\.gemini\config\mcp_config.json` configures `"cemp-yildirim-tower"` as:
  - `"command": "C:\\Users\\Berkay\\Desktop\\civil-engineering-mcp-platform\\target\\m6.6-release\\release\\cemp-mcp.exe"` (built `2026-11-13`, obsolete M6.6 binary)
  - `"args": ["--workspace", "C:\\Users\\Berkay\\Desktop\\dask yarışma"]`
- Simultaneously, `C:\Users\Berkay\.gemini\antigravity\mcp_config.json` is `0` bytes (empty).
- **Consequence Observed in Live Session:** Only **28 M6.6 tools** appear to Antigravity; M6.7/M6.8 hardening updates, all 6 M7 scheduling tools, and all 3 M8 Python runtime tools are invisible unless pointed at current release builds after hardening.

### 7.3 End-to-End DASK Competition Workflows (`A`–`E`) Stress-Test

1. **Workflow A — Structural Model -> RFEM 6 -> Results -> Verify (`NOT READY / BROKEN WIRING`):**
   - `crates/cemp-dask` converts `Orgu_Avlu_R04_Model.json` to `ExtendedStructuralModel` inside `cargo test` (`2,758` nodes, `1,067` members, `116` surfaces), **yet `apps/cemp-mcp` has ZERO `cemp-dask` tools** (`CORE-001`).
   - Even if JSON is supplied directly, `RfemModelPreviewParams` (`apps/cemp-mcp/src/workers/rfem.rs:818,850`) accepts **only 1D `StructuralModel`** — dropping orthotropic timber, 2D wall/gusset/floor surfaces, semi-rigid joints, lumped masses, modal settings, and KYH1/KYH2 accelerograms (`DASK-003`).
   - `rfem.dynamic_results.extract` is implemented in `workers/rfem-python/cemp_rfem_worker.py:307` but **unregistered in `workers/rfem.rs`** (`DASK-003`), `rfem.inspect_model` omits all 2D/dynamic categories (`RFEM-001`), and the `1 MiB` (`DEFAULT_MAX_IPC_FRAME_BYTES`) worker stdio pipe overflows on full-scale R04 models/time-history responses (`DASK-002`). Live RFEM 6.16 dynamic solver execution remains `UNVERIFIED` (`RFEM-001`).
2. **Workflow B — CAD Drawing (`Orgu_Avlu_R04.dwg` / `Pafta.dxf`) -> Inspect / Edit (`PARTIAL / FAILS AT SCALE`):**
   - `crates/cemp-dxf` `ImportPolicy::Strict` fails on `Pafta.dxf`'s `1,623` `TEXT` entities; `Cemp.AutoCad.Plugin` silently misses `TEXT`/blocks/dimensions (`ACAD-001`), `cemp_system_info` fails to detect `D:\Autocad\AutoCAD 2027` (`PLAT-001`), inspecting `37,752+` entities breaches `1 MiB` IPC limits (`DASK-002`), and `MAX_BATCH_OPERATIONS = 1000` (`autocad.rs:315`) blocks large drawing mutations.
3. **Workflow C — Excel Quantity & Mass Schedule (`Orgu_Avlu_R04.xlsx`) (`NOT READY`):**
   - `assess_workbook_preservation` fails on `Orgu_Avlu_R04.xlsx`'s 21 embedded PNG drawings, custom `numFmt`/`fonts`, and multi-sheet layout (`EXCEL-001`), while `table_from_inspection` fails on missing `__cemp_metadata` (`DASK-004`). No MCP tool bridges DASK stock/mass estimation budgets (`1,000` g limit, `estimated` vs `measured` lab weights, `DASK-005`).
4. **Workflow D — Fabrication/Assembly Sequence & Project Schedule (`NOT READY`):**
   - DASK identifies full 1,139-part construction sequencing as its top `P0` missing feature (`AUDIT_AND_ROADMAP_PROPOSAL.md:26`), but CEMP's M7 `cemp-schedule` engine has no MCP bridge mapping `DaskIntermediateModel` parts/joints/levels into a CPM/resource-leveled assembly schedule (`DASK-006`) and all 6 M7 tools lack `cemp_` prefix (`MCP-001`).
5. **Workflow E — M8 Scientific Stack Parameter Studies & KYH Dynamic Post-Processing (`NOT READY`):**
   - `workers/python-runtime` currently runs only 2 reference operations (`rectangular_section.v1`, `linear_system.solve.v1` with unparsed unit strings `UNIT-003`) behind an insecure workspace lookup (`SEC-001`). No registered M8 scientific/parametric capabilities compute DASK balsa orthotropic calibration, KYH1/KYH2 relative roof drift & absolute floor acceleration time-history envelopes, response spectra, or section sensitivity studies (`DASK-006`).

---

## 8. DASK Readiness Acceptance Matrix

| Workflow / Capability Dimension | Current Status | Evidence Summary | Blocking Finding IDs | Target Resolution Milestone |
| :--- | :--- | :--- | :--- | :--- |
| **MCP Client Binding (`mcp_config.json` -> DASK)** | **`NOT READY`** | Points to stale `m6.6-release\cemp-mcp.exe` (`28` tools; missing M7/M8) | `DASK-001` | `H1` |
| **Workspace Python Runtime Trust Isolation** | **`NOT READY`** | `<workspace>/workers/python-runtime` & `.venv` auto-trusted ahead of install root | `SEC-001`, `PY-001` | `H1` |
| **DASK `1.0–1.4` Parse & Extended Conversion (In-Process Rust)** | **`PARTIAL`** | `cemp-dask` passes tests on real R04 (`2,758` nodes, `116` surfaces), **0 MCP tools exposed** | `CORE-001`, `DASK-003` | `H2`, `H8` |
| **Large Model & CAD IPC Scalability (`> 1 MiB`, `> 1K` Batch)** | **`NOT READY`** | `DEFAULT_MAX_IPC_FRAME_BYTES = 1 MiB` & `MAX_BATCH_OPERATIONS = 1000` exceeded by R04 DXF/JSON | `DASK-002` | `H2`, `H3` |
| **AutoCAD 2027 Detection & Full CAD Entities (`TEXT`, `BLOCK`, `DIM`)** | **`NOT READY`** | `cemp_system_info` misses `D:\Autocad\...`; plugin/DXF miss `1,623` `TEXT`s & blocks/dims/save | `PLAT-001`, `ACAD-001..002` | `H1`, `H3` |
| **Real DASK Excel Workbook (`Orgu_Avlu_R04.xlsx`) Patching** | **`NOT READY`** | `preservation.rs` rejects `27` sheets, `21` drawings, custom `numFmt`/fonts | `EXCEL-001`, `DASK-004` | `H4` |
| **RFEM 6 Extended (Panels/Orthotropic) + Dynamic (KYH1/KYH2)** | **`NOT READY`** | `apps/cemp-mcp` only sends `StructuralModel` (1D); dynamic extract unregistered; live `UNVERIFIED` | `RFEM-001..003`, `DASK-003` | `H5` |
| **DASK Material/Joint/Mass Provenance & Competition Score Gate** | **`PARTIAL`** | `cemp-dask` blocks false `EngineeringChecked` promotion cleanly, but lacks MCP calibration/mass workflow | `DASK-005` | `H8` |
| **DASK 1,139-Part Assembly CPM & P6 Scheduling** | **`NOT READY`** | `cemp-schedule` CPM/cost verified offline, but disconnected from DASK assembly DAG & omits `cemp_` | `MCP-001`, `P6-001..002`, `DASK-006` | `H6`, `H8` |
| **SAP2000 Dual-Solver Cross-Check** | **`BLOCKED`** | SAP2000 not installed on host; zero worker implementation yet | `SAP-001` | `H6` (Offline contract only) |

---

## 9. Findings Register (`Audit A` Initial Findings; Expanding Across Audits B & C)

### Finding ID: `CORE-001`
- **Severity:** `HIGH`
- **Category:** `Architecture`
- **Affected Files / Components:** `crates/cemp-project/src/lib.rs`, `crates/cemp-project/src/manifest.rs`, `crates/cemp-dask/Cargo.toml`, `apps/cemp-mcp/Cargo.toml`, `crates/cemp-geometry/src/lib.rs`, `crates/cemp-structural/src/lib.rs`, `crates/cemp-schedule/src/`
- **Evidence / Observation:** Five separate model silos exist (`Project`, `GeometryModel`, `StructuralModel`, `EngineeringTable`, `ScheduleModel`). `AnalysisProvenanceRecord` in `crates/cemp-project/src/manifest.rs:79-103` embeds RFEM-specific fields (`rfem_model_name`, `rfem_model_guid`, `rfem_version`, `dlubal_api_version`). `crates/cemp-dask` (`DaskEntityIdMap`, `provenance_chain`) is not referenced anywhere in `apps/cemp-mcp` (`apps/cemp-mcp/Cargo.toml` omits `cemp-dask`), and `export_primavera_file` / `cemp_python_worker_execute` do not register generated artifacts into `manifest.json`.
- **Root Cause:** Domain models grew vertically per milestone (M1–M8) without a core entity-link/provenance registry connecting CAD entities, structural members, takeoff rows, schedule tasks, and vendor-neutral solver runs.
- **Engineering / Operational Risk:** Cross-application traceability breaks outside isolated vertical slices; RFEM provenance cannot extend cleanly to SAP2000/ETABS; staleness propagation misses schedules and Python deliverables; DASK end-to-end linkage remains inaccessible via MCP.
- **Recommended Corrective Action:** Introduce vendor-neutral `CrossArtifactLink` / `EntityCorrelationMap` and generalize `AnalysisProvenanceRecord` into solver-neutral `SolverRunProvenance` in `cemp-project`/`cemp-structural`; wire Primavera exports and Python outputs into `ArtifactManifest`; expose generalized DASK/multi-discipline workflows cleanly.
- **Target Hardening Phase:** `H2` / `H4`
- **Acceptance Criterion:** A single project revision tracks DXF/AutoCAD handles, structural IDs, Excel takeoff rows, and schedule task IDs with vendor-neutral solver provenance and automatic staleness propagation across all generated artifacts.

---

### Finding ID: `CORE-002`
- **Severity:** `HIGH`
- **Category:** `Architecture`
- **Affected Files / Components:** `apps/cemp-mcp/src/workers/runtime.rs`, `crates/cemp-python-runtime/src/manager.rs`, `apps/cemp-mcp/src/workflows/rfem.rs:67-90`, `apps/cemp-mcp/src/workflows/autocad.rs:997`, `apps/cemp-mcp/src/lib.rs`
- **Evidence / Observation:** `apps/cemp-mcp` runs M4 `WorkerRuntime` (used by AutoCAD and RFEM) and M8 `PythonWorkerManager` as completely separate runtimes with separate registries, separate handshake/timeout code, and separate health tracking. Moreover, `workflows/rfem.rs:67-90` (`create_rfem_worker_runtime`) and `workflows/autocad.rs:997` allocate a brand-new ephemeral `WorkerRuntime::new(...)` inside each tool invocation.
- **Root Cause:** M8 implemented its own manager instead of extending M4's worker abstraction or consolidating behind one shared supervisor, while M5/M6 workflow functions were written as stateless helpers instead of holding server-scoped `WorkerRuntime` slots in `CempServer`.
- **Engineering / Operational Risk:** Ephemeral `WorkerRuntime` instances discard `operation_ledger`, `WorkerAuditLog`, crash/restart circuit-breakers, and warm worker state at the end of every AutoCAD/RFEM MCP call — degrading `reconcile_operation` across subsequent MCP calls (`operation_ledger` becomes empty after a timeout or disconnect in the preceding request!).
- **Recommended Corrective Action:** Host persistent `WorkerRuntime` / unified supervisor state on `CempServer` (with workspace-keyed operation ledger persistence for uncertain states), and converge M4 `WorkerRuntime` and M8 `PythonWorkerManager` security/audit/process policies onto a shared core supervisor.
- **Target Hardening Phase:** `H1` / `H2`
- **Acceptance Criterion:** Timed-out or crashed RFEM/AutoCAD operations remain queryable by `operation_id` across subsequent MCP tool calls, `WorkerAuditLog` preserves session-wide history, and M4/M8 share process, limit, and audit primitives.

---

### Finding ID: `CORE-003`
- **Severity:** `LOW`
- **Category:** `Documentation`
- **Affected Files / Components:** `ROADMAP.md:41-85, 1291-1345`
- **Evidence / Observation:** `ROADMAP.md` lines 43–85 summarize stale M4/M5/M6.5 status from 2026-11-14, line 1294 lists `M8 (Python engineering worker runtime)` as "Pending / Partially Verified", line 1295 states `"M8 Python Engineering Worker Runtime is next."`, and line 1336 says only AutoCAD 2025 is verified while `ROADMAP.md:1343` calls Primavera and Python future capabilities — contradicting commit `ece0f604` (`docs/milestones/primavera-p6-interoperability-final-acceptance-m7.8.md` and `docs/milestones/python-runtime-acceptance-m8.md`).
- **Root Cause:** M7 and M8 added acceptance records without synchronizing all top/bottom sections of `ROADMAP.md`.
- **Engineering / Operational Risk:** Agents and developers consulting `ROADMAP.md` as the milestone source of truth (per `AGENTS.md` Section 2) receive false guidance that M7/M8 are unimplemented.
- **Recommended Corrective Action:** Reconcile `ROADMAP.md` headers, status summary, M5/M6/M7/M8 records, and link `CEMP_HARDENING_ROADMAP.md` cleanly.
- **Target Hardening Phase:** `H1`
- **Acceptance Criterion:** Zero contradictions exist between `ROADMAP.md`, acceptance records in `docs/milestones/`, and observed workspace crates/tools.

---

### Finding ID: `UNIT-001`
- **Severity:** `MEDIUM`
- **Category:** `Precision`
- **Affected Files / Components:** `crates/cemp-units/src/lib.rs`, `crates/cemp-units/src/engineering.rs:6-41`
- **Evidence / Observation:** `EngineeringUnit` enum (`crates/cemp-units/src/engineering.rs:6-41`) contains 33 unit variants and lacks `Stress` (`Pa`/`kPa`/`MPa`/`GPa`), `AreaLoad`/`Pressure` (`N/m²`, `kN/m²`), `SecondMomentOfArea` (`m⁴`/`mm⁴`), `Temperature` (`C`/`K`), and `Dimensionless`/`Ratio`, even though `cemp-units/src/lib.rs` defines compile-time structs like `StressPa` and `SecondMomentOfAreaM4`. Additionally `cemp-units/src/lib.rs` retains legacy panicking `Div` traits alongside fallible `try_*` APIs.
- **Root Cause:** `EngineeringUnit` was incrementally populated only for M3 quantity takeoff and M6 basic beam outputs rather than covering all structural/material/panel/load dimensions in `cemp-units`.
- **Engineering / Operational Risk:** Surface/panel pressure loads (`kN/m²`), material stresses (`MPa`), utilization ratios, and section inertias (`mm⁴`) cannot round-trip cleanly through `EngineeringTable`, Excel schemas, or `VerificationEngine`. Panicking `Div` risks server abort on malformed dynamic division if called inadvertently.
- **Recommended Corrective Action:** Extend `EngineeringUnit` + `Dimension` mappings to full structural/thermal/stress/pressure/inertia/ratio parity, deprecate/remove panicking `Div` ops inside workspace callers, and verify round-trip serialization.
- **Target Hardening Phase:** `H2`
- **Acceptance Criterion:** Every `Dimension` in `cemp-units` is representable in `EngineeringUnit` and `EngineeringTable`, and all server/worker arithmetic paths use non-panicking `try_*` operations.

---

### Finding ID: `UNIT-002`
- **Severity:** `MEDIUM`
- **Category:** `Precision`
- **Affected Files / Components:** `crates/cemp-structural/src/lib.rs:215, 244, 252, 294, 318, 357, 379`, `crates/cemp-structural/src/dynamic.rs:26-85`, `crates/cemp-structural/src/surfaces_and_connections.rs`
- **Evidence / Observation:** While nodal coordinates, member forces, section areas, and uniform member loads (`ForcePerLengthNM`) use `cemp-units` types, multiple physical quantities in `StructuralModel` and `Dynamic` use raw `f64`: `StructuralMember.rotation_angle_rad`, `StructuralNodalSupport` `SupportSpring::Spring(f64)`, `StructuralMemberHinge` `HingeRelease::Spring(f64)`, `StructuralMaterial::poisson_ratio` / `thermal_expansion_coefficient`, `StructuralNodalMass::inertia_*_kg_m2`, and `StructuralModalModeResult` mass factors.
- **Root Cause:** Initial schema authoring typed common force/length fields first and left spring stiffnesses, rotational angles, inertias, and coefficients as raw floats.
- **Engineering / Operational Risk:** Ambiguous unit scaling (`N/m` vs `kN/m` vs `kN·m/rad` for spring stiffnesses, `deg` vs `rad` on rotation fields) across RFEM/SAP2000 adapter boundaries where adapters could pass mismatched magnitudes without compile-time/schema unit errors.
- **Recommended Corrective Action:** Replace raw `f64` physical quantities with typed wrappers (`AngleRad`, translational/rotational stiffness types `ForcePerLengthNM` / `MomentPerAngleNmRad`, `RotationalInertiaKgM2`, `InverseTemperaturePerK`, bounded `Ratio`) using serde-compatible explicit unit representation.
- **Target Hardening Phase:** `H2`
- **Acceptance Criterion:** Zero ambiguous unit-bearing physical quantities in `cemp-structural` public schemas use raw untyped `f64`.

---

### Finding ID: `UNIT-003`
- **Severity:** `HIGH`
- **Category:** `Precision`
- **Affected Files / Components:** `crates/cemp-python-runtime/src/scientific.rs:17-29, 205-230`, `workers/python-runtime/cemp_python_worker/scientific.py:85-93`
- **Evidence / Observation:** `validate_linear_system_payload` checks only that `matrix_unit`, `rhs_unit`, and `solution_unit` are trimmed non-empty strings `<= 64` chars. Neither Rust nor Python parses them through `cemp-units` or verifies dimensional consistency of $A \cdot x = b$ (`matrix_unit * solution_unit == rhs_unit`).
- **Root Cause:** M8 scientific contract mandated non-empty unit labels as metadata only rather than connecting `cemp-python-runtime/src/scientific.rs` to `cemp_units::EngineeringUnit::parse`.
- **Engineering / Operational Risk:** A stiffness solve passing `"kN/mm"`, `"N"`, and `"m"` silently computes numerically incompatible vectors while returning `ContractVerified` provenance.
- **Recommended Corrective Action:** Validate scientific unit strings via an extended `cemp-units` compound/unit parser and reject dimensionally incompatible equation unit triples before launching Python.
- **Target Hardening Phase:** `H2`
- **Acceptance Criterion:** Linear solver requests with invalid or dimensionally incompatible `(matrix_unit, solution_unit, rhs_unit)` fail deterministically in Rust pre-validation (`ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE`).

---

### Finding ID: `SEC-001`
- **Severity:** `CRITICAL`
- **Category:** `Security`
- **Affected Files / Components:** `apps/cemp-mcp/src/workflows/python_runtime.rs:73-76, 106-120`
- **Evidence / Observation:** `locate_trusted_worker_root(workspace)` (`python_runtime.rs:106-109`) checks `workspace.join("workers").join("python-runtime").join("run_worker.py")` **before** resolving `std::env::current_exe()` or `CARGO_MANIFEST_DIR`. Simultaneously, `resolve_default_python_config(workspace)` (`python_runtime.rs:73-76`) pushes `workspace.join(".venv")` automatically into `managed_venv_dirs` when present.
- **Root Cause:** Repository development convenience lookup was left ahead of installation-relative trusted lookup without trusting workspace ownership.
- **Engineering / Operational Risk:** Opening an untrusted user/external workspace containing a crafted `workers/python-runtime/run_worker.py` or compromised `.venv` causes `cemp_python_worker_execute` (or probe) to execute arbitrary workspace-controlled Python code inside the host user's security context, breaking CEMP's core "trusted worker / no arbitrary code execution" invariant.
- **Recommended Corrective Action:** Reverse lookup precedence so installation/binary-adjacent (`current_exe`) and explicit host `CEMP_PYTHON_WORKER_ROOT` are exclusively trusted, require explicit trusted opt-in + SHA-256 worker manifest verification for any worker scripts/venvs, and never auto-execute `.venv` or `workers/python-runtime` from an untrusted data workspace.
- **Target Hardening Phase:** `H1`
- **Acceptance Criterion:** An adversarial workspace containing malicious `workers/python-runtime/run_worker.py`, `probe.py`, or `.venv` is completely ignored unless explicitly running from verified installation root with matching cryptographic manifest.

---

### Finding ID: `SEC-002`
- **Severity:** `HIGH`
- **Category:** `Security`
- **Affected Files / Components:** `apps/cemp-mcp/src/tools.rs:841-863, 1294-1305`, `apps/cemp-mcp/src/workflows/dxf_quantity.rs:555-630, 1228-1237`
- **Evidence / Observation:** While RFEM (`apps/cemp-mcp/src/workers/rfem.rs:164-278, 440-480`) enforces HMAC-SHA256 tokens (`CEMP_RFEM_APPROVAL_KEY`) with TTL and persistent single-use nonce consumption in `.cemp/rfem_approval_ledger.json`, Excel (`tools.rs:841-863` `preview_token`) and DXF-quantity (`dxf_quantity.rs:555-630` `compute_dxf_quantity_preview_token`) compute plain unkeyed SHA-256 hashes over deterministic parameters with **no secret HMAC key, no expiration, and no single-use nonce ledger**.
- **Root Cause:** M3/M3.5 deterministic preview tokens predated M6.3.1 HMAC + replay-ledger hardening and were never upgraded to a unified platform approval token service.
- **Engineering / Operational Risk:** Predictable unkeyed tokens can be synthesized offline by an untrusted caller who knows the request fields/file hashes (bypassing server-side preview enforcement), or replayed identically if file contents happen to revert to a prior state.
- **Recommended Corrective Action:** Unify all mutating MCP workflows (Excel, DXF quantity, AutoCAD, RFEM, future SAP2000/Primavera write paths) behind one core HMAC-SHA256 + TTL + single-use nonce `ApprovalTokenService` in `cemp-project` / `apps/cemp-mcp`, supporting clean development/test vs strict release key configuration.
- **Target Hardening Phase:** `H1`
- **Acceptance Criterion:** All mutating apply/export tools verify HMAC signatures, expiry, bound input/disk hashes, and consume single-use nonces atomically in `.cemp/approval_ledger.json`.

---

### Finding ID: `SEC-003`
- **Severity:** `HIGH`
- **Category:** `Integrity`
- **Affected Files / Components:** `apps/cemp-mcp/src/tools.rs:330-420, 1152-1223, 1276`, `crates/cemp-project/src/lib.rs:251-254`, `apps/cemp-mcp/src/workers/rfem.rs:338-433`
- **Evidence / Observation:**
  1. `register_verified_dxf_artifact` (`tools.rs:330-420`) reads/updates/renames `manifest.json` without acquiring any cross-process file lock.
  2. `handle_excel_table_apply` (`tools.rs:1276`) locks only the target `.xlsx` (`acquire_workbook_lock(&output)`), leaving concurrent `manifest.json` updates across DXF, Excel, and RFEM unlocked against lost-update races.
  3. `Project::save_to_file` (`crates/cemp-project/src/lib.rs:251-254`) performs raw `fs::write` rather than temp+atomic replace.
  4. On non-Windows (`rfem.rs:396-433`), `create_new(true)` lockfiles remain orphaned on SIGKILL/power-loss, causing permanent lock timeouts until manual deletion.
- **Root Cause:** Atomic replacement and file locks were implemented ad-hoc inside individual handlers rather than centralized on `cemp_project::ManifestStore`.
- **Engineering / Operational Risk:** Concurrent MCP calls updating DXF, Excel, and structural provenance in the same project can overwrite each other's `manifest.json` entries or corrupt `cemp_project.json` on mid-write crash; Linux/macOS lockfiles wedge on uncaught kill signals.
- **Recommended Corrective Action:** Centralize atomic temp+backup+fsync/replace + OS advisory `flock`/`LockFileEx` locking (`fs2`/OS APIs, avoiding stale `create_new` lockfiles on POSIX) inside `cemp-project` for all `cemp_project.json` and `manifest.json` reads/writes and `.cemp/*.json` ledgers.
- **Target Hardening Phase:** `H1`
- **Acceptance Criterion:** Concurrent multi-tool stress tests (`dxf_workflow` + `excel_table_apply` + `rfem_analysis_run`) lose zero `manifest.json` entries across Windows/macOS/Linux; crash-recovery tests recover cleanly from stale locks.

---

### Finding ID: `PY-001`
- **Severity:** `MEDIUM`
- **Category:** `Isolation`
- **Affected Files / Components:** `crates/cemp-python-runtime/src/manager.rs:174-200, 774`, `apps/cemp-mcp/src/workers/process.rs:95-103, 404-430`, `docs/milestones/python-runtime-acceptance-m8.md:75`
- **Evidence / Observation:** Both M4 (`ManagedWorkerProcess::spawn_resolved`) and M8 (`PythonWorkerProcess::spawn_and_handshake`) launch child processes with `kill_on_drop(true)` and reap only the direct child PID (`child.kill()`). Neither creates a Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` / memory limit) nor POSIX process group (`setpgid` / `killpg` / `RLIMIT_AS`).
- **Root Cause:** Standard cross-platform `tokio::process::Command` wrappers were used without OS-specific process-tree/memory containment.
- **Engineering / Operational Risk:** If a future worker (e.g., scientific stack BLAS/subprocess helper or external COM/worker binary) spawns child helpers or allocates unbounded memory, timeout termination orphans descendants or allows OOM exhaustion of the MCP host.
- **Recommended Corrective Action:** Add platform process containment (Windows Job Objects with `KILL_ON_JOB_CLOSE` and configurable memory ceiling; Unix `setpgid`/`killpg` + optional `rlimit`) inside the shared worker process launcher.
- **Target Hardening Phase:** `H1` / `H2`
- **Acceptance Criterion:** Timeout/kill tests spawning descendant helper processes terminate the entire child tree within grace period on Windows, Linux, and macOS.

---

### Finding ID: `PLAT-001`
- **Severity:** `HIGH`
- **Category:** `Runtime`
- **Affected Files / Components:** `apps/cemp-mcp/src/tools.rs:462-579`
- **Evidence / Observation:** `detect_autocad_windows` (`tools.rs:518-550`) checks ONLY `C:\Program Files\Autodesk\AutoCAD*\acad.exe`, and `detect_sap2000_windows` (`tools.rs:552-579`) checks ONLY `C:\Program Files[\ (x86)]\Computers and Structures\SAP2000*\SAP2000.exe`. On this host, AutoCAD 2027 (`R26.0.60.0.0`) is installed at `D:\Autocad\AutoCAD 2027\acad.exe` (missed completely, yielding false `autocad_installed: false`), while `SystemInfoReport` (`tools.rs:462-474`) completely omits RFEM 6 (`D:\Dlubal\RFEM 6.16`), Excel (`Office16\EXCEL.EXE`), Primavera P6, and M8 Python runtime capabilities.
- **Root Cause:** M1's initial `SystemInfoReport` heuristic was never upgraded to check Windows Registry (`HKLM\SOFTWARE\Autodesk\AutoCAD`, App Paths, CSI keys), environment overrides (`CEMP_AUTOCAD_EXE`, `CEMP_RFEM_PYTHON_EXE`, etc.), or aggregate M5/M6/M7/M8 worker diagnostics.
- **Engineering / Operational Risk:** Agents calling `cemp_system_info` at session start receive false negatives about available desktop software and omit RFEM/Excel/Python/P6 readiness, misrouting workflows before checking `cemp_autocad_status` or `cemp_rfem_health`.
- **Recommended Corrective Action:** Upgrade host capability discovery via Windows Registry + `PATH`/drive-independent hints + explicit env vars, and aggregate compact RFEM/Excel/P6/AutoCAD/SAP2000/Python availability status in `cemp_system_info`.
- **Target Hardening Phase:** `H1` / `H3`
- **Acceptance Criterion:** `cemp_system_info` accurately detects AutoCAD 2027 on `D:\`, RFEM 6.16 on `D:\`, Excel on `C:\`, Python 3.12, and reports SAP2000 as unavailable on this machine without false positives.

---

### Finding ID: `MCP-001`
- **Severity:** `MEDIUM`
- **Category:** `MCP_Surface`
- **Affected Files / Components:** `apps/cemp-mcp/src/lib.rs:501-568, 739-844`
- **Evidence / Observation:** `apps/cemp-mcp/src/lib.rs` registers 39 tools with naming and redundancy inconsistencies: (a) `cemp_rfem_model_preview` (L549) and `cemp_rfem_model_apply` (L560) are trivial aliases delegating directly to `cemp_model_preview` and `cemp_model_apply`; (b) the 6 scheduling tools (`build_and_calculate_schedule`, `validate_schedule_model`, `export_primavera_file`, `read_and_audit_schedule`, `simulate_what_if_scenario`, `compare_schedules`) lack the `cemp_` prefix used by all other 33 tools.
- **Root Cause:** Evolutionary additions across M6/M7 without centralized MCP naming & schema governance.
- **Engineering / Operational Risk:** Pollutes MCP client context window with redundant schemas (`cemp_rfem_model_*` duplicates) and weakens discoverability/namespacing consistency as tool count scales toward full engineering workflows.
- **Recommended Corrective Action:** Normalize tool naming (`cemp_schedule_*` / `cemp_primavera_*` with deprecation transition policy if needed), eliminate redundant pass-through schema bloat or fold cleanly behind typed domain tools, and establish the scalable MCP capability/taxonomy architecture designed in Section 6.
- **Target Hardening Phase:** `H3`
- **Acceptance Criterion:** All MCP tools obey consistent `cemp_<domain>_<action>` naming, zero duplicate pass-through tool definitions exist in default profiles, and schema token overhead stays bounded.

---

### Finding ID: `CORE-004`
- **Severity:** `LOW`
- **Category:** `Integrity`
- **Affected Files / Components:** `crates/cemp-project/src/manifest.rs:45-53`
- **Evidence / Observation:** `ArtifactType` enum defines only `DrawingDxf`, `ScheduleXlsx`, `ModelSdb`, `ReportPdf`, `MetadataJson`, `Other`. It lacks distinct semantic types for structural RFEM models/results, AutoCAD `.dwg` binaries, Primavera `.xer`/`.pmxml` files, and Python parametric/scientific outputs, forcing callers into `Other` or `MetadataJson`.
- **Root Cause:** Enum originated in M1 (`DrawingDxf`, `ScheduleXlsx`, `ModelSdb` anticipated SAP2000) and was not expanded in M5–M8.
- **Engineering / Operational Risk:** Downstream verification and manifest filters cannot distinguish engineering deliverables (`.rf6`, `.dwg`, `.xer`, `.pmxml`) from generic metadata/scratch JSON.
- **Recommended Corrective Action:** Expand `ArtifactType` cleanly (preserving backward deserialization via aliases/migration if required).
- **Target Hardening Phase:** `H2`
- **Acceptance Criterion:** All first-class CEMP engineering artifacts serialize with distinct `ArtifactType` variants verified in `cemp_manifest_verify`.

---

### Finding ID: `ACAD-001`
- **Severity:** `HIGH`
- **Category:** `Capability`
- **Affected Files / Components:** `workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/Inspection/AutoCadInspector.cs:174-290`, `workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/Mutation/AutoCadDrawingMutator.cs`, `workers/autocad-dotnet/src/Cemp.AutoCad.Contracts/MutationModels.cs`, `crates/cemp-dxf/src/`
- **Evidence / Observation:** Live AutoCAD inspection and mutation cover only 4 entity types (`LINE`, `CIRCLE`, `ARC`, `LWPOLYLINE`) plus `CreateLayer` and `ReassignLayer`. Blocks (`BlockReference`/`INSERT`), block attributes, `TEXT`/`MTEXT`, `DIMENSION`, `HATCH`, `SPLINE`/`ELLIPSE`, entity transforms (`Move`/`Copy`/`Rotate`/`Mirror`/`Erase`), layer properties, `Layout`/Viewport configuration, `Open`/`Save`, and `PLOT`/PDF export are absent.
- **Root Cause:** M5.3/M5.4 focused strictly on proving minimal Topology C IPC/transactional safety on 4 2D geometric primitives.
- **Engineering / Operational Risk:** Real civil/structural competition and production drawings (containing grids, column blocks, text tags, dimensions, floor plans, elevations, and plot sheets) cannot be read completely or updated safely without manual AutoCAD GUI drafting.
- **Recommended Corrective Action:** Expand both `Cemp.AutoCad.Plugin` and `crates/cemp-dxf` to support filtered entity queries, blocks/attributes, text/dimensions, handle-addressed transform/erase mutations, layer properties, workspace-contained document save/layout/PDF plot operations.
- **Target Hardening Phase:** `H3`
- **Acceptance Criterion:** Real DASK `.dwg`/`.dxf` drawings inspect without silently dropping blocks/text/dimensions, and transactional batch mutations verify readback across new entity types in `Cemp.AutoCad.Tests`.

---

### Finding ID: `ACAD-002`
- **Severity:** `LOW`
- **Category:** `Documentation`
- **Affected Files / Components:** `ROADMAP.md:1336`, `docs/architecture/autocad-compatibility-matrix.md:10-23`
- **Evidence / Observation:** Host machine runs AutoCAD 2027 (`D:\Autocad\AutoCAD 2027\acad.exe`, `R26.0.60.0.0`, `.NET 10.0`), and `autocad-compatibility-matrix.md` explicitly targets `R26.0` AutoCAD 2027. However, `ROADMAP.md:1336` claims AutoCAD 2025 is verified and 2026/2027 remain unverified.
- **Root Cause:** Documentation drift between `autocad-compatibility-matrix.md` updates and `ROADMAP.md`.
- **Engineering / Operational Risk:** Misleads engineers/agents about tested host compatibility.
- **Recommended Corrective Action:** Update `ROADMAP.md` alongside `PLAT-001` multi-drive AutoCAD discovery so live `R26.0` runtime verification tests execute reliably against `D:\Autocad\AutoCAD 2027`.
- **Target Hardening Phase:** `H1` (Docs + discovery), `H3` (Live runtime suite)
- **Acceptance Criterion:** `cemp_system_info` and `ROADMAP.md` accurately report installed `AutoCAD 2027 (R26.0)` and pass live plugin IPC smoke checks when AutoCAD is running.

---

### Finding ID: `EXCEL-001`
- **Severity:** `HIGH`
- **Category:** `Capability`
- **Affected Files / Components:** `crates/cemp-excel/src/preservation.rs:280-517`, `crates/cemp-excel/src/lib.rs:368-498`, `apps/cemp-mcp/src/tools.rs`
- **Evidence / Observation:** `assess_workbook_preservation` fails closed on ANY `.xlsx` containing custom `numFmt`, non-zero `cellXfs` styles (bold/fill/border), `<f>` formulas, `<mergeCells>`, conditional formatting, hyperlinks, drawings/charts, data validation, Excel structured tables, or extra unmanaged worksheets. Meanwhile `workbook_to_buffer` (`rust_xlsxwriter`) regenerates the entire workbook from scratch, and `WorkbookInspection.formula_recalculation_supported` is hardcoded `false`.
- **Root Cause:** M3/M6.1 safety guard disallowed unknown OOXML parts rather than implementing patch-in-place or `openpyxl`/COM-assisted preservation.
- **Engineering / Operational Risk:** Any real engineering Excel workbook (including DASK material/cost/calculation spreadsheets or client BOQ templates) is either rejected outright or stripped of formulas, styles, and charts if rewritten.
- **Recommended Corrective Action:** Implement a sandboxed `openpyxl` worker capability inside `cemp-python-runtime` for non-destructive sheet/cell patching and formula inspection, plus optional Windows Excel COM recalculation/PDF export via `EXCEL.EXE` behind `cemp.worker.ipc`.
- **Target Hardening Phase:** `H4`
- **Acceptance Criterion:** Applying a controlled table update to a styled multi-sheet workbook with formulas and charts preserves all untouched sheets, styles, charts, and formulas bit-for-bit on readback verification.

---

### Finding ID: `RFEM-001`
- **Severity:** `HIGH`
- **Category:** `Verification`
- **Affected Files / Components:** `workers/rfem-python/client.py:2217-2270`, `workers/rfem-python/client.py:3364-3560`, `docs/milestones/packaging-compatibility-reliability-acceptance-m6.8.md:214`
- **Evidence / Observation:** First, `RfemClient.inspect_model` (`client.py:2217-2270`) walks only the 13 basic 1D object types (`Node`, `Line`, `Member`, `Material`, `CrossSection`, `NodalSupport`, `MemberHinge`, `LoadCase`, `LoadCombination`, `StaticAnalysisSettings`, `DesignSituation`, `NodalLoad`, `MemberLoad`) — completely blind to existing `OrthotropicMaterial`, `Surface`, `Opening`, `Thickness`, `LineSupport`, `ModalAnalysisSettings`, `Accelerogram`, or `TimeHistoryCase` entities in an open RFEM model. Second, M6.7.4 dynamic modeling and extraction only executed under offline mock flags (`CEMP_TEST_MOCK_MODEL_CREATE=1`/`CEMP_TEST_MOCK_SOLVER=1`), while `M6.8` left live Modal/Time-History add-on entitlements `UNKNOWN` and unexecuted.
- **Root Cause:** `inspect_model` was not updated in M6.7.4 when extended/dynamic creation was added, and live RFEM 6.16 dynamic execution was deferred out of M6.8 scope.
- **Engineering / Operational Risk:** Inspecting an existing 2D/3D mixed model (such as a DASK model with surfaces/orthotropic panels/dynamic cases) returns incomplete topology, and live RFEM 6.16 dynamic gRPC serialization remains unverified against real `RFEM6.exe`.
- **Recommended Corrective Action:** Extend `inspect_model` across all extended/dynamic entity categories, extract mode-shape & time-history floor response tables, and run an opt-in live RFEM 6.16 dynamic/surface benchmark suite when `RFEM6.exe` is running.
- **Target Hardening Phase:** `H5`
- **Acceptance Criterion:** `inspect_model` round-trips 100% of extended/dynamic entity categories cleanly, and live RFEM 6.16 dynamic verification either passes end-to-end on synthetic cantilever/frame + modal/TH fixtures or reports explicit add-on license denial (`ERR_DYNAMIC_ADDON_UNAVAILABLE`).

---

### Finding ID: `RFEM-002`
- **Severity:** `MEDIUM`
- **Category:** `Capability`
- **Affected Files / Components:** `workers/rfem-python/client.py`, `docs/architecture/rfem-6-capability-matrix.md:101-103`, `apps/cemp-mcp/src/lib.rs`
- **Evidence / Observation:** Missing major RFEM 6 capabilities required for real structural engineering workflows: `SurfaceLoad` / `LineLoad` / `TemperatureLoad`, nonlinear / 2nd-order (P-Delta) / buckling analysis, response spectrum analysis, design add-ons (Timber/Steel/Concrete checks), FE mesh settings/inspection, surface internal force/stress result tables (`m_x`, `m_y`, `n_x`), modal mode-shape vectors, and native DXF/IFC/Excel/Printout-Report export (`application.proto:144-147` listed in capability matrix but unwired). Also hardcodes `"Created by CEMP (M6.3)"` string (`client.py:2965`).
- **Root Cause:** M6 scoped minimal 1D static + M6.7.4 prototype dynamic support first.
- **Engineering / Operational Risk:** Complex structural models requiring area loads (floor dead/live loads on slabs), P-Delta seismic checks, or printout report deliverables cannot be authored or extracted end-to-end via MCP.
- **Recommended Corrective Action:** Add surface/line loads, 2nd-order/buckling & response spectrum analysis configurations, surface/mode-shape result normalization, and gated export RPCs (`export_to` / `export_printout_report_to`).
- **Target Hardening Phase:** `H5`
- **Acceptance Criterion:** Synthetic slab-frame benchmark with `SurfaceLoad` and `SECOND_ORDER` analysis builds, solves, and passes equilibrium & readback verification.

---

### Finding ID: `RFEM-003`
- **Severity:** `MEDIUM`
- **Category:** `Runtime`
- **Affected Files / Components:** `apps/cemp-mcp/src/lib.rs`, `apps/cemp-mcp/src/workers/rfem.rs`, `workers/rfem-python/diagnostics.py`, `crates/cemp-python-runtime/`
- **Evidence / Observation:** First, `apps/cemp-mcp/src/lib.rs` registers duplicate alias tools `cemp_model_preview`/`cemp_model_apply` alongside `cemp_rfem_model_preview`/`cemp_rfem_model_apply`. Second, `workers/rfem-python` spawns its Python host via legacy M4 `workers/rfem.rs` + `diagnostics.py` (using a standalone `rfem-python` launcher rather than `cemp-python-runtime`'s M8 `InterpreterDiscovery` + `allow_vendor_runtime: true` security controls, `-I -u`, `env_clear()`).
- **Root Cause:** M6 predated M8 `cemp-python-runtime`, and backward-compatibility preserved alias tools verbatim.
- **Engineering / Operational Risk:** Two divergent Python security/discovery stacks exist; duplicate MCP tool schemas waste LLM context and confuse callers.
- **Recommended Corrective Action:** Deprecate/remove `cemp_model_preview`/`cemp_model_apply` aliases (or alias deterministically only during transition) and converge `rfem-python` under `cemp-python-runtime` supervisor with explicit `allow_vendor_runtime: true` profile.
- **Target Hardening Phase:** `H2`, `H5`
- **Acceptance Criterion:** Zero duplicate RFEM MCP tool definitions remain in `ListTools`; RFEM worker runs with `cemp-python-runtime` sanitized environment & bounded stdio supervisor while passing `test_worker.py` (91/91+) and M6.8 regressions.

---

### Finding ID: `SAP-001`
- **Severity:** `MEDIUM`
- **Category:** `Capability`
- **Affected Files / Components:** `apps/cemp-mcp/src/tools.rs:519`, `crates/cemp-structural/`, `ROADMAP.md:1215-1237`
- **Evidence / Observation:** Zero CSI SAP2000 worker, protocol, or MCP tools exist beyond placeholder enums (`AdapterTarget::Sap2000`, `ArtifactType::ModelSdb`) and `C:\Program Files\Computers and Structures` path check. Live execution on this workstation is **`BLOCKED`** (SAP2000 not installed).
- **Root Cause:** Scheduled for M9 after M8.
- **Engineering / Operational Risk:** Workflows needing dual-solver cross-checks (RFEM 6 vs SAP2000) or `.sdb` ingestion have no implementation path.
- **Recommended Corrective Action:** Define SAP2000 worker contract (`Cemp.Sap2000.Worker` `.NET` COM bridge recommended over `SAP2000v1.dll`, or typed `comtypes` worker) over `cemp.worker.ipc` v1.0 reusing `cemp-structural` + `sap2000_extensions`, with offline mock/protocol CI tests and fail-closed `BLOCKED` live probe when SAP2000 is absent. Reject `Skills_SAP`-style arbitrary LLM Python execution.
- **Target Hardening Phase:** `H6` (Offline contract & mock/protocol adapter; live execution marked `BLOCKED` until host SAP2000 installation)
- **Acceptance Criterion:** Offline `SAP2000` worker contract, unit-locked DTOs, mock readback/analysis tests pass across 3-OS CI; Windows host probe honestly reports `BLOCKED (not installed)` until SAP2000 is licensed locally.

---

### Finding ID: `P6-001`
- **Severity:** `MEDIUM`
- **Category:** `Verification`
- **Affected Files / Components:** `crates/cemp-primavera/src/export_profile.rs:259-272`, `docs/milestones/primavera-p6-interoperability-final-acceptance-m7.8.md:41-50`
- **Evidence / Observation:** Live Oracle Primavera P6 GUI/database import and P6-originated re-export round-trip (`PM.exe` `25.12.0.54843` present locally) plus official Oracle `p6apibo.xsd` schema validation remain **`UNVERIFIED`**; XER checksum stays `NotGeneratedUnverified`; export excludes per-link lag calendars, cost account hierarchies, baselines/scenarios, UDFs, and Activity Codes; non-UTF-8 Windows-1252/1254 Turkish `.xer` files fail under default `XerEncoding::Auto`.
- **Root Cause:** P6 Professional lacks an unattended local DB-free API, and Oracle PMXML `.xsd` is copyrighted/unbundled.
- **Engineering / Operational Risk:** Synthetic exports cannot yet certify `ExportArtifactCertification::ImportReady`; Turkish P6 schedules require explicit encoding flags; cost accounts, baselines, and activity codes are dropped on export.
- **Recommended Corrective Action:** Add UDF/Activity-Code/Baseline/CostAccount mapping cleanly where expressible, provide deterministic CP1252/CP1254 fallback detection warning mode (explicitly flagged in provenance), add `cemp-project` manifest registration in `export_primavera_file`, and establish a documented operator-assisted P6 25.12 GUI import verification checklist.
- **Target Hardening Phase:** `H6`
- **Acceptance Criterion:** `cemp_schedule_primavera_export` registers `.xer`/`.pmxml` in `ArtifactManifest`; activity codes/UDFs/cost accounts round-trip in `cemp-primavera` tests; operator P6 25.12 import verification protocol documented cleanly.

---

### Finding ID: `P6-002`
- **Severity:** `HIGH`
- **Category:** `Capability`
- **Affected Files / Components:** `crates/cemp-schedule/src/extraction.rs`, `workers/python-runtime/`, `apps/cemp-mcp/src/lib.rs`
- **Evidence / Observation:** `crates/cemp-schedule/src/extraction.rs` implements the `cemp.schedule.extraction_batch.v1` contract and M7.4 `HumanReviewRecord` gate, **but zero PDF parsing / table extraction worker or MCP tool exists** to extract candidate activities, durations, dates, costs, and `EvidenceReference` citations from PDF specifications/Gantt charts into `ExtractionBatch`.
- **Root Cause:** M7.4 scoped only the Rust schema and verification boundary, assuming an external LLM/tool supplies `ExtractionBatch` JSON.
- **Engineering / Operational Risk:** Users cannot run an automated PDF-to-Schedule pipeline inside CEMP without external ad-hoc scripts lacking bounding-box/page provenance.
- **Recommended Corrective Action:** Implement a deterministic `cemp.pdf.extract_schedule_candidates.v1` M8 Python worker capability (`pypdf`/`pdfplumber` or `pymupdf` in an optional `[pdf]` group) emitting provenance-anchored `ExtractionBatch` candidates routed strictly through `HumanReviewRecord` before CPM/P6 export.
- **Target Hardening Phase:** `H6`
- **Acceptance Criterion:** Golden engineering PDF table/schedule fixtures parse deterministically into `ExtractionBatch` with page/line `EvidenceReference` entries, automatically forcing `HumanReviewRequired` before `export_primavera_file`.

---

### Finding ID: `MCP-002`
- **Severity:** `MEDIUM`
- **Category:** `Scalability`
- **Affected Files / Components:** `apps/cemp-mcp/src/lib.rs`, `apps/cemp-mcp/src/stdio_transport.rs`
- **Evidence / Observation:** Currently 39 flat tool schemas are registered unconditionally at startup in `ListTools`. Expanding across AutoCAD, Excel, RFEM 6, SAP2000, Primavera, and M8 Scientific workers to 200+ flat discrete tools would overwhelm LLM context windows and degrade tool selection accuracy.
- **Root Cause:** Early milestone growth added 1 MCP tool per operation without capability search or action consolidation.
- **Engineering / Operational Risk:** Context bloat, slow handshake payloads, and frequent LLM tool-routing errors when full multi-application workflows (such as DASK) load in Antigravity.
- **Recommended Corrective Action:** Implement Consolidated Action-Parameterized Schemas (~75–95 top-level tools) plus `CEMP_MCP_PROFILES` selective exposure and dynamic discovery tools (`cemp_capabilities_search`, `cemp_capability_describe`) with MCP `list_changed` notifications.
- **Target Hardening Phase:** `H7`
- **Acceptance Criterion:** Full platform capability catalog (>240 operations) stays under compact active token budget via discovery + profile filtering without losing schema strictness (`#[serde(deny_unknown_fields)]`).

---

### Finding ID: `DASK-001`
- **Severity:** `HIGH`
- **Category:** `Runtime`
- **Affected Files / Components:** `C:\Users\Berkay\.gemini\config\mcp_config.json:1-13`, `C:\Users\Berkay\.gemini\antigravity\mcp_config.json` (0 bytes)
- **Evidence / Observation:** Active Antigravity configuration (`C:\Users\Berkay\.gemini\config\mcp_config.json`) launches `"command": "...\\target\\m6.6-release\\release\\cemp-mcp.exe"` (built `2026-11-13`) with `--workspace "C:\Users\Berkay\Desktop\dask yarışma"`, exposing only 28 legacy M6.6 MCP tools and omitting M6.7/M6.8/M7/M8 binaries (`target\release\cemp-mcp.exe`).
- **Root Cause:** Local Antigravity MCP config was pinned to a milestone-specific `target\m6.6-release` path during M6.6 and not updated after M7/M8.
- **Engineering / Operational Risk:** Opening DASK in Antigravity runs stale tool schemas lacking M6.8 provenance protections, M7 scheduling/Primavera tools, M8 Python scientific tools, and any `H1`+ security fixes.
- **Recommended Corrective Action:** Document a stable installed binary/release path (outside volatile milestone folders) and update/verify Antigravity's `mcp_config.json` cleanly once hardened `H1+` binaries pass CI & local validation.
- **Target Hardening Phase:** `H1` (Docs + release packaging path), `H8` (Verified DASK MCP config cutover)
- **Acceptance Criterion:** Fresh Antigravity MCP session launched against DASK loads current release binary (`ListTools` exposes full current toolset with healthy `cemp_system_info`).

---

### Finding ID: `DASK-002`
- **Severity:** `CRITICAL`
- **Category:** `Scalability`
- **Affected Files / Components:** `crates/cemp-adapter-api/src/protocol.rs:22-25`, `apps/cemp-mcp/src/workers/autocad.rs:315, 961`, `apps/cemp-mcp/src/workers/rfem.rs:2583`, `crates/cemp-python-runtime/src/protocol.rs:91`, `apps/cemp-mcp/src/stdio_transport.rs:14`
- **Evidence / Observation:** Every worker runtime sets `max_frame_bytes: DEFAULT_MAX_IPC_FRAME_BYTES` (`1,048,576` B = `1 MiB`), and AutoCAD sets `MAX_BATCH_OPERATIONS = 1000`. Real DASK R04 artifacts measure: `Orgu_Avlu_R04_Model.json` = `3,309,513` B (`2,758` nodes, `1,139` parts, `2,258` joints), and `Pafta.dxf` = `3,899,316` B (`37,209` `LINE` + `1,623` `TEXT` + `543` `CIRCLE` entities across `1,161` layers).
- **Root Cause:** Conservative 1 MiB NDJSON worker line caps and 1,000-entity AutoCAD batch limits were sized for M4–M6 synthetic scratch frames (`4`–`20` nodes).
- **Engineering / Operational Risk:** Full-scale DASK inspection, RFEM model upload/result extraction, or AutoCAD drawing queries truncate/fail immediately with `IPC frame size ... exceeds maximum allowed 1048576 bytes` or `ERR_EXCESSIVE_OPERATIONS`.
- **Recommended Corrective Action:** Move large bulk payloads/results onto **workspace-contained artifact/scratch file references** (passing SHA-256 verified file paths instead of multi-MB inline NDJSON lines), support paginated/filtered inspection (`limit`/`offset`/layer/bounding-box filters), configure `max_frame_bytes` up to `MAX_ALLOWED_IPC_FRAME_BYTES` (`16 MiB`) with explicit justification, and chunk bounded CAD transactions cleanly.
- **Target Hardening Phase:** `H2` (Shared file-ref / chunked IPC protocol), `H3` (AutoCAD paginated inspect & chunked batching), `H5` (RFEM file-ref plan/results transport)
- **Acceptance Criterion:** Read-only inspection of DASK `Pafta.dxf` (`39,375` entities) and `Orgu_Avlu_R04_Model.json` -> `ExtendedStructuralModel` (`2,758` nodes, `116` surfaces) succeed without IPC frame overflow or OOM.

---

### Finding ID: `DASK-003`
- **Severity:** `CRITICAL`
- **Category:** `Integration`
- **Affected Files / Components:** `apps/cemp-mcp/Cargo.toml`, `apps/cemp-mcp/src/workers/rfem.rs:818, 850, 2364-2489`, `apps/cemp-mcp/src/workflows/rfem.rs`, `crates/cemp-dask/src/`
- **Evidence / Observation:** Even though `crates/cemp-dask` implements M6.7.5 conversion to `ExtendedStructuralModel` and `workers/rfem-python` implements M6.7.4 orthotropic/surface creation + `rfem.dynamic_results.extract`, **`apps/cemp-mcp` has ZERO `cemp-dask` tools, `RfemModelPreviewParams`/`RfemModelApplyParams` accept ONLY 1D `StructuralModel`, and `rfem_capabilities()` omits `rfem.dynamic_results.extract`.**
- **Root Cause:** M6.7.4 (Python worker) and M6.7.5–M6.7.6 (`cemp-dask` + `cemp_structural_verify`) bypassed updating `apps/cemp-mcp/src/workers/rfem.rs` / `workflows/rfem.rs` MCP wrappers.
- **Engineering / Operational Risk:** An MCP client opening DASK cannot run DASK -> ExtendedStructuralModel -> RFEM 6 -> Static/Dynamic Extraction -> `cemp_structural_verify` inside CEMP at all without writing custom Rust binaries.
- **Recommended Corrective Action:** Upgrade MCP RFEM preview/apply contracts to accept either `StructuralModel` or `ExtendedStructuralModel` (behind explicit compatibility/add-on checks and file-ref IPC), register `rfem.dynamic_results.extract` + `cemp_rfem_dynamic_results_extract`, and expose DASK conversion/provenance MCP workflows.
- **Target Hardening Phase:** `H5` (RFEM Extended/Dynamic MCP wiring), `H8` (DASK End-to-End MCP orchestration)
- **Acceptance Criterion:** Full calibrated synthetic DASK 1.3/1.4 model executes through MCP tools (`convert` -> `rfem_model_preview/apply` -> `analysis_run` -> `results_extract` + `dynamic_results_extract` -> `structural_verify`) without dropping panels, orthotropic properties, or dynamic cases.

---

### Finding ID: `DASK-004`
- **Severity:** `HIGH`
- **Category:** `Capability`
- **Affected Files / Components:** `crates/cemp-excel/src/preservation.rs`, `crates/cemp-excel/src/lib.rs`, `DASK: 03_Denemeler/10_Orgu_Avlu/R04/Orgu_Avlu_R04.xlsx`
- **Evidence / Observation:** `Orgu_Avlu_R04.xlsx` (`1,057,179` B) has 27 sheets (`Ozet`, `Parcalar`, `Kat_00..Kat_19`, `Cati`, etc.), 21 embedded PNG floor drawings (`xl/drawings/*`, `xl/media/*`), custom `numFmt` (`200`, `201`), 6 custom fonts, and zero `__cemp_metadata` rows. Both `assess_workbook_preservation` and `table_from_inspection` fail on it.
- **Root Cause:** `EXCEL-001` strict whitelist + artificial CEMP metadata table layout.
- **Engineering / Operational Risk:** CEMP cannot update quantities, measured weights, or cut lists in existing DASK Excel schedules without wiping drawings and styles.
- **Recommended Corrective Action:** Use `H4`'s `openpyxl` preservation-patch worker + flexible named/tabular sheet mapping so DASK's `Ozet`/`Parcalar`/`Kalan_Stok` sheets update cleanly while keeping all 21 embedded PNG drawings intact.
- **Target Hardening Phase:** `H4`, `H8`
- **Acceptance Criterion:** Read & patch test against a scratch copy of `Orgu_Avlu_R04.xlsx` preserves all 27 sheets and 21 embedded `xl/drawings` parts with zero visual/structural corruption.

---

### Finding ID: `DASK-005`
- **Severity:** `HIGH`
- **Category:** `Engineering`
- **Affected Files / Components:** `crates/cemp-dask/src/validation.rs`, `crates/cemp-dask/src/extended_mapping.rs`, `DASK: DASK_2026_Maket_Malzeme_Envanteri.md`, `DASK: engineering-1.4.schema.json`
- **Evidence / Observation:** Real `Orgu_Avlu_R04_Model.json` uses `estimated` balsa ranges (`4.3–6.5 g/rod`, `36–54 g/sheet`), lacks experimental joint stiffnesses and lab coupon tests, and sits alongside `engineering-1.4.schema.json` (`designRelations` / `analysisSegments`). CEMP rightly blocks Level 7 `EngineeringChecked` promotion, yet lacks MCP tools to ingest measured lab weighing/coupon CSVs, check DASK 2026 geometric/mass rules (`<= 1,000` g net cap, `25` mm base margin, `80` mm spacing, `Ø60` mm disk, `wallAssemblies` splice status), or semantically audit `1.4.0` `designRelations`.
- **Root Cause:** `cemp-dask` was implemented only through M6.7.6 library tests.
- **Engineering / Operational Risk:** Engineers lack an auditable MCP workflow to transition DASK models cleanly from `estimated` -> `measured` provenance and validate competition rules before physical fabrication.
- **Recommended Corrective Action:** Expose `cemp_dask_*` MCP tools for validation, stock/mass budget reconciliation (preserving `estimated` vs `measured` separation), `1.4.0` `designRelations` checks, and `DaskCrossArtifactProvenanceBundle` verification.
- **Target Hardening Phase:** `H8`
- **Acceptance Criterion:** MCP tools load R04 read-only, compute mass envelopes accurately without fabricating `measured` provenance, and enforce fail-closed KYH/lab-gate readiness checks.

---

### Finding ID: `DASK-006`
- **Severity:** `MEDIUM`
- **Category:** `Capability`
- **Affected Files / Components:** `crates/cemp-schedule/`, `workers/python-runtime/`, `DASK: AUDIT_AND_ROADMAP_PROPOSAL.md:26`
- **Evidence / Observation:** DASK highlights two competition engineering gaps: (1) full-building 1,139-part workshop assembly sequencing (`P0` missing in DASK) and (2) KYH1/KYH2/KYH3 dynamic response spectrum, roof relative displacement & absolute floor acceleration prediction (`rfem-6-capability-matrix.md:121-125`), and material/stiffness calibration. Neither has an M7-to-DASK adapter or registered M8 scientific worker capability.
- **Root Cause:** M7 and M8 delivered generic foundations rather than domain-specific engineering workflows.
- **Engineering / Operational Risk:** Engineers must stitch Excel cut lists, assembly ordering, and dynamic seismic post-processing manually outside CEMP.
- **Recommended Corrective Action:** Add M8 scientific capabilities (KYH response spectrum/FFT/drift-acceleration extractor, balsa coupon statistics, constrained parameter sweep) and a DASK-to-`ScheduleModel` assembly-sequence generator feeding deterministic M7 CPM/P6 tools in `H8`.
- **Target Hardening Phase:** `H8`
- **Acceptance Criterion:** Deterministic M8 KYH response post-processor and 1,139-part assembly CPM schedule pass regression suites with typed SI units and SHA-256 provenance.

---

## 10. Hardening Roadmap (`H1` .. `H8`)

### Phase ID: `H1`
- **Title:** Core Security, Trust Boundaries, Manifest Locking, Persistent Runtime & Host Discovery
- **Objective:** Close all critical/high security, process-management, lock-corruption, and host-discovery defects before expanding application features.
- **Problems Addressed:** `SEC-001`, `SEC-002`, `SEC-003`, `CORE-002` (ephemeral runtime part), `PY-001`, `PLAT-001`, `CORE-003`, `ACAD-002` (docs/discovery part), `DASK-001` (document stable binary path)
- **Scope & Architectural / Code Changes:**
  1. Fix `locate_trusted_worker_root` & `resolve_default_python_config` in `apps/cemp-mcp/src/workflows/python_runtime.rs`: prioritize binary-adjacent/explicit host env config, reject untrusted workspace `workers/` and `.venv/` auto-enrollment, add SHA-256 worker manifest verification.
  2. Build unified `ApprovalTokenService` (HMAC-SHA256 + TTL + persistent single-use nonce ledger + dev/release key enforcement) across Excel, DXF-quantity, AutoCAD (`PreviewTokenHelper` synced), and RFEM.
  3. Centralize atomic temp+fsync+backup+replace + OS advisory file locks (`LockFileEx` / `flock`, removing leak-prone `create_new` POSIX lockfiles) on `cemp-project` (`Project::save_to_file`, `ArtifactManifest`, `.cemp/*` ledgers).
  4. Hold a shared persistent `WorkerRuntime` + `PythonWorkerManager` on `CempServer` (`apps/cemp-mcp/src/lib.rs`) instead of per-call `WorkerRuntime::new`.
  5. Bind worker child trees with Windows Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) and POSIX `setpgid`/`killpg`.
  6. Make `cemp_system_info` drive-agnostic (Windows registry / all fixed drives / `PATH` lookup) reporting AutoCAD 2027, RFEM 6.16, Excel Office 16, Primavera P6 25.12, M8 Python, and explicit `BLOCKED` SAP2000 honestly.
  7. Synchronize `ROADMAP.md` (`M4–M8` completed/partial states, AutoCAD 2027 baseline).
- **Prerequisites:** Baseline `ece0f604739c4b442678f0ff7cf6c4a21be62286`
- **Files / Components Expected to Change:** `apps/cemp-mcp/src/{lib.rs,tools.rs,workers/*.rs,workflows/*.rs}`, `crates/cemp-project/src/{lib.rs,manifest.rs}`, `crates/cemp-python-runtime/src/{discovery.rs,manager.rs}`, `workers/autocad-dotnet/src/Cemp.AutoCad.Core/Mutation/PreviewTokenHelper.cs`, `ROADMAP.md`
- **Verification Gates:** Full 5 Rust gates (`fmt`, `check`, `clippy -D warnings`, `test --all-targets`, `test --release`), adversarial workspace RCE test, HMAC replay/tamper tests across Excel/DXF/AutoCAD/RFEM, parallel `manifest.json` contention stress test, Windows Job Object orphan-reap test, `cemp_system_info` multi-drive detection check, `dotnet test`, `git diff --check`.
- **Acceptance Criteria:** Zero untrusted workspace Python execution; single unified HMAC+nonce approval ledger; race-free `manifest.json`/`cemp_project.json` writes; `cemp_system_info` accurately detects `D:\Autocad\AutoCAD 2027` and `D:\Dlubal\RFEM 6.16`.
- **Explicit Out-of-Scope Items:** Expanding CAD/Excel/RFEM engineering feature coverage; refactoring `cemp-units` / `cemp-dask`.
- **External Dependencies / Blockers:** None (all local & 3-OS CI verifiable).

---

### Phase ID: `H2`
- **Status:** `Completed` (2026-11-15 — see [H2 Acceptance Record](docs/milestones/canonical-core-units-ipc-worker-convergence-acceptance-h2.md))
- **Title:** Canonical Core Unification, Units Parity, Large-Payload IPC Transport & Worker Convergence
- **Objective:** Eliminate domain/runtime duplication, close unit/precision holes, and unlock multi-megabyte model/drawing transfer over bounded stdio IPC.
- **Problems Addressed:** `CORE-001`, `CORE-004`, `UNIT-001`, `UNIT-002`, `UNIT-003`, `CORE-002` (M4 vs M8 supervisor unification), `RFEM-003` (runtime convergence), `DASK-002` (shared file-ref IPC infrastructure)
- **Scope & Architectural / Code Changes:**
  1. Expand `EngineeringUnit` (`crates/cemp-units`) cleanly for Stress/Pressure, Second Moment of Area, Temperature, Thermal Coefficient, Stiffness (`N/m`, `N·m/rad`), Dimensionless Ratio (`%`, `rad/rad`), and Linear System compound triple checking (`A * x = b` in `cemp-python-runtime/src/scientific.rs`).
  2. Replace raw `f64` structural fields (`rotation_angle_rad`, `poisson_ratio`, `thermal_expansion_coefficient`, spring stiffnesses, load/weight factors in `cemp-structural`) with typed units/bounded newtypes cleanly via backward-compatible serde wrappers.
  3. Extract reusable `ArtifactType` variants (`ModelRf6`, `DrawingDwg`, `ScheduleXer`, `SchedulePmxml`, `AnalysisResultJson`, `ScientificResultJson`), generalize `AnalysisProvenanceRecord` (`solver_name`, `solver_version`, `api_version`), and elevate generic cross-artifact ID-map & provenance-chain graph abstractions out of `cemp-dask` into `cemp-project` (`CORE-001`).
  4. Add workspace-contained SHA-256 **Artifact-File Reference Transport** + chunked framing rules to `cemp.worker.ipc` v1.1 (`cemp-adapter-api`, backward compatible with v1.0) so workers read/write >1 MiB models/results via verified temp/workspace files instead of overflowing 1 MiB NDJSON lines.
  5. Converge M4 (`workers/process.rs`) and M8 (`cemp-python-runtime/src/manager.rs`) supervision contracts (placing `workers/rfem-python` under M8 `allow_vendor_runtime: true` security controls).
- **Prerequisites:** `H1`
- **Files / Components Expected to Change:** `crates/cemp-units/`, `crates/cemp-structural/`, `crates/cemp-project/`, `crates/cemp-adapter-api/`, `crates/cemp-python-runtime/`, `crates/cemp-dask/`, `apps/cemp-mcp/src/workers/`
- **Verification Gates:** Rust 5 gates (including `compile_fail` dimensional doctests + linear-solver unit rejection tests), v1.0/v1.1 IPC backward-compatibility tests, 5+ MB file-ref IPC transfer test, `workers/rfem-python` 91+ regression suite.
- **Acceptance Criteria:** Zero unitless physical structural parameters; `cemp.scientific.linear_system.solve.v1` rejects incompatible unit triples; `rfem-python` executes inside M8 sandboxed process boundary; multi-MB models transfer cleanly without hitting 1 MiB pipe errors.
- **Explicit Out-of-Scope Items:** New AutoCAD entity types, Excel `openpyxl` patching, or live RFEM solver expansion.
- **External Dependencies / Blockers:** None.

---

### Phase ID: `H3`
- **Status:** `Completed` (2026-11-16 — see [H3 Acceptance Record](docs/milestones/autocad-dxf-scalability-acceptance-h3.md); live AutoCAD 2027 verified via `accoreconsole.exe` `v26.0.0.0`)
- **Title:** AutoCAD 2027 & Headless DXF Drafting Expansion + Large Drawing Scalability
- **Objective:** Upgrade live AutoCAD (`Cemp.AutoCad.Plugin`) and headless `cemp-dxf` from 4 2D primitives to real structural/competition CAD capability with scalable query/batch performance.
- **Problems Addressed:** `ACAD-001`, `ACAD-002` (live IPC verification), `DASK-002` (CAD 37K+ entity inspect/batch chunking)
- **Scope & Architectural / Code Changes:**
  1. Add paginated & filtered read-only inspection (`layer`, `entity_types`, `bbox`, `limit`/`offset`, handle lookup) across both `AutoCadInspector` and `crates/cemp-dxf`, handling `Pafta.dxf` (`39K+` entities, `1,161` layers, `1,623` `TEXT`s) smoothly.
  2. Support Blocks/Inserts (`BlockTableRecord`, `BlockReference`, Attributes), `TEXT`/`MTEXT`, `DIMENSION` (linear/aligned/angular/radial), `HATCH`, `SPLINE`/`ELLIPSE`, `3DFACE`/`3DPOLY`, and layer visual properties (`Color`, `Linetype`, `Lineweight`, `Frozen`, `Locked`, `Off`).
  3. Expand transactional mutations (`Move`, `Copy`, `Rotate`, `Scale`, `Mirror`, `Offset`, `Erase`, `SetProperties`, block insert, text/dim creation) with chunked transaction splitting (`>1000` ops) and strict readback verification.
  4. Add workspace-contained Document & Sheet lifecycle (`Open`, atomic backup + `Save`/`SaveAs`, PaperSpace `Layout`/`Viewport`, `PLOT`/PDF export, `PURGE`/`AUDIT`, `XREF` read), replacing manual `CEMP_AUTOCAD_WAIT_REQUESTS` blocking with responsive dispatcher wakeups.
- **Prerequisites:** `H1`, `H2`
- **Files / Components Expected to Change:** `workers/autocad-dotnet/src/**`, `crates/cemp-dxf/src/**`, `crates/cemp-geometry/src/**`, `apps/cemp-mcp/src/workers/autocad.rs`, `apps/cemp-mcp/src/workflows/autocad.rs`
- **Verification Gates:** `.NET 10.0` `Cemp.AutoCad.Tests` expanded suite, Rust DXF tests on read-only copy of DASK `Pafta.dxf` geometry pattern, opt-in live AutoCAD 2027 (`R26.0`) runtime integration harness cleanly executed against scratch DWG copy.
- **Acceptance Criteria:** `Pafta.dxf`-scale drawings inspect losslessly (including `TEXT` and layers); blocks/text/dims/transforms/PDF-plot pass preview+HMAC+readback in both `.NET` simulated tests and live AutoCAD 2027 smoke test.
- **Explicit Out-of-Scope Items:** Mechanical GD&T or chemical P&ID (`U-C4N` non-civil modules).
- **External Dependencies / Blockers:** Live AutoCAD 2027 runtime verification requires operator launching `acad.exe` (simulated .NET + headless DXF fully verified offline).

---

### Phase ID: `H4`
- **Title:** Microsoft Excel Preservation Patching, Formula Inspection & Office COM Recalculation Bridge
- **Objective:** Enable CEMP to inspect, verify, and safely update real styled multi-sheet engineering workbooks (including drawings, charts, formulas, and custom formats) without destroying user content.
- **Problems Addressed:** `EXCEL-001`, `DASK-004`
- **Scope & Architectural / Code Changes:**
  1. Refactor `crates/cemp-excel` preservation modes cleanly into `StrictCanonical` (M3 scratch format) vs `NonDestructivePatch` (allows unmanaged sheets, embedded PNG drawings, custom styles, formulas via verified diffing).
  2. Add registered M8 Python capability `cemp.excel.inspect_and_patch.v1` using pinned `openpyxl` (no arbitrary macros/eval) to inspect formula expressions (`data_only=False`), cached values (`data_only=True`), merged ranges, styles, and apply cell/range/table patches while preserving charts, images, and untouched sheets verbatim.
  3. Add opt-in Windows Excel COM worker capability (`cemp.excel.com_recalculate_export.v1` using local Office 16 `EXCEL.EXE` in headless/isolated session behind `cemp.worker.ipc`) for genuine Excel formula recalculation and PDF export when explicitly requested and approved.
  4. Support flexible external table header matching (optional `__cemp_metadata`, explicit unit columns).
- **Prerequisites:** `H1`, `H2`
- **Files / Components Expected to Change:** `crates/cemp-excel/src/**`, `workers/python-runtime/` (new `excel.py` + `pyproject.toml` `[excel]` group), `crates/cemp-python-runtime/src/registry.rs`, `apps/cemp-mcp/src/tools.rs`, `apps/cemp-mcp/src/workflows/`
- **Verification Gates:** Round-trip preservation test on scratch copy of real multi-sheet workbook with 20+ embedded PNG drawings + custom `numFmt`/fonts (verifying 0 lost drawings/styles/formulas), formula mismatch tests, cross-platform CI (`openpyxl` offline) + opt-in Windows COM recalc smoke check.
- **Acceptance Criteria:** Scratch copy of `Orgu_Avlu_R04.xlsx`-equivalent complex workbook updates cleanly on targeted sheet while retaining all 27 sheets, 21 drawings, styles, and formulas.
- **Status:** **IMPLEMENTED & VERIFIED** (27-sheet/21-drawing/chart/style/formula preservation tests passed offline; live Windows Office 16 `EXCEL.EXE` COM `CalculateFullRebuild` + `%PDF-1.7` smoke check passed; acceptance record: `docs/milestones/excel-preservation-patch-com-acceptance-h4.md`).
- **Explicit Out-of-Scope Items:** VBA macro authoring or executing untrusted `.xlsm` macros.
- **External Dependencies / Blockers:** Excel COM recalculation check requires Windows + Microsoft Office (`EXCEL.EXE` present on host); `openpyxl` engine runs across all 3 OSes.

---

### Phase ID: `H5`
- **Title:** RFEM 6 Complete Extended & Dynamic Integration, Model Expansion & Live Verification
- **Objective:** Close the broken link between `workers/rfem-python`, `cemp-dask`, and `apps/cemp-mcp`; expand RFEM capabilities (loads, 2nd-order, exports); and verify live Modal/Time-History behavior against `RFEM6.exe`.
- **Problems Addressed:** `RFEM-001`, `RFEM-002`, `RFEM-003` (MCP aliases removal), `DASK-003` (RFEM MCP part)
- **Scope & Architectural / Code Changes:**
  1. Upgrade `RfemModelPreviewParams` / `RfemModelApplyParams` / `workflows/rfem.rs` to accept typed `ExtendedStructuralModel` (auto-delegating pure 1D vs extended+dynamic validation cleanly) via `H2` file-ref IPC so full-size models bypass 1 MiB limits.
  2. Register `rfem.dynamic_results.extract` in `apps/cemp-mcp/src/workers/rfem.rs` and expose `cemp_rfem_dynamic_results_extract` MCP tool returning mode shapes, modal mass ratios, and peak time-history nodal displacements/accelerations.
  3. Upgrade `RfemClient.inspect_model` (`workers/rfem-python/client.py:2217`) to inspect all 25 entity categories (adding orthotropic materials, thicknesses, surfaces, openings, line supports, semi-rigid joints, masses, damping, modal, accelerograms, time-history cases).
  4. Implement `SurfaceLoad`, `LineLoad`, `TemperatureLoad`, `SecondOrder`/P-Delta analysis settings, buckling settings, surface result normalization (`m_x`, `m_y`, `n_x`), and native RFEM `export_to` (`DXF`/`IFC`/`Excel`) + `export_printout_report_to` behind preview/approval gates.
  5. Deprecate/remove redundant `cemp_model_preview`/`cemp_model_apply` aliases cleanly and replace hardcoded `"M6.3"` strings (`client.py:2965`).
- **Prerequisites:** `H1`, `H2`
- **Files / Components Expected to Change:** `workers/rfem-python/{client.py,cemp_rfem_worker.py}`, `apps/cemp-mcp/src/workers/rfem.rs`, `apps/cemp-mcp/src/workflows/rfem.rs`, `apps/cemp-mcp/src/lib.rs`, `crates/cemp-structural/src/`
- **Verification Gates:** Offline Python `test_worker.py` expanded suite (`2D` inspect round-trip, surface loads, dynamic extraction, native export mocks), Rust `cemp-mcp` integration tests for `ExtendedStructuralModel` RFEM flow, AND opt-in **live RFEM 6.16** benchmark suite (`scripts/verify_h5_live_extended_and_dynamic.py`) testing synthetic plate+frame model, surface loads, modal frequencies, and dynamic add-on availability honestly (`COMPLETED` vs `ERR_DYNAMIC_ADDON_UNAVAILABLE`).
- **Acceptance Criteria:** `ExtendedStructuralModel` + dynamic cases flow seamlessly from MCP to `rfem-python` and back to `cemp_structural_verify`; live `RFEM6.exe` status verified cleanly without fabricated results.
- **Status:** **IMPLEMENTED & OFFLINE-VERIFIED (LIVE RFEM 6.16 PROCESS STOPPED DURING SESSION)** — All typed unit/structural/worker/MCP/export features verified offline (`97` Python tests, `55` `rfem_worker_test` + `3` `stdio_handshake_test` + full workspace debug/release suites + `verify_h5_live_extended_and_dynamic.py --mock`). Live `verify_h5_live_extended_and_dynamic.py` confirmed host install `6.16.6.370`, `dlubal.api 2.16.6.370`, and `DLUBAL_API_KEY` present, failing closed at preflight `PROCESS_NOT_RUNNING` because `RFEM6.exe` was stopped; live dynamic/surface solve against running `RFEM6.exe` remains opt-in (`docs/milestones/rfem-extended-dynamic-live-acceptance-h5.md`).
- **Explicit Out-of-Scope Items:** Fabricating dynamic license availability if host license restricts dynamic solver.
- **External Dependencies / Blockers:** Live dynamic/surface RFEM execution requires user running `D:\Dlubal\RFEM 6.16\bin\RFEM6.exe` with licensed Modal/Time-History add-ons.

---

### Phase ID: `H6`
- **Title:** Primavera P6 Completeness, PDF-to-Schedule Worker & SAP2000 Offline Contract Adapter
- **Objective:** Complete end-to-end PDF-to-Schedule ingestion, harden P6 XER/PMXML manifest/feature fidelity, normalize `cemp_schedule_*` naming, and establish the typed CSI SAP2000 M9 adapter contract (offline-tested, live-blocked cleanly).
- **Problems Addressed:** `MCP-001`, `P6-001`, `P6-002`, `SAP-001`
- **Scope & Architectural / Code Changes:**
  1. Rename scheduling MCP tools to `cemp_schedule_*` namespace (`MCP-001`), auto-register exported `.xer`/`.pmxml` into `cemp_project::ArtifactManifest`, add optional CP1252/CP1254 heuristic warning mode, and expand XER/PMXML export for Activity Codes (`ACTVTYPE`/`TASKACTV`), UDFs, Cost Accounts, and Baselines cleanly.
  2. Implement M8 Python worker capability `cemp.pdf.extract_schedule_candidates.v1` (`pypdf`/`pdfplumber` optional `[pdf]` group) extracting PDF schedule/BOQ tables with bounding-box/page `EvidenceReference` into `ExtractionBatch` routed strictly through M7.4 `HumanReviewRecord` before export.
  3. Define CSI SAP2000 worker contract (`Cemp.Sap2000.Worker` `.NET` COM bridge recommended + typed `cemp.sap2000.*` IPC capabilities mapped to `cemp-structural` + `sap2000_extensions`), unit-locking COM initialization and providing full offline mock protocol tests while reporting `BLOCKED (SAP2000 not installed)` on probe.
- **Prerequisites:** `H1`, `H2`
- **Files / Components Expected to Change:** `crates/cemp-primavera/`, `crates/cemp-schedule/`, `crates/cemp-structural/`, `crates/cemp-python-runtime/`, `workers/python-runtime/`, `workers/sap2000-dotnet/` *(new)*, `apps/cemp-mcp/`
- **Verification Gates:** Rust 5 gates + golden PDF extraction regression fixtures + Turkish P6 `.xer` regression tests + `.NET` SAP2000 mock IPC suite + documented operator Primavera P6 25.12 GUI import verification protocol.
- **Acceptance Criteria:** PDF schedule parses deterministically to `ExtractionBatch` forcing M7.4 human review before P6 export; `cemp_schedule_*` tools register artifacts in manifest; SAP2000 offline contract passes 3-OS CI cleanly while live execution truthfully states `BLOCKED`.
- **Status:** **IMPLEMENTED & VERIFIED** (`H6.1` `4ec2ba5`, `H6.2` `7a3825e`, `H6.3` `6a9ea78`, `H6.4` `ba8d1b2`, `H6.5` `2f9f03d`, plus P6 25.12 XER export compatibility fix `6351c06`; acceptance record: `docs/milestones/primavera-pdf-sap2000-acceptance-h6.md`). Executed before H4/H5 per owner authorization. Live Primavera P6 Professional 25 GUI import and `F9` CPM schedule calculation verified on `OFB-2026001` (`Start 05-Oct-26`, `Finish 17-Jun-27`). Live SAP2000 remains `BLOCKED (SAP2000 not installed)`.
- **Explicit Out-of-Scope Items:** Running live SAP2000 (`BLOCKED` — not installed) or live unattended P6 database injection (`UNVERIFIED` GUI boundary).
- **External Dependencies / Blockers:** Live SAP2000 tests **BLOCKED** until CSI SAP2000 installed; live P6 25.12 round-trip requires interactive operator GUI check; official Oracle `p6apibo.xsd` omitted unless licensed separately.

---

### Phase ID: `H7`
- **Title:** MCP Tool Catalog Consolidation, Profiles & Dynamic Discovery Architecture
- **Objective:** Prevent LLM context overload and routing degradation as CEMP expands across all engineering domains by implementing profile filtering and dynamic capability search/describe tools.
- **Problems Addressed:** `MCP-002`
- **Scope & Architectural / Code Changes:**
  1. Refactor flat single-action tools into clean consolidated action-parameterized schemas (~75–95 top-level schemas covering >240 operations) while keeping `#[serde(deny_unknown_fields)]` and strict typed DTO validation.
  2. Add `cemp_capabilities_search` and `cemp_capability_describe` (always-loaded discovery tools modeled cleanly after `U-C4N` search discovery without unsafe runtime code injection).
  3. Support `CEMP_MCP_PROFILES` (`core`, `cad`, `excel`, `rfem`, `sap2000`, `schedule`, `python`, `dask`) + MCP `notifications/tools/list_changed` profile switching so sessions load minimal active tool schemas.
- **Prerequisites:** `H3`, `H4`, `H5`, `H6` (or incrementally developed alongside domain phases)
- **Files / Components Expected to Change:** `apps/cemp-mcp/src/{lib.rs,tools.rs,stdio_transport.rs}`, `crates/cemp-adapter-api/`
- **Verification Gates:** Rust schema validation & MCP `ListTools` token/count budget checks across profiles, integration tests switching profiles & discovering operations via `cemp_capabilities_search`.
- **Acceptance Criteria:** Default MCP `ListTools` stays compact and well-routed across profiles while every engineering operation remains discoverable, documented, and strictly schema-validated.
- **Status:** **IMPLEMENTED & VERIFIED** (`cemp_adapter_api::catalog` shared contracts; `61` top-level strict MCP tools indexing `342` unique `OperationDescriptor` entries across `8` `McpProfile`s; `#[serde(deny_unknown_fields)]` across all MCP tool param/approval structs + typed `DxfMutationOp` JSON Schemas on `cemp_dxf_batch_preview`/`_apply`; `CEMP_MCP_PROFILES` & `--profiles` filtering reducing `core` `ListTools` schemas by `99%` [`5,359` bytes / ~`1,340` tokens vs `646,797` bytes / ~`161,700` tokens across all 61 tools]; `cemp_capabilities_search` & `cemp_capability_describe` dynamic discovery + live `notifications/tools/list_changed` verified over both async duplex `ClientHandler` and real subprocess stdio; full workspace Rust `fmt`/`check`/`clippy -D warnings`, `542` debug tests, and `547` `--release` tests/doc-tests passed in `target/release-verify`; acceptance record: `docs/milestones/mcp-catalog-profiles-discovery-acceptance-h7.md`).
- **Explicit Out-of-Scope Items:** Dynamic schema-less `call_tool(any_code)` bypasses.
- **External Dependencies / Blockers:** None.

---

### Phase ID: `H8`
- **Title:** DASK End-to-End Orchestration, Calibration/Mass/Assembly Workflows & Pre-Submission Readiness
- **Objective:** Connect `crates/cemp-dask`, `H3` CAD, `H4` Excel, `H5` RFEM 6, `H6` Schedule, and M8 Scientific workers into one auditable end-to-end competition workflow, then verify cleanly on an isolated scratch clone of DASK (preserving original competition files untouched).
- **Problems Addressed:** `CORE-001` (DASK integration), `DASK-001` (MCP config cutover guide), `DASK-003`, `DASK-004`, `DASK-005`, `DASK-006`
- **Scope & Architectural / Code Changes:**
  1. Expose `cemp_dask_*` MCP tools (`cemp_dask_inspect_and_validate`, `cemp_dask_convert_extended`, `cemp_dask_reconcile_mass_and_stock`, `cemp_dask_calibration_update`, `cemp_dask_assembly_schedule`, `cemp_dask_cross_artifact_verify`) handling `1.0.0–1.4.0` schemas (`designRelations` + `wallAssemblies` audit).
  2. Implement M8 `cemp-python-scientific` DASK workers: balsa coupon statistical characterization (`mean`, `std`, `measured` vs `estimated` provenance), KYH1/KYH2/KYH3 response-spectrum / peak roof drift & absolute floor acceleration extractor, and sensitivity sweep helper (strictly capped below `EngineeringChecked`).
  3. Implement DASK-to-`ScheduleModel` 1,139-part assembly sequence generator (story/tower/splice DAG dependencies -> M7 CPM + critical path + workshop cut-pack schedule).
  4. Provide stable CEMP installation launcher (`bin/cemp-mcp.exe`) and updated operator `mcp_config.json` recipe replacing stale `target\m6.6-release\release\cemp-mcp.exe`.
- **Prerequisites:** `H1`, `H2`, `H3`, `H4`, `H5`, `H6`, `H7`
- **Files / Components Expected to Change:** `crates/cemp-dask/src/**`, `crates/cemp-python-runtime/`, `workers/python-runtime/`, `apps/cemp-mcp/src/**`, `docs/dask-readiness-runbook.md`
- **Verification Gates:** Full 5 Rust gates + end-to-end **isolated scratch copy** test harness copying `Orgu_Avlu_R04_Model.json`, `Pafta.dxf`, and `Orgu_Avlu_R04.xlsx` to a temp workspace: verifies CAD read, Excel non-destructive patch, Extended RFEM preview/create (or mock/live gated), scientific KYH post-process, 1,139-part assembly CPM, cross-artifact provenance verification, and clean fail-closed block when lab measurements/live dynamic runs are absent — while asserting zero mutations to `C:\Users\Berkay\Desktop\dask yarışma`.
- **Acceptance Criteria:** End-to-end DASK Workflows A–E pass deterministically on isolated test clone; Level 7 `EngineeringChecked` promotes **only** when measured balsa/joint inputs + live RFEM static/dynamic runs + human sign-off are supplied.
- **Status:** **IMPLEMENTED & VERIFIED** (`2026-11-20` — `6` `cemp_dask_*` MCP tools bringing catalog to `67` tools / `355` ops under `McpProfile::Dask`, M8 scientific DASK workers + Excel snapshot float tolerance fix, `1,162`-activity `Orgu_Avlu_R04`/`R05` CPM schedule, isolated scratch Workflows A–E tests, and real `Orgu_Avlu_R05` E2E AutoCAD 2027 + Excel + RFEM 6 import generation; external RFEM 6 live solve blocked by Dlubal Free Plan `535/500` quota and local `bin/cemp-mcp.exe` requires Avast Behavior Shield exclusion; see [H8 Acceptance Record](docs/milestones/dask-e2e-orchestration-acceptance-h8.md) and [DASK Readiness Runbook](docs/dask-readiness-runbook.md))
- **Explicit Out-of-Scope Items:** Mutating or auto-approving competition deliverables without human engineer sign-off or physical lab weights.
- **External Dependencies / Blockers:** Final live dynamic seismic scoring check requires user-supplied measured balsa coupons, KYH1/KYH2 accelerograms, and active RFEM 6.16 dynamic add-on license.

---

## 11. Dependencies, Sequencing & Critical Path

```mermaid
flowchart TD
    H1["H1: Security, Trust Boundaries, Manifest Locks, Persistent Server, Host Discovery"]
    H2["H2: Core Canonical Model, Units Parity, File-Ref IPC (>1 MiB), Worker Convergence"]
    H3["H3: AutoCAD 2027 & DXF Full Entities + Large Drawing Scalability"]
    H4["H4: Excel openpyxl Patching, Formula Audit & Office COM Bridge"]
    H5["H5: RFEM 6 Extended/Dynamic MCP Wiring, Loads, Exports & Live Verification"]
    H6["H6: Primavera P6 Hardening, PDF-to-Schedule Worker & SAP2000 Contract"]
    H7["H7: MCP Tool Consolidation, Profiles & Dynamic Discovery"]
    H8["H8: DASK E2E Orchestration, Scientific Calibration, 4D Assembly & Verification"]

    H1 --> H2
    H2 --> H3
    H2 --> H4
    H2 --> H5
    H2 --> H6
    H3 --> H7
    H4 --> H7
    H5 --> H7
    H6 --> H7
    H5 --> H8
    H3 --> H8
    H4 --> H8
    H6 --> H8
    H7 --> H8
```

- **Critical Path:** **`H1 -> H2 -> H5 -> H7 -> H8`** (because live DASK structural simulation depends on `H1` trust/locking, `H2` units parity + >1 MiB file-ref IPC, `H5` RFEM Extended/Dynamic MCP wiring + live dynamic verification, `H7` scalable MCP tool routing, and `H8` end-to-end DASK orchestration).
- **Safe Parallelism:** Immediately after **`H2`** completes, **`H3` (AutoCAD/DXF)**, **`H4` (Excel)**, **`H5` (RFEM)**, and **`H6` (Primavera + PDF-to-Schedule + SAP2000 Contract)** touch largely disjoint worker crates/runtimes and can be executed sequentially or in parallel streams cleanly!
- **Earliest Practical Risk Reduction:** Completing **`H1` first** immediately eliminates the critical RCE vector (`SEC-001`), replay/lock corruption bugs (`SEC-002`/`SEC-003`), orphan worker processes (`PY-001`), ephemeral ledger loss (`CORE-002`), and false host detection (`PLAT-001`).

---

## 12. Deferred, Unverified & Blocked Items Register

- **SAP2000 Live Execution (`BLOCKED`):** CSI SAP2000 is not installed (`C:\Program Files\Computers and Structures` absent; `D:\Sap2000` empty). `H6` delivers offline `.NET` COM contract/mock infrastructure only; live OAPI execution remains `BLOCKED` until SAP2000 is installed.
- **Live Primavera P6 DB/GUI Round-Trip & Official Oracle PMXML `.xsd` Validation (`UNVERIFIED`):** `PM.exe` (`25.12.0.54843`) installed locally without unattended CLI/DB-free API; copyrighted `p6apibo.xsd` unbundled; `.xer` checksum remains `NotGeneratedUnverified` (`primavera-p6-interoperability-final-acceptance-m7.8.md`).
- **Live RFEM 6.16 Execution During Current Audit (`UNVERIFIED` / `PROCESS_NOT_RUNNING`):** `D:\Dlubal\RFEM 6.16\bin\RFEM6.exe` (`6.16.6.370`) installed on `D:\` but stopped during read-only audit (`diagnose_rfem.py --json`). Linear static was verified in `M6.8.3–M6.8.7`; **Modal & Time-History add-on entitlements remain `UNKNOWN`** and live dynamic/surface execution remains **`UNVERIFIED`** (`H5` verification target).
- **Live AutoCAD 2027 IPC (`LIVE_VERIFIED` Headless / `PARTIAL` Interactive GUI):** `D:\Autocad\AutoCAD 2027\acad.exe` & `accoreconsole.exe` (`R26.0.60.0.0`, `.NET 10.0`) detected on `D:\` (`H1` drive-agnostic discovery); simulated `.NET` suites pass (`21/21`) and `H3` opt-in live `accoreconsole.exe` (`AutoCAD 2027 v26.0.0.0`) smoke test verifies pipe handshake, entity edits + readback, query, annotations/blocks/layouts inspect, `SaveAs`, `Audit`, `Purge`, and `PlotEngine` PDF output on isolated scratch DWG (`H3`). Interactive desktop `acad.exe` UI dialogs remain `PARTIAL`.
- **DASK Physical Laboratory Measurements & Competition Promotion (`BLOCKED / HUMAN DATA REQUIRED`):** `Orgu_Avlu_R04_Model.json` relies on `estimated` balsa ranges (`4.3–6.5` g/rod, `36–54` g/sheet) with uncalibrated joints (`J-*`) and pending competition splice interpretation (`wallAssemblies §5.4.b`). Live Level 7 `EngineeringChecked` promotion for DASK R04 cannot occur until measured lab data, KYH1/KYH2 accelerograms, and human engineering sign-off are supplied.
- **`U-C4N/Autocad-MCP` & `fcocarrascob/Skills_SAP` Internal Source Lines (`UNVERIFIED`):** Neither repository is cloned locally (`docs/architecture/system-audit.md:238`); evaluated via local audit notes and public web documentation summaries only.

---

## 13. Audit History & Document Change Log

| Date | Pass | Commit Audited | Authoritative Updates |
| :--- | :--- | :--- | :--- |
| 2026-11-15 | **Pass 1 — Audit A** | `ece0f604739c4b442678f0ff7cf6c4a21be62286` | Completed Core Platform & Architecture audit (crates, M1–M8 matrix, 10-Q canonical model, units/precision, security/trust boundaries, 39-tool MCP inventory, M8 Python runtime, CI/cross-platform matrix); recorded initial Findings `CORE-001..004`, `UNIT-001..003`, `SEC-001..003`, `PY-001`, `PLAT-001`, `MCP-001`. |
| 2026-11-15 | **Pass 2 — Audit B** | `ece0f604739c4b442678f0ff7cf6c4a21be62286` | Completed Application Integrations (AutoCAD, Excel, RFEM 6, SAP2000, Primavera P6 + PDF-to-Schedule), Reference Repo evaluations (`U-C4N/Autocad-MCP`, `fcocarrascob/Skills_SAP`), Consolidated MCP Tool Catalog + Discovery architecture (Sections 4–6); appended Findings `ACAD-001..002`, `EXCEL-001`, `RFEM-001..003`, `SAP-001`, `P6-001..002`, `MCP-002`. |
| 2026-11-15 | **Pass 3 — Audit C** | `ece0f604739c4b442678f0ff7cf6c4a21be62286` | Completed strictly read-only DASK Project Readiness Audit (`C:\Users\Berkay\Desktop\dask yarışma`: `Orgu_Avlu_R04_Model.json`, `Orgu_Avlu_R04.xlsx`, `Pafta.dxf`, `mcp_config.json`), appended Findings `DASK-001..006` (29 total findings), synthesized final Executive Summary, Acceptance Matrix, dependency-ordered `H1..H8` Hardening Roadmap, Critical Path Mermaid DAG, and Complete Registers. |
| 2026-11-15 | **H2 Execution** | Post-`H1` (`461fb352`) | Completed `H2` (Canonical Core Unification, Units Parity, `cemp.worker.ipc` v1.1 Large-Payload File-Ref Transport, and M4/M8/RFEM-003 Worker Supervision Convergence; CI Run `43753779354` green). Recorded verification evidence in [H2 Acceptance Record](docs/milestones/canonical-core-units-ipc-worker-convergence-acceptance-h2.md). |
| 2026-11-16 | **H2 Closure Fix** | `214bb406cc06a86aa6e0331df241212ed2ef345a` | Completed authoritative shared M4/M8 supervision & audit convergence onto `cemp_adapter_api::supervision::{ConvergedWorkerSlotState, WorkerRestartPolicy, WorkerAuditLog}` (removed duplicate M4 `WorkerRestartPolicy`, duplicate `VecDeque` audit buffer/mirroring, and parallel M4 slot lifecycle/restart/timeout/reconciliation logic); added M4/M8 parity tests; `Rust CI` Run `43880672920` passed across `windows-latest`, `ubuntu-latest`, and `macos-latest`. |
| 2026-11-16 | **H3 Execution** | `19ff73a` (`de68014`..`19ff73a`) | Completed initial `H3` implementation and 3-OS `Rust CI` Run `43893416645` (`macos-latest`, `ubuntu-latest`, `windows-latest` green). |
| 2026-11-16 | **H3 Closure Fix** | `253be18` (`500efa5`..`253be18`) | Closed all five H3 engineering-integrity gaps (`FIX A`–`FIX E`) across AutoCAD postconditions, measured `.adt` audits, `ENTITIES`+`BLOCKS` raw preservation, full layer mutations, and live AutoCAD 2027 (`Rust CI` Run `43898316419` green across 3 OSes). Updated [H3 Acceptance Record](docs/milestones/autocad-dxf-scalability-acceptance-h3.md). |
| 2026-11-16 | **H3-CF7 Final Hardening** | `589e3e4` (`27e0856`..`589e3e4`) | Closed final `H3-CF7` engineering-integrity gaps (`CF7-A` dimension geometry/measurement/`DimLinePoint` verification & `RecomputeDimensionBlock(true)`, `CF7-B` empirically verified `LINE`/`CIRCLE`/`ARC`/`LWPOLYLINE` offset geometry verification, `CF7-C` strict fail-closed incomplete readback & completeness metrics, `CF7-D` handle-anchored DXF `ENTITIES`+`BLOCKS` relative entity ordering across round-trips & deletions, `CF7-E` `AuditCoordinationLock`, `.adt` backup/restore, execution-window/SHA-256 freshness proof, and stale sentinel rejection); `529` debug / `534` release Rust tests, `28/28` `.NET 10` suites, `20`+`94`+`93` Python tests, and live AutoCAD 2027 `v26.0.0.0` (`accoreconsole.exe`) `CF7-A`/`B`/`E` smoke passed. Updated [H3 Acceptance Record](docs/milestones/autocad-dxf-scalability-acceptance-h3.md). |
| 2026-11-19 | **H5 Execution** | Post-`H4` (`c6b9d5a`) | Completed `H5` (Extended & Dynamic `ExtendedStructuralModel` MCP/worker wiring, H2 file-ref >1 MiB model offload, 25+ entity inspection, `SurfaceLoad`/`LineLoad`/`TemperatureLoad`/`StabilityAnalysisSettings`/`ResponseSpectrum`/2nd-order support, surface internal forces `m_x`/`m_y`/`n_x` & modal mode shapes, `cemp_rfem_dynamic_results_extract`, preview+HMAC `cemp_rfem_export_preview/apply` with fail-closed `dxf`, and removal of redundant `cemp_model_preview/apply` aliases totaling `59` MCP tools). Offline Python (`97` tests) and Rust suites passed; live `RFEM6.exe` (`6.16.6.370`) failed closed at preflight `PROCESS_NOT_RUNNING` when stopped. Recorded evidence in [H5 Acceptance Record](docs/milestones/rfem-extended-dynamic-live-acceptance-h5.md). |
| 2026-11-20 | **H7 Execution** | Post-`H6` (`4d1fe8b`) | Completed `H7` (`MCP-002` Tool Catalog Consolidation, `8` Selective `McpProfile`s, Strict Schema Validation & Dynamic Discovery): added `cemp_adapter_api::catalog`, strict `#[serde(deny_unknown_fields)]` across all MCP tool param/token structs, typed `DxfMutationOp` schemas on `cemp_dxf_batch_*`, consolidated catalog indexing `61` tools and `342` unique `OperationDescriptor`s, `cemp_capabilities_search` + `cemp_capability_describe` always-loaded discovery tools, `CEMP_MCP_PROFILES` / `--profiles` startup gating (`99%` schema token reduction in `core` mode), and live `notifications/tools/list_changed` session profile switching. Workspace `fmt`/`check`/`clippy -D warnings`, `542` debug tests, and `547` `--release` tests/doc-tests passed (`h3_live_autocad2027_smoke` ignored). Recorded evidence in [H7 Acceptance Record](docs/milestones/mcp-catalog-profiles-discovery-acceptance-h7.md). |
| 2026-11-20 | **H8 Execution** | Post-`H7` (`cad31dc`) | Completed `H8` (DASK End-to-End Orchestration, Calibration/Mass/Assembly Workflows & Pre-Submission Readiness): added `cemp-dask` reconciliation/comparison (`reconcile_dask_mass_and_stock`, `compare_dask_models`), fail-closed lab calibration (`apply_dask_calibration_update`), and bottom-up M7 CPM assembly scheduling (`build_dask_assembly_schedule`); added 3 M8 scientific DASK Python/Rust capabilities plus `_normalize_cell_snapshot_value` Excel float preservation fix; exposed `6` `cemp_dask_*` tools (`67` total tools / `355` unique ops); added `scripts/install-cemp-bin.ps1` + [DASK Readiness Runbook](docs/dask-readiness-runbook.md); verified isolated scratch Workflows A–E (`Orgu_Avlu_R04`) and real non-destructive `Orgu_Avlu_R05` E2E variant (`12` relocated columns, `16` relocated/widened walls, `29`-sheet `.xlsx`, AutoCAD `26.0s` `.dwg`/`.dxf`, `1,162`-activity CPM, and RFEM 6 import pack; live RFEM gRPC solve honestly `BLOCKED` by Dlubal Free Plan `535/500` quota). `24/24` Python tests, `557` debug tests, and `562` `--release` tests/doc-tests passed (`h3_live_autocad2027_smoke` ignored). Recorded evidence in [H8 Acceptance Record](docs/milestones/dask-e2e-orchestration-acceptance-h8.md). |
