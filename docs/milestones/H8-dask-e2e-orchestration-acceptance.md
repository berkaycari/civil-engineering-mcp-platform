# Milestone H8 — DASK End-to-End Orchestration, Calibration/Mass/Assembly Workflows & Pre-Submission Readiness Acceptance Record

- **Milestone:** `H8` (`CORE-001`, `DASK-001`, `DASK-003`..`DASK-006` in `CEMP_HARDENING_ROADMAP.md`)
- **Date:** 2026-11-20
- **Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
- **Starting Baseline (`H7` Accepted):** `cad31dc`
- **Status:** **IMPLEMENTED & VERIFIED** (with documented external host/license boundaries: live RFEM 6.16 gRPC quota exhausted `535/500`, host `EXCEL.EXE` COM absent, and local `bin/cemp-mcp.exe` flagged/quarantined by Avast Behavior Shield `IDP.HELU.PSD11` pending user exclusion)

---

## 1. Summary & Architectural Outcomes

Milestone `H8` connects `crates/cemp-dask`, `H3` CAD/DXF, `H4` Excel preservation patching, `H5` RFEM 6 extended/dynamic mapping, `H6` Primavera/CPM scheduling, `H7` consolidated `67`-tool / `355`-operation catalog (`McpProfile::Dask`), and M8 scientific Python workers into one auditable, fail-closed DASK competition orchestration pipeline — verified both against isolated temp-clone tests of `Orgu_Avlu_R04` and through real cross-discipline creation of **`Orgu_Avlu_R05`** in `C:\Users\Berkay\Desktop\dask yarışma` (leaving `R01`–`R04` untouched).

---

## 2. Implemented Deliverables

| Area | Implemented Behavior | Primary Files / Symbols |
| :--- | :--- | :--- |
| **DASK Reconciliation & Rule Audit (`cemp-dask`)** | Added typed mass/stock reconciliation (`120`/`160`/`220 kg/m³` density bands, `<= 1,000 g` rule check, `300`-rod / `40`-sheet stock estimate), `1.4.0` `designRelations` & `wallAssemblies` splice/span audit, and revision comparison (`compare_dask_models`) across column/wall coordinates and parts | `crates/cemp-dask/src/reconciliation.rs`, `crates/cemp-dask/src/lib.rs` (`reconcile_dask_mass_and_stock`, `compare_dask_models`, `DaskMassAndStockReport`, `DaskRevisionComparisonReport`) |
| **Fail-Closed Lab Calibration (`cemp-dask`)** | Implemented `apply_dask_calibration_update` enforcing finite positive measurements and mandatory `lab_source_reference` before promoting `Measured` weights/moduli/joint tests; never upgrades `Estimated`/`Unknown` stock values without evidence | `crates/cemp-dask/src/calibration.rs` (`DaskCalibrationUpdateRequest`, `DaskCalibrationUpdateReport`, `apply_dask_calibration_update`) |
| **Workshop Assembly CPM Generator (`cemp-dask` + `cemp-schedule`)** | Implemented bottom-up `L00..L20` acyclic assembly DAG generator (`1,139` parts -> `1,162` activities on real R04/R05 with story/splice/cure gates) solved via M7 `cemp_schedule::calculate_schedule` | `crates/cemp-dask/Cargo.toml`, `crates/cemp-dask/src/assembly_schedule.rs` (`DaskAssemblyScheduleOptions`, `DaskAssemblyScheduleReport`, `build_dask_assembly_schedule`) |
| **M8 Scientific DASK Workers & Excel Preservation Tolerance** | Added `cemp.scientific.balsa_coupon_stats.v1`, `cemp.scientific.kyh_response_envelope.v1`, and `cemp.scientific.parameter_sensitivity_sweep.v1` in Python & Rust registry; fixed real 27-sheet `openpyxl` IEEE-754 save/reload comparison in `_normalize_cell_snapshot_value` | `crates/cemp-python-runtime/src/registry.rs`, `workers/python-runtime/cemp_python_worker/{scientific.py, registry.py, excel.py}`, `workers/python-runtime/tests/test_python_worker.py` |
| **6 Dedicated `cemp_dask_*` MCP Tools (`67` Tools / `355` Ops)** | Exposed `cemp_dask_inspect_and_validate`, `cemp_dask_convert_extended`, `cemp_dask_reconcile_mass_and_stock`, `cemp_dask_calibration_update`, `cemp_dask_assembly_schedule`, and `cemp_dask_cross_artifact_verify` under `McpProfile::Dask` with `#[serde(deny_unknown_fields)]` | `apps/cemp-mcp/Cargo.toml`, `apps/cemp-mcp/src/workflows/{dask.rs, mod.rs}`, `apps/cemp-mcp/src/{lib.rs, catalog.rs}` |
| **Release Launcher & Runbook (`DASK-001`)** | Added `scripts/install-cemp-bin.ps1` staging `--target-dir target/dist-stage` -> `bin/cemp-mcp.exe` (`--system-info` verified when unstaged/prior to local AV quarantine) and documented cutover & workflow steps | `scripts/install-cemp-bin.ps1`, `docs/dask-readiness-runbook.md` |
| **H8 Tests & Live RFEM Diagnostic Fix** | Added `h8_dask_hardening_tests.rs` (`2` tests), `h8_dask_e2e_workflow_tests.rs` (`2` isolated scratch clone tests covering real `Orgu_Avlu_R04_Model.json`, `Pafta.dxf`, `Orgu_Avlu_R04.xlsx` Workflows A–E + SHA-256 non-mutation assertion), and updated `rfem_worker_test.rs` unreachable assertions to recognize live `ERR_CONNECTION_FAILED`/`ERR_RFEM_CLIENT_BUSY` when `RFEM6.exe` is open with exhausted auth/quota | `crates/cemp-dask/tests/h8_dask_hardening_tests.rs`, `apps/cemp-mcp/tests/{h8_dask_e2e_workflow_tests.rs, rfem_worker_test.rs, h7_catalog_discovery_profiles_test.rs, m78_mcp_e2e_stdio_test.rs, stdio_handshake_test.rs}` |

