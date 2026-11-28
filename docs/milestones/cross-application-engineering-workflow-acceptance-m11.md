# M11 — Cross-Application Engineering Workflow Acceptance Record

- **Milestone:** `M11` — Cross-application engineering workflow (plus platform reliability, MCP/Desktop diagnostics, and offline release validation hardening)
- **Date:** 2026-11-28
- **Status:** **ACCEPTED (Software, Cross-App E2E Chain, Reliability Hardening & Available Windows Native Hosts Verified; Interactive GUI/DB Sessions & External Copyrighted XSDs Documented as Boundaries)**
- **Scope:** Revised `M11` scope across **DXF / AutoCAD**, **XLSX / Excel**, **CSI SAP2000**, **Dlubal RFEM 6**, and **Oracle Primavera P6** (with **M10 / CSI ETABS** removed from active scope in `ROADMAP.md`).

---

## 1. Roadmap Scope Alignment

- Removed the planned `M10 — CSI ETABS structural analysis integration` section and all ETABS deliverables, dependencies, and status references from `ROADMAP.md`, preserving `M11` and `M12` milestone numbering.
- Updated `ROADMAP.md` summaries, known limitations, and acceptance links so `M11` is evaluated cleanly against DXF/AutoCAD, XLSX/Excel, SAP2000, RFEM 6, and Primavera P6.

---

## 2. Reliability & Integrity Fixes Implemented

