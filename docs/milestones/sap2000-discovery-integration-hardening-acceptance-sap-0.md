# Milestone SAP-0 — Existing Integration Hardening, Discovery Fix & ADR-007 Acceptance Record

- **Milestone:** `SAP-0` (per `docs/architecture/sap2000-integration-roadmap.md`)
- **Date:** 2026-11-22
- **Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
- **Starting Baseline (`CAD-X7/CAD-X8` Accepted):** `0b3992f32be22c9a198fd2c49903f7b860368cf3`
- **Status:** **IMPLEMENTED & VERIFIED (`SAP-0` Offline / Discovery / Contract Scope)** — Live OAPI `GetObject` / `CreateObject` attach/solve automation remains **`PLANNED`** for `SAP-1`–`SAP-8` (`StaComSap2000Session` continues failing closed with `SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED`).

---

## 1. Implemented Deliverables

| Area | Implemented Behavior | Primary Files / Symbols |
|---|---|---|
| **Architecture Research & Roadmap** | Audited installed CSI SAP2000 `26.2.0.3006` (`D:\SAP2000.exe`, `D:\SAP2000v1.dll 2.6.0.0`, OAPI `2.006`), CEMP H6.4 worker/Rust contracts, `fcocarrascob/Skills_SAP`, `jantozor/CSiAPIExamples`, RFEM 6 parity, and DASK dynamic requirements (`Orgu_Avlu_R05`); produced 27-section implementation roadmap (`SAP-0`–`SAP-8`) | `docs/architecture/sap2000-integration-roadmap.md`, `docs/adr/ADR-007-sap2000-integration-strategy.md` |
| **Host Discovery False-Negative Fix (`cemp_system_info`)** | Extended `EnvironmentDetector` with `windows_registry_sap2000_exe()` (`HKCR\CLSID\{B6B21850-FB75-41DE-85EC-BC9DBEC69BD3}\LocalServer32` via `reg.exe`), added `parse_reg_query_local_server_exe()`, `CEMP_SAP2000_INSTALL_DIR`, flat drive-root checks (`D:\SAP2000.exe`), `CSI` subdir probes, descending version sort, and explicit `SAP2000v1.dll` side-by-side detection while never conflating empty directories or unattached OAPI sessions with live connectivity | `apps/cemp-mcp/src/tools.rs` (`detect_sap2000_windows`, `format_sap2000_verified_detail`, `parse_reg_query_local_server_exe`) |
| **Complete 16-Preset CSI `eUnits` Coverage (Rust + C#)** | Expanded `Sap2000UnitPreset` (`crates/cemp-structural`) and `Sap2000UnitPresetMapper` (`.NET 10` worker) symmetrically across all `16` CSI `SAP2000v1.eUnits` codes (`1..=16`: `lb_in_f` through `ton_cm_c`), adding `ALL`, `from_sap2000_eunits_code`, and `FromEUnitsCode` with deterministic SI factors and strict rejection of out-of-range codes | `crates/cemp-structural/src/sap2000_extensions.rs`, `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000Session.cs` |
| **Contract & Discovery Regression Tests** | Added unit tests for flat-root `D:\SAP2000.exe`, registry `LocalServer32`, `CEMP_SAP2000_INSTALL_DIR`, `reg.exe` quoted/unquoted parsing, all `16` `eUnits` roundtrips in Rust and C#, and updated `sap2000_contract_test.rs` so installed hosts explicitly verify `status == "available"`, `SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED` fail-closed behavior, and `detect_system_info().sap2000_installed == true` (no silent skip) | `apps/cemp-mcp/tests/tools_test.rs`, `apps/cemp-mcp/tests/sap2000_contract_test.rs`, `workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Program.cs` |

---

## 2. Live Host Discovery Evidence (Read-Only)

Running `cargo run --quiet -p cemp-mcp -- --system-info` on the workstation (`2026-11-22`) resolved the previous false negative cleanly without attaching to or mutating the active SAP2000 process (`D:\SAP2000.exe` `26.2.0.3006`):

```json
"sap2000_installed": true,
"sap2000_details": "SAP2000 (Registry LocalServer32) executable verified at D:\\SAP2000.exe; SAP2000v1.dll present; live OAPI session was not attached"
```

---

## 3. Verification Gates (Post-Final Edit)

| Gate | Command | Result |
|---|---|---|
| Formatting | `cargo fmt --check` | Passed (exit `0`) |
| Workspace Check | `cargo check --workspace --all-targets` | Passed (`0` errors, `0` warnings) |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (`0` errors, `0` warnings) |
| Debug Workspace Tests | `cargo test --workspace --all-targets` | Passed (`578` passed across `89` suites, `0` failed, `8` ignored; exit `0`) |
| Release Workspace Tests & Doc-Tests | `cargo test --workspace --release --target-dir target/release-verify` | Passed (`583` passed = `578` unit/integration + `5` doc-tests across `100` suites, `0` failed, `8` ignored; exit `0`) *(Note: isolated `--target-dir target/release-verify` used because `target/release/cemp-mcp.exe` is locked by the running MCP host process.)* |
| `.NET 10` SAP2000 Build & Suite | `dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release` + `dotnet run --project workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Cemp.Sap2000.Tests.csproj -c Release` | Passed (`0` warnings, `0` errors; `5/5` tests passed) |
| Host Discovery CLI Check | `cargo run --quiet -p cemp-mcp -- --system-info` | Passed (`sap2000_installed: true`, `D:\SAP2000.exe`) |
| Patch Whitespace Check | `git diff --check` | Passed (exit `0`) |

---

## 4. Remaining `UNVERIFIED` / `PLANNED` Boundaries

- **Live OAPI Session Attach / Launch & Ownership (`SAP-1`):** `StaComSap2000Session` still performs only a COM ProgID registration probe; live `SAP2000v1.Helper.GetObject` / `CreateObject`, `GetProgramInfo()` license-tier discovery, and dedicated persistent STA dispatch remain `PLANNED` for `SAP-1`.
- **Live Model Inspection, Analysis Execution, Result Extraction & DASK Dynamics (`SAP-2`–`SAP-8`):** All live modeling, solver execution, SI result normalization, analytical benchmarking, and `Orgu_Avlu_R05` time-history extraction remain `PLANNED`.
- **Active Running Process Safety:** User's running `SAP2000.exe` (`PID 29480`, `D:\SAP2000.exe`) was never attached to, closed, or modified during `SAP-0` verification.