---

## 3. Real Cross-Discipline E2E Verification (`Orgu_Avlu_R05` in `C:\Users\Berkay\Desktop\dask yarışma`)

Keeping all existing competition deliverables (`R01`–`R04`) read-only and unmodified, a full new variant **`Orgu_Avlu_R05`** was generated and verified across geometry/CEMP, AutoCAD 2027, Excel, and RFEM 6 import preparation:

- **Geometric Redesign vs `R04`:** Relocated **`12` column lines** (`A/B-C10`, `A/B-C11`, `A/B-C13..C16` moved/swapped) and **`16` shear walls** (`WX1` east bay `C10-C03`, `WX2` west bay `C07-C11`, `WY1/WY2` widened `32 mm -> 50 mm` at `y=-25..+25`) across `1,139` parts (`1,067` rods, `16` walls, `56` gussets), achieving `collision: "pass"` and `wall_edge_reviews: 0`.
- **CEMP `cemp-mcp` Stdio E2E Execution (`R05`):**
  - `cemp_dask_reconcile_mass_and_stock` (`R04` baseline): detected `moved_columns = 12`, `moved_walls = 16`, `panel_area_delta_mm2 = +88992.0`, `net_mass_delta_g = +42.72 g`, nominal mass `826.60 g` (`[611.81 g .. 1140.65 g]`), `106/300` full rods, `5/40` full sheets.
  - `cemp_dask_assembly_schedule`: built acyclic **`1,162`-activity** workshop CPM plan (`9.45` hours critical-path duration) (`03_Denemeler/10_Orgu_Avlu/R05/Montaj_Plani_CPM.json` + `Orgu_Avlu_R05_AssemblySchedule.json`).
  - `cemp_dask_cross_artifact_verify`: generated `RFEM6/R05/Orgu_Avlu_R05_ProvenanceBundle.json` (`all_valid: true`).