### 2.1 Release Validation Gate & Tool Catalog Parity
- Updated all Rust integration tests for `include_element_forces` in SAP2000 extraction requests (`sap2000_live_benchmarks_test.rs`, `sap2000_production_hardening_test.rs`, `dask_engineering_readiness_e2e_test.rs`, `dask_sap2000_e2e_test.rs`), and verified summary flags (`element_forces_omitted`, `warnings`, C# worker omission fields) when element forces are explicitly omitted (`cemp-structural`).
- Expanded the MCP catalog from 84 to **88** registered tools (`cemp_m11_workflow_preview`, `cemp_m11_workflow_apply`, `cemp_m11_workflow_verify` plus `cemp_sap2000_reset` strict hardening), updating assertions across `catalog.rs`, `catalog_discovery_profiles_test.rs`, `autocad_mcp_tests.rs`, `dask_e2e_workflow_tests.rs`, `primavera_mcp_e2e_stdio_test.rs`, `stdio_handshake_test.rs`, and `desktop_supervisor_and_agents_test.rs`.
- Enforced strict empty argument validation (`#[serde(deny_unknown_fields)]`) on `cemp_sap2000_reset` (`Sap2000ResetParams`) and rejected unexpected parameters at runtime.
- Added offline release validation script [`scripts/Validate-CempRelease.ps1`](../../scripts/Validate-CempRelease.ps1) and wired [`scripts/Package-CempDesktop.ps1`](../../scripts/Package-CempDesktop.ps1) to execute validation before Desktop bundling (with explicit `-SkipValidation` opt-out).

### 2.2 SAP2000 Worker Lifecycle Recovery & Solve Evidence Hardening
- Reclassified `cemp_sap2000_reset` in `apps/cemp-mcp/src/catalog.rs` as an **`ApprovedMutation`** / **`PermissionScope::Destructive`** worker lifecycle operation, enforcing explicit authorization (`approved: true`), propagating worker shutdown failures (`workers/runtime.rs`), and persisting unresolved recovery state in `.cemp/sap2000_worker_recovery.json` and `.cemp/sap2000_analysis_ledger.json` across resets and restarts until cleared via `cemp_sap2000_analysis_reconcile` (blocking consequential target operations with `RECONCILIATION_REQUIRED`).
- Enforced strict post-solve verification in `apps/cemp-mcp/src/workflows/sap2000.rs`: a solve reports completion only when requested load cases finish (`status_code == 4`), `.sdb` save succeeds cleanly, and SHA-256 verification reads the actual saved `.sdb` bytes from disk (without fallback hashes). Result extraction and exports bind to the verified model hash, units, cases/combos, and project revision.

### 2.3 DASK Manifest Locking & SAP2000 Provenance Extension
- Hardened DASK workflow artifact registration (`apps/cemp-mcp/src/workflows/dask.rs`) to acquire `.cemp/manifest.lock` before reading `cemp_project.json` / `manifest.json`, verified via concurrent registration tests (`dask_concurrent_manifest_registration_preserves_all_updates`).
- Extended `DaskCrossArtifactProvenanceBundle` (`crates/cemp-dask/src/provenance_chain.rs`) to track and verify optional SAP2000 `.sdb` model artifacts alongside SAP2000 static/dynamic result bundles, DXF drawings, Excel workbooks, RFEM artifacts, and verification reports (`verification_e2e_workflow_tests.rs`).

### 2.4 MCP Protocol & Desktop Behavior
- **Session-local HTTP profile activation:** Added per-connection `fork_session()` cloning on `CempServer` (`apps/cemp-mcp/src/lib.rs`, `http_transport.rs`) so concurrent Streamable HTTP clients maintain independent active profiles while sharing worker supervision, verified by two-client integration tests (`streamable_http_two_clients_session_local_profiles_and_structured_outputs`).
- **Focused Desktop startup & profile controls:** Switched default Desktop startup profile selection to focused `core` (`5` tools, `< 1,500` token budget), added profile tool counts (`ProfileOptionInfo`), added an explicit `All tools (88)` preset, and preserved saved user profile selections (`apps/cemp-desktop/src-tauri/src/{state.rs,commands.rs}`, `SettingsScreen.tsx`).
- **Validated `structuredContent` and `outputSchema`:** Implemented `apps/cemp-mcp/src/structured_output.rs` (`cemp.mcp.tool_result.v1` envelope with `status`, stable `error_code`, `operation_id`, `warnings`, `verification`, `progress`/cancellation flags, and backward-compatible `content[0].text` JSON) across both stdio (`stdio_transport.rs`) and Streamable HTTP (`POST /mcp` in `http_transport.rs`) for critical workflow tools including AutoCAD, RFEM, SAP2000, Excel, DASK, Primavera, Project, and M11.
- **Distinct Desktop readiness diagnostics:** Updated `apps/cemp-mcp/src/desktop_introspection.rs`, `apps/cemp-desktop/src/types/cemp.ts`, and `apps/cemp-desktop/src/components/IntegrationStrip.tsx` to report `installation_status`, `connectivity_status`, and `capability_status` separately across AutoCAD, Excel, SAP2000, RFEM 6 (with live `127.0.0.1:9000` TCP reachability probe), and Primavera P6 (fixed copy-paste status assignment and added local `.xsd` schema detection).

---

## 3. M11 Cross-Application Workflow Implementation

Implemented in [`apps/cemp-mcp/src/workflows/m11.rs`](../../apps/cemp-mcp/src/workflows/m11.rs) and registered under `McpProfile::Dask` in `catalog.rs` / `lib.rs` (preserving `< 1,500` startup tokens in `McpProfile::Core`):

- **Tools exposed:**
  - `cemp_m11_workflow_preview` (read-only validation & preview plan generation, HMAC-SHA256 `approval_token` bound to `project_id`, `project_revision`, canonical element map SHA-256, structural model SHA-256, source artifact hashes, and `plan_hash`)
  - `cemp_m11_workflow_apply` (approval-verified, manifest-locked execution with resumable/reconcilable step state in `.cemp/m11_workflow_state.json`)
  - `cemp_m11_workflow_verify` (read-only cross-artifact provenance, manifest, workbook, structural check, solver binding, and Primavera audit verifier)
- **Single Project Identity & Domain Separation:** Shares one `cemp_project.json` + `manifest.json` graph while maintaining strict type isolation between CAD (`cemp-dxf`), structural (`cemp-structural` `ExtendedStructuralModel` / `StructuralResultBundle`), spreadsheet (`cemp-excel`), and schedule/cost (`cemp-schedule` `ScheduleModel`, `Resource`, `ResourceAssignment`, CPM engine, `cemp-primavera` XER/PMXML exporters).
- **Canonical Element Mapping & Continuity Checks:** Builds `M11EntityMapDocument` wrapping `CanonicalEntityIdMap`, maps each structural column, shear wall, beam, and slab to normalized case-insensitive DXF handles, solver objects (`sap2000` / `rfem6`), WBS / activity / cost-account IDs, quantities, and unit costs, and enforces multi-story vertical column and shear-wall continuity before generating artifacts.
- **Generated & Verified Artifacts:**
  - DXF input handle matching (`query_dxf_entities`) and Structural-to-DXF generation (`apply_dxf_civil2d`) with post-write DXF entity readback,
  - Canonical `ExtendedStructuralModel` serialization + engineering checks (`verify_extended_structural_engineering`, CHK-01..14 incl. 3D equilibrium and ULS superposition),
  - Solver result binding & consistency verification for **SAP2000** and **RFEM 6** result bundles against canonical model SHA-256, project revision, and solver `.sdb`/model evidence (rejecting stale, missing, or mismatched revisions/hashes),
  - Multi-sheet **Excel** workbook (`Quantities`, `Solver_Verification`, `Schedule_Cost`) written atomically and read back via `cemp_excel::inspect_workbook`,
  - Deterministic **CPM schedule & cost** calculation (`ScheduleEngine::calculate`, `calculate_project_costs`) carrying costs via `ResourceAssignment`s for P6 XER compatibility, plus **Primavera P6** XER (`Strict` with genuine template or explicit `Preview` self-audit fallback when no template is supplied) and **PMXML** (`ScheduleDateTime::Utc` timestamps) exports with readback audits,
  - Sealed **`CrossArtifactProvenanceChain`** registered under `.cemp/manifest.lock` and verified independently.

---

## 4. Adapter Inventory & Verification Evidence

### 4.1 Installed Windows Host Inventory Observed (2026-11-28)

| Adapter / Host | Observed Executable / Version | Automated Live Probe / Test Executed | Outcome |
|---|---|---|---|
| **AutoCAD 2027** | `D:\Autocad\AutoCAD 2027\accoreconsole.exe` (`v26.0.0.0`), `acad.exe` | `cargo test -p cemp-mcp --test autocad2027_live_smoke live_autocad_2027_coreconsole_h3_end_to_end_smoke -- --ignored --nocapture` | **PASSED** (`21.16s`: pipe handshake, live edits, readback, `SaveAs`, `Audit`, `Purge`, `PlotEngine` PDF `76,474` bytes) |
| **Microsoft Excel (Office 16)** | `C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE` | Isolated `cemp_python_worker.excel.com_recalculate_and_export` (`=A1*B1` with `6*7`) + `openpyxl(data_only=True)` readback | **PASSED** (`RECALC_C1=42`, `EXCEL_COM_RECALCULATION_COMPLETED`, `NumericallyChecked`, input/output SHA-256 verified) |
| **CSI SAP2000 v26** | `D:\SAP2000\SAP2000.exe` (`v26.2.0.3006`), `.NET 10` `Cemp.Sap2000.Worker.exe` | `cargo test -p cemp-mcp --test sap2000_production_hardening_test sap8_live_windows_response_spectrum_cqc_and_group_scaling -- --ignored --nocapture` | **PASSED** (`78.16s`: `modes=12`, `f1=1.1232 Hz`, `rs_roof_ux=0.110715 m`, `rs_base_vx=27.7952 N`) |
| **Dlubal RFEM 6** | `D:\Dlubal\RFEM 6.16\bin\RFEM6.exe` (`6.16.6.370`) | `C:\...\Python312\python.exe workers/rfem-python/scripts/diagnose_rfem.py --json` | **DIAGNOSED (`PROCESS_NOT_RUNNING`)**: executable verified (`6.16.6.370`), API key configured, `127.0.0.1:9000` unreachable because `RFEM6.exe` GUI session is not running |
| **Oracle Primavera P6** | `C:\Program Files\Oracle\Primavera P6\P6 Professional\25.12.0\PM.exe` (`25.12.0.54843`), `Primavera.ImportExport.exe` | File/version inspection + `m78_real_subprocess_stdio_end_to_end_scheduling_workflow` + `m11_cross_app_workflow_test` | **XER/PMXML OFFline & MCP PASSED**; live P6 DB GUI import/re-export not executed automatically (`PM.exe` requires interactive DB session) & no official Oracle `.xsd` files exist in local P6 installation |

### 4.2 End-to-End M11 Cross-Application Test Coverage (`apps/cemp-mcp/tests/m11_cross_app_workflow_test.rs`)
1. `m11_autocad_dxf_sap2000_excel_and_rfem_primavera_e2e_chain`: proves the full AutoCAD DXF -> Structural Model -> SAP2000 & RFEM 6 solver result verification -> Excel multi-sheet workbook (`Quantities`, `Solver_Verification`, `Schedule_Cost`) -> Primavera P6 XER & PMXML exports -> `CrossArtifactProvenanceChain` registration & independent verification across two revisions on one project ID.
2. `m11_rejects_discontinuous_elements_and_missing_dxf_mappings`: rejects discontinuous upper-story columns, discontinuous shear walls, and missing DXF entity handles before approval or mutation.
3. `m11_rejects_stale_inputs_revision_drift_and_recovers_interrupted_run`: verifies fail-closed rejection on solver revision/SHA drift, approval token invalidation on revision change, atomic interruption recovery (`resume_or_reconcile`), and tamper detection in `cemp_m11_workflow_verify`.
4. `m11_mcp_tool_handlers_execute_cleanly`: executes `cemp_m11_workflow_preview`, `cemp_m11_workflow_apply`, and `cemp_m11_workflow_verify` through the real MCP tool dispatcher and validates `structuredContent` envelopes.

---

## 5. Remaining External Host Verification Gaps & Boundaries

1. **Interactive AutoCAD (`acad.exe`) GUI Dialogs:** Headless AutoCAD 2027 `accoreconsole.exe` (`v26.0.0.0`) passed live pipe/edit/audit/plot verification cleanly; interactive desktop GUI `acad.exe` window was not running during headless verification.
2. **Live RFEM 6 Solver Session:** RFEM `6.16.6.370` installation and gRPC diagnostics were verified, while live gRPC solve execution requires launching `RFEM6.exe` interactively (`127.0.0.1:9000` was closed during offline validation).
3. **Live Primavera P6 Database Import & Official Oracle PMXML `.xsd` Schema Validation:** Oracle Primavera P6 Professional `25.12.0.54843` (`PM.exe` and `Primavera.ImportExport.exe`) is installed, but copyrighted Oracle `p6apibo.xsd` schemas are not distributed locally or in the P6 Professional folder, and live P6 DB import/re-export requires an interactive database session. XER/PMXML validation uses CEMP's `audit_xer_document` and streaming XML validator (`Preview` / `StructurallyVerifiedSyntheticOnly` boundaries preserved).
4. **DASK Physical Competition Gates (`Gate A/B/C/E`):** Remain documented in `docs/engineering/dask-readiness/dask-engineering-readiness-acceptance-report.md` and intentionally outside M11's synthetic reference chain.
