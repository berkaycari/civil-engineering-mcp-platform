# Milestone SAP-2 Acceptance Record — Read-Only Model Inspection & `ExtendedStructuralModel` Mapping

- **Milestone:** `SAP-2` (from [sap2000-integration-roadmap.md](../architecture/sap2000-integration-roadmap.md))
- **Status:** `IMPLEMENTED_AND_VERIFIED`
- **Date:** 2026-11-22
- **Branch:** `main`
- **Parent Commit:** `dfff784f94c752a13d9ebfa739d8154c1f6fbba1` (`SAP-1`)

---

## 1. Scope & Implemented Deliverables

1. **Read-Only C# OAPI + `DatabaseTables` Extractor (`workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ModelInspector.cs`):**
   - Executes strictly on the persistent STA COM thread inside `StaComSap2000Session.InspectModelOnSta`.
   - Computes `.sdb` SHA-256 before opening (`sdb_sha256_before`) and after `ApplicationExit(false)` (`sdb_sha256_after`) for `CempLaunchedOwned` file-backed sessions, proving the `.sdb` file on disk is never modified.
   - Extracts `PointObj` (`GetNameList`, `GetCoordCartesian`, `GetRestraint`, `GetSpring`, `GetMass`, `GetLocalAxes`), `FrameObj` (`GetNameList`, `GetPoints`, `GetSection`, `GetTypeOAPI`, `GetReleases`, `GetLocalAxes`), `AreaObj` (`GetNameList`, `GetPoints`, `GetProperty`, `GetLocalAxes`), `PropMaterial` (`GetNameList`, `GetTypeOAPI`, `GetMPIsotropic`, `GetMPOrthotropic`, `GetWeightAndMass`), `PropFrame` (`GetNameList`, `GetTypeOAPI`, `GetSectProps`), `PropArea` (`GetNameList`, `GetTypeOAPI`, `GetShell_1`), `LoadPatterns` (`GetNameList`, `GetLoadType`, `GetSelfWTMultiplier`), `LoadCases` (`GetNameList`, `GetTypeOAPI`), `RespCombo` (`GetNameList`, `GetTypeOAPI`, `GetCaseList_1`), `SourceMass` (`GetNameList`, `GetMassSource`), and `DatabaseTables` (`Joint Coordinates` row-count cross-check + `Frame Section Properties 01 - General` material lookup).
   - Releases every COM interface RCW in deterministic `finally` blocks and rejects any non-finite (`NaN`/`Infinity`) OAPI outputs before JSON serialization.

2. **Contracts & Loader Extensions (`workers/sap2000-dotnet/src/Cemp.Sap2000.Contracts/Sap2000Contracts.cs`, `Sap2000AssemblyLoader.cs`, `Sap2000Session.cs`):**
   - Added `include_model_data` request flag (default `true`), `sdb_sha256_before`/`sdb_sha256_after`, and strongly typed `Sap2000ExtractedSnapshot` DTOs.
   - Large snapshots (e.g., models with hundreds of frame sections) offload automatically via the existing `cemp.artifact_transport.v1` IPC v1.1 channel.
   - Updated `MockSap2000Session.InspectModel` to emit a deterministic 2-node, 1-frame `Sap2000ExtractedSnapshot` when `include_model_data` is `true`.

3. **Typed SI Domain Mapping & Validation (`crates/cemp-structural/src/sap2000_extensions.rs`, `lib.rs`):**
   - Added `Sap2000SiFactors` across all 16 CSI `eUnits` presets (`force_to_n`, `length_to_m`, `stress_to_pa`, `area_to_m2`, `i4_to_m4`, `unit_weight_to_nm3`, `density_to_kgm3`, `mass_to_kg`, `trans_stiffness_to_nm`, `rot_stiffness_to_nm_rad`).
   - Added `Sap2000NameMap` (`cemp.sap2000.name_map.v1`) for deterministic bidirectional string-name <-> `u32` ID mapping across joints, frames, areas, isotropic/orthotropic materials, frame sections, area sections, load cases, and load combinations.
   - Implemented `map_sap2000_snapshot_to_extended_model(...)` mapping SAP2000 `I33`/`I22`/`As2`/`As3` to CEMP `moment_of_inertia_y`/`moment_of_inertia_z`/`shear_area_y`/`shear_area_z`, isotropic (`SymType=0`) and orthotropic (`SymType=1`) materials, shell stiffness formulations, frame end releases/hinges, nodal restraints/springs, and linear static load cases/combinations.
   - Enforces `ExtendedStructuralModel::validate()` and `Sap2000ModelMetadata::validate()` and surfaces unmapped/unsupported items (`SymType=3` uniaxial rebar/tendon, weightless `unit_weight == 0` materials, rotated support local axes, non-static load cases) as explicit `UnsupportedEntityNotice` entries without silent drops.