- **AutoCAD 2027 Round-Trip (`CAD_Dogrulama.json`):** Executed real AutoCAD `26.0s (LMS Tech)` round-trip (`nativeStatus: "completed"`), producing `Orgu_Avlu_R05.dwg` (`924,499` B), `Orgu_Avlu_R05.dxf` (`37,578` entities), per-story PNGs `L00..L20.png`, and visual comparison `R04_vs_R05_Plan_Fark.png`.
- **Excel Multi-Sheet Deliverable (`Orgu_Avlu_R05.xlsx`):** Produced `29`-sheet styled workbook with formulas + `21` embedded level PNGs; `cemp_excel_inspect_formulas` (`openpyxl`) verified cleanly (`cemp_excel_com_recalculate_export` failed closed with `ERR_PYTHON_DEPENDENCY_MISSING` because Microsoft `EXCEL.EXE` COM is not installed on this host).
- **RFEM 6 Package & Quota Blocker (`RFEM6/R05/RFEM6_DURUM.json`):** Generated SI `ExtendedStructuralModel` (`Orgu_Avlu_R05_ExtendedModel.json`), `Orgu_Avlu_R05_EntityIdMap.json`, and `$INSUNITS=6` meter DXF (`Orgu_Avlu_R05_RFEM6_Import.dxf`). Live `RFEM6.exe` (`PID 29132`, `6.16.6.370`) on `127.0.0.1:9000` rejected gRPC execution fail-closed as `BLOCKED` (`UNAUTHENTICATED`: Dlubal Free Plan monthly quota `535/500` exhausted for `2026-11-01..2026-11-30`, paused `2026-11-14`, resets `2026-12-01`).

---

## 4. Verification Evidence (Post-Final Edit)

| Gate | Command | Result |
| :--- | :--- | :--- |
| Formatting | `cargo fmt --check` | Passed (exit `0`) |
| Workspace Check | `cargo check --workspace --all-targets` | Passed (`0` errors, `0` warnings) |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (`0` errors, `0` warnings) |
| Python Worker Suite | `& workers/python-runtime/.venv/Scripts/python.exe -m unittest workers/python-runtime/tests/test_python_worker.py` | Passed (`24/24` tests, `OK`) |
| Full Debug Workspace Tests | `cargo test --workspace --all-targets` | Passed (`557` passed across `89` test suites, `0` failed, `1` ignored `h3_live_autocad2027_smoke`) |
| Full Release Workspace Tests & Doc-Tests | `cargo test --workspace --release --target-dir target/release-verify` | Passed (`562` passed = `557` unit/integration + `5` doc-tests across `100` suites, `0` failed, `1` ignored `h3_live_autocad2027_smoke`) |

---

## 5. Known Limitations & External Boundaries

- **RFEM 6.16 Live Solve Blocked by Dlubal Free Plan Quota (`535/500`):** Live gRPC solver execution against `RFEM6.exe` (`6.16.6.370`) returned `UNAUTHENTICATED` (`paused as of 2026-11-14`, resets `2026-12-01`). CEMP failed closed without fabricating solver results; Level 7 `EngineeringChecked` promotion remains blocked until active RFEM quota/license + measured physical lab weights/stiffnesses + human engineer review are supplied.
- **Microsoft `EXCEL.EXE` COM Not Installed on Host:** `cemp_excel_com_recalculate_export` failed closed (`ERR_PYTHON_DEPENDENCY_MISSING`), while `openpyxl` formula inspection and preservation patching (`H4`/`H8`) ran cleanly.
- **Avast Antivirus Quarantine of Locally Built `bin/cemp-mcp.exe` (`IDP.HELU.PSD11`):** After initial staging and `--system-info` verification via `scripts/install-cemp-bin.ps1`, local Avast Behavior Shield (`Davranış Kalkanı`) moved `bin/cemp-mcp.exe` to quarantine as an unsigned self-compiled Rust subprocess-spawning executable (`IDP.HELU.PSD11`). Restoring/adding a local Avast exclusion for `bin/` is required before re-staging `bin/cemp-mcp.exe` and switching `mcp_config.json`.