4. **MCP Workflow & Catalog (`apps/cemp-mcp/src/workflows/sap2000.rs`, `catalog.rs`):**
   - Wired `handle_sap2000_model_inspect_with_slot` to return `extended_model`, `extended_model_summary`, `sap2000_metadata`, `name_map`, `unsupported_entities`, and `database_tables_cross_check`.

---

## 2. Verification & Runtime Evidence

### Automated Workspace Gates
- `dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release`: Passed (`0` warnings, `0` errors).
- `dotnet run --project workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Cemp.Sap2000.Tests.csproj -c Release`: Passed (`Cemp.Sap2000.Tests: all 10 tests passed.`).
- `cargo fmt --check`: Passed.
- `cargo check --workspace --all-targets`: Passed (`0` errors).
- `cargo clippy --workspace --all-targets -- -D warnings`: Passed (`0` warnings).
- `cargo test --workspace --all-targets`: Passed across all workspace crates (including `cemp-structural` unit tests for `map_sap2000_snapshot_to_extended_model` and `sap2000_contract_test` mock full `ExtendedStructuralModel` round-trip).
- `cargo test --workspace --release --target-dir target/release-verify`: Passed.
- `git diff --check`: Passed (clean).

### Live OAPI Verification (`sap2_live_model_inspect_maps_frame_and_shell_sdb_to_validated_extended_model`)
Executed against isolated temporary copies of CSI verification `.sdb` models on `D:\SAP2000.exe` (`26.2.0.3006`, `OAPI 2.006`):
- **Frame model (`Example 1-001.sdb`):**
  - `node_count: 4`, `line_count: 3`, `member_count: 3`, `cross_section_count: 1`, `material_count: 4`, `nodal_support_count: 2`, `load_case_count: 7`, `surface_thickness_count: 1`.
  - `unsupported_entities`: `A615Gr60`, `A416Gr270` (`SymType=3` uniaxial).
  - `DatabaseTables` `Joint Coordinates` matched `PointObj` (`4 == 4`).
  - `sdb_sha256_before == sdb_sha256_after`; `ExtendedStructuralModel::validate()` passed.
- **Shell model (`Example 2-001-thin.sdb`):**
  - `node_count: 8`, `surface_count: 5`, `surface_thickness_count: 1`, `cross_section_count: 267` (offloaded cleanly over IPC), `material_count: 4`, `nodal_support_count: 4`, `load_case_count: 2`.
  - `unsupported_entities`: `A416Gr270` (`SymType=3`), `OTHER` (zero unit_weight/mass_density mapped with minimal positive `1e-6 N/m³`, `blocking_for_level7: true`).
  - `DatabaseTables` `Joint Coordinates` matched `PointObj` (`8 == 8`).
  - `sdb_sha256_before == sdb_sha256_after`; `ExtendedStructuralModel::validate()` passed.
- **Process Safety:** User's pre-existing `SAP2000.exe` (`PID 29480`) remained untouched and zero extra `SAP2000.exe` processes remained.

---

## 3. Known Limitations & Notes for Downstream Milestones

- Static load assignments (`nodal_forces`, `member_loads`, `surface_loads`) and dynamic `FuncTH`/`ModHistLinear`/`DirHistLinear` definitions are deferred to `SAP-6`/`SAP-7`; non-`LinearStatic` cases are surfaced explicitly as `UnsupportedEntityNotice`.
- `cPropMaterial.GetTypeOAPI` returns `0` for Isotropic and `1` for Orthotropic in CSI OAPI v26 (`SAP2000v1.dll`), verified live on CSI's `Example *.sdb` models.
